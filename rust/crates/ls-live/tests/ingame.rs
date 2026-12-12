//! Partie en cours (SPEC-66, tâche 356) : états, série, objectifs, win chance, relevé sans identité.
//! Base en mémoire, faux client, horloge manuelle.

#![allow(clippy::unwrap_used)]

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{FakeLcu, START_MS, alerts, drain};
use ls_db::Db;
use ls_db::repo::artifacts::{ArtifactRow, insert_artifacts};
use ls_domain::config::lcu::{INGAME_GRACE_POLLS, INGAME_IDLE_POLL_S, INGAME_POLL_S};
use ls_live::{Clock, Event, InGame, LiveGame, LiveState, PhaseInfo, PhaseKind, Shared, Step};
use ls_model::MatchupMatrix;
use ls_model::game_eval::GameEvaluator;
use ls_model::winprob::draft::live_draft;
use ls_model::winprob::live::{LiveData, state_from_live};
use ls_model::winprob::model::WinModel;
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;

const POSITIONS: [&str; 5] = ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"];

fn model() -> WinModel {
    let (inputs, mean, scale) = (vec!["kills".to_owned()], vec![0.0; 2], vec![1.0; 2]);
    WinModel::new(inputs, mean, scale, vec![0.8, 0.0, 0.0], None).unwrap()
}

async fn install_model(db: &Db) {
    let row = ArtifactRow {
        name: "winprob".to_owned(),
        version: "wp-test".to_owned(),
        content: model().to_json().unwrap(),
        created_ms: START_MS,
    };
    let mut tx = db.begin().await.unwrap();
    insert_artifacts(&mut tx, &[row]).await.unwrap();
    tx.commit().await.unwrap();
}

struct Bench {
    shared: Arc<Shared>,
    lcu: Arc<FakeLcu>,
    game: LiveGame<FakeLcu>,
    events: Receiver<Event>,
}

async fn bench(with_model: bool) -> Bench {
    let db = Db::open_in_memory().await.unwrap();
    if with_model {
        install_model(&db).await;
    }
    let shared = Shared::new(db, None, Clock::manual(START_MS));
    set_phase(&shared, "InProgress");
    let lcu = Arc::new(FakeLcu::default());
    let game = LiveGame::new(Arc::clone(&shared), Arc::clone(&lcu));
    let events = shared.events();
    Bench {
        shared,
        lcu,
        game,
        events,
    }
}

fn set_phase(shared: &Shared, phase: &str) {
    shared.phase.send_replace(PhaseInfo {
        phase: Some(phase.to_owned()),
        kind: PhaseKind::of(Some(phase)),
        since_ms: START_MS,
    });
}

/// Un tour, et l'état publié.
async fn tick(bench: &mut Bench) -> InGame {
    bench.game.step().await;
    bench
        .shared
        .ingame
        .borrow()
        .clone()
        .expect("rien de publié")
}

fn kill(time: f64, killer: usize, victim: usize) -> Value {
    json!({
        "EventName": "ChampionKill", "EventTime": time,
        "KillerName": format!("Nom{killer}"), "VictimName": format!("Nom{victim}"), "Assisters": [],
    })
}

/// Live Client API : joueurs 0 à 4 ORDER, 5 à 9 CHAOS ; `me` est le joueur de `activePlayer`.
fn live_data(time: f64, me: usize, events: &[Value]) -> Value {
    let players: Vec<Value> = (0..10)
        .map(|i| {
            json!({
                "summonerName": format!("Nom{i}"), "riotIdGameName": format!("Nom{i}"),
                "riotId": format!("Nom{i}#TAG{i}"),
                "championName": format!("Champ{i}"),
                "rawChampionName": format!("game_character_displayname_Raw{i}"),
                "team": if i < 5 { "ORDER" } else { "CHAOS" },
                "position": POSITIONS[i % 5],
                "level": 6, "scores": {"creepScore": 50}, "isDead": false, "respawnTimer": 0.0,
                "items": [{"itemID": 1055, "displayName": "Lame de Doran", "slot": 0,
                           "price": 450}],
            })
        })
        .collect();
    json!({
        "activePlayer": {
            "summonerName": format!("Nom{me}"), "riotId": format!("Nom{me}#TAG{me}"),
            "riotIdGameName": format!("Nom{me}"), "currentGold": 1234.5,
            "abilities": {"Q": {"abilityLevel": 2}, "Passive": {"abilityLevel": 0}},
        },
        "allPlayers": players,
        "events": {"Events": events},
        "gameData": {"gameTime": time},
    })
}

/// Win chance de l'équipe bleue, calculée d'un bloc.
async fn blue_p(db: &Db, data: &Value) -> f64 {
    let live: LiveData = serde_json::from_value(data.clone()).unwrap();
    let matrix = MatchupMatrix::load(db).await.unwrap();
    let evaluator = GameEvaluator::load(db, &matrix).await.unwrap();
    let draft = live_draft(&live, &evaluator, |name| matrix.id_of(name)).unwrap();
    model().predict(&state_from_live(&live).unwrap().with_draft(draft))
}

#[tokio::test]
async fn hors_partie_l_etat_idle_n_est_publie_qu_une_fois() {
    let mut bench = bench(false).await;
    set_phase(&bench.shared, "Lobby");
    assert!(bench.shared.ingame.borrow().is_none());
    bench.game.step().await;
    let wait = bench.game.step().await;
    assert_eq!(wait, Duration::from_secs_f64(INGAME_IDLE_POLL_S));
    let published = drain(&mut bench.events);
    assert_eq!(published.len(), 1, "{published:?}");
    let Event::InGame(game) = &published[0] else {
        panic!("{published:?}")
    };
    assert_eq!(game.state, LiveState::Idle);
    assert!(game.series.is_empty() && game.roster.is_empty() && game.me.is_none());
    assert_eq!(
        bench.shared.ingame.borrow().as_ref().unwrap().state,
        LiveState::Idle
    );
}

#[tokio::test]
async fn en_partie_sans_modele_ni_courbe_ni_erreur() {
    let mut bench = bench(false).await;
    let events = [
        json!({"EventName": "DragonKill", "EventTime": 300.0, "KillerName": "Nom1"}),
        json!({"EventName": "HeraldKill", "EventTime": 480.0, "KillerName": "Nom7#TAG7"}),
        json!({"EventName": "BaronKill", "EventTime": 1500.0, "KillerName": "Nom2"}),
        json!({"EventName": "TurretKilled", "EventTime": 600.0, "KillerName": "Minion_T200",
               "TurretKilled": "Turret_TOrder_L1_P1_1"}),
        json!({"EventName": "InhibKilled", "EventTime": 900.0, "InhibKilled": "Barracks_T2_L1"}),
        json!({"EventName": "InhibKilled", "EventTime": 901.0, "InhibKilled": "Barracks_X_L1"}),
        json!({"EventName": "HordeKill", "EventTime": 400.0, "KillerName": "Nom1"}),
        kill(120.0, 1, 6),
    ];
    bench.lcu.set_live(Some(live_data(1500.0, 0, &events)));
    let game = tick(&mut bench).await;

    assert_eq!(game.state, LiveState::Live);
    assert!((game.game_time - 1500.0).abs() < f64::EPSILON);
    assert_eq!((game.p, game.delta), (None, None));
    assert!(game.series.is_empty());
    let objectives: Vec<(f64, &str, Option<&str>)> = game
        .objectives
        .iter()
        .map(|o| (o.t, &*o.kind, o.team.as_deref()))
        .collect();
    assert_eq!(
        objectives,
        [
            (300.0, "dragon", Some("ORDER")),
            (480.0, "herald", Some("CHAOS")),
            (1500.0, "baron", Some("ORDER")),
            (600.0, "turret", Some("CHAOS")),
            (900.0, "inhibitor", Some("ORDER")),
            (901.0, "inhibitor", None),
        ]
    );
    assert_eq!(
        game.me,
        Some(json!({
            "champion": "Champ0", "team": "ORDER", "position": "TOP", "level": 6, "gold": 1234.5,
            "items": [{"id": 1055, "name": "Lame de Doran", "slot": 0, "count": 1, "price": 450}],
            "abilities": {"Q": 2},
        }))
    );
    assert_eq!(game.roster.len(), 10);
    assert_eq!(
        (
            game.roster[7].champion.as_str(),
            game.roster[7].raw.as_str()
        ),
        ("Champ7", "Raw7")
    );
    assert_eq!(
        (
            game.roster[7].team.as_str(),
            game.roster[7].position.as_str()
        ),
        ("CHAOS", "MIDDLE")
    );
    assert!(alerts(&drain(&mut bench.events)).is_empty());
}

#[tokio::test]
async fn le_releve_ne_contient_aucune_identite_de_joueur() {
    let mut bench = bench(true).await;
    bench
        .lcu
        .set_live(Some(live_data(300.0, 3, &[kill(120.0, 1, 6)])));
    let game = tick(&mut bench).await;
    let text = serde_json::to_string(&game).unwrap();
    for forbidden in [
        "Nom0",
        "Nom3",
        "Nom9",
        "TAG",
        "puuid",
        "riotId",
        "summonerName",
    ] {
        assert!(!text.contains(forbidden), "{forbidden} dans {text}");
    }
    assert_eq!(game.roster[3].champion, "Champ3");
}

#[tokio::test]
async fn items_indisponibles_ou_vides() {
    let mut bench = bench(false).await;
    let mut data = live_data(10.0, 0, &[]);
    data["allPlayers"][0]
        .as_object_mut()
        .unwrap()
        .remove("items");
    bench.lcu.set_live(Some(data.clone()));
    assert_eq!(tick(&mut bench).await.me.unwrap()["items"], Value::Null);
    data["allPlayers"][0]["items"] = json!([]);
    bench.lcu.set_live(Some(data));
    assert_eq!(tick(&mut bench).await.me.unwrap()["items"], json!([]));
}

#[tokio::test]
async fn spectateur_sans_joueur_actif_vue_de_l_equipe_bleue() {
    let mut bench = bench(true).await;
    let mut data = live_data(300.0, 0, &[kill(120.0, 1, 6)]);
    data["activePlayer"] = json!({});
    bench.lcu.set_live(Some(data.clone()));
    let game = tick(&mut bench).await;
    assert_eq!(game.me, None);
    let expected = blue_p(&bench.shared.db, &data).await;
    assert!((game.p.unwrap() - expected).abs() < 1e-12);
}

#[tokio::test]
async fn win_chance_du_cote_du_joueur_avec_variation_sur_la_derniere_minute() {
    let mut bench = bench(true).await;
    let steps = [
        (100.0, vec![kill(50.0, 1, 6)]),
        (130.0, vec![kill(50.0, 1, 6), kill(120.0, 2, 7)]),
        (
            185.0,
            vec![kill(50.0, 1, 6), kill(120.0, 2, 7), kill(150.0, 3, 8)],
        ),
    ];
    // Moi dans l'équipe rouge : la probabilité est celle des rouges.
    let mut probs = Vec::new();
    let mut deltas = Vec::new();
    for (time, events) in &steps {
        let data = live_data(*time, 6, events);
        bench.lcu.set_live(Some(data.clone()));
        let game = tick(&mut bench).await;
        probs.push(game.p.unwrap());
        deltas.push(game.delta.unwrap());
        let blue = blue_p(&bench.shared.db, &data).await;
        assert!((game.p.unwrap() - (1.0 - blue)).abs() < 1e-12, "{time}");
    }
    assert!(deltas[0].abs() < 1e-12, "première lecture : rien avant");
    assert!((deltas[1] - (probs[1] - probs[0])).abs() < 1e-12);
    // À 185 s, le point de 100 s a plus d'une minute : la variation part de 130 s.
    assert!((deltas[2] - (probs[2] - probs[1])).abs() < 1e-12);
    assert!(
        probs[0] > probs[1] && probs[1] > probs[2],
        "les rouges perdent : {probs:?}"
    );
}

#[tokio::test]
async fn la_serie_est_echantillonnee_toutes_les_cinq_secondes() {
    let mut bench = bench(true).await;
    for time in [100.0, 102.0, 104.9, 105.0, 111.0] {
        bench.lcu.set_live(Some(live_data(time, 0, &[])));
        tick(&mut bench).await;
    }
    let game = bench.shared.ingame.borrow().clone().unwrap();
    let times: Vec<f64> = game.series.iter().map(|point| point.0).collect();
    assert_eq!(times, [100.0, 105.0, 111.0]);
    assert!(
        game.series
            .iter()
            .all(|point| point.1 > 0.0 && point.1 < 1.0)
    );
}

#[tokio::test]
async fn la_partie_est_finie_apres_dix_lectures_vides_et_garde_sa_derniere_lecture() {
    let mut bench = bench(true).await;
    bench
        .lcu
        .set_live(Some(live_data(300.0, 0, &[kill(120.0, 1, 6)])));
    let live = tick(&mut bench).await;
    drain(&mut bench.events);
    bench.lcu.set_live(None);
    for _ in 1..INGAME_GRACE_POLLS {
        let wait = bench.game.step().await;
        assert_eq!(wait, Duration::from_secs_f64(INGAME_POLL_S));
        assert_eq!(
            bench.shared.ingame.borrow().as_ref().unwrap().state,
            LiveState::Live
        );
    }
    assert!(drain(&mut bench.events).is_empty(), "pas encore finie");
    let ended = tick(&mut bench).await;
    assert_eq!(
        ended,
        InGame {
            state: LiveState::Ended,
            ..live
        }
    );
    assert_eq!(drain(&mut bench.events).len(), 1);
    for _ in 0..3 {
        bench.game.step().await;
    }
    assert!(drain(&mut bench.events).is_empty(), "une seule fois");
}

#[tokio::test]
async fn quitter_la_partie_la_termine_aussitot() {
    let mut bench = bench(false).await;
    bench.lcu.set_live(Some(live_data(300.0, 0, &[])));
    let live = tick(&mut bench).await;
    set_phase(&bench.shared, "WaitingForStats");
    let ended = tick(&mut bench).await;
    assert_eq!(
        ended,
        InGame {
            state: LiveState::Ended,
            ..live
        }
    );
    set_phase(&bench.shared, "Lobby");
    assert_eq!(
        tick(&mut bench).await.state,
        LiveState::Ended,
        "pas de retour à idle"
    );
}

#[tokio::test]
async fn la_partie_suivante_repart_de_zero() {
    let mut bench = bench(true).await;
    bench.lcu.set_live(Some(live_data(
        1000.0,
        0,
        &[kill(50.0, 1, 6), kill(60.0, 2, 7)],
    )));
    let first = tick(&mut bench).await;
    set_phase(&bench.shared, "WaitingForStats");
    tick(&mut bench).await;
    set_phase(&bench.shared, "InProgress");

    let data = live_data(10.0, 0, &[]);
    bench.lcu.set_live(Some(data.clone()));
    let second = tick(&mut bench).await;
    assert_eq!(second.state, LiveState::Live);
    assert_eq!(
        second.series.len(),
        1,
        "la série de la partie précédente est partie"
    );
    assert!((second.series[0].0 - 10.0).abs() < f64::EPSILON);
    assert!(
        second.delta.unwrap().abs() < 1e-12,
        "sans mémoire de la partie précédente"
    );
    assert!((second.p.unwrap() - blue_p(&bench.shared.db, &data).await).abs() < 1e-12);
    assert!((second.p.unwrap() - first.p.unwrap()).abs() > 1e-6);
    assert!(second.objectives.is_empty());
}

#[tokio::test]
async fn un_instantane_incomplet_ou_illisible_ne_publie_rien_et_ne_casse_rien() {
    let mut bench = bench(true).await;
    set_phase(&bench.shared, "InProgress");
    for broken in [
        json!({}),
        json!({"gameData": {}, "allPlayers": []}),
        json!({"gameData": {"gameTime": 5.0}, "allPlayers": "x"}),
        json!({"gameData": {"gameTime": 5.0}, "allPlayers": [{"team": "AUTRE"}], "events": {"Events": []}}),
    ] {
        bench.lcu.set_live(Some(broken));
        assert_eq!(
            bench.game.step().await,
            Duration::from_secs_f64(INGAME_POLL_S)
        );
    }
    let events = drain(&mut bench.events);
    assert!(events.is_empty(), "{events:?}");
    assert!(bench.shared.ingame.borrow().is_none());
    bench.lcu.set_live(Some(live_data(20.0, 0, &[])));
    assert_eq!(tick(&mut bench).await.state, LiveState::Live);
}
