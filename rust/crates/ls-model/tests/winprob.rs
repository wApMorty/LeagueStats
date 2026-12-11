//! Win chance hors parité (SPEC-64 §4.7, tâche 335) : propriétés de `WinModel::predict`, état de la
//! Live Client API, rattrapage des impacts sur une base en mémoire, postes ambigus, partie sans
//! événement, aller-retour JSON du modèle, ajustement (SPEC-64 tâche 337) et mesure.

#![allow(clippy::unwrap_used, clippy::float_cmp)]

use std::collections::BTreeMap;

use ls_db::Db;
use ls_db::repo::coaching::games_without_impact;
use ls_db::repo::games::{
    AccountRow, GameImpactRow, GameRow, RawGame, insert_accounts, insert_game_impacts,
    insert_games, list_game_impacts,
};
use ls_domain::{ChampionId, Role};
use ls_model::MatchupMatrix;
use ls_model::coaching::metrics::{is_remake, participant_roles};
use ls_model::game_eval::GameEvaluator;
use ls_model::raw::{Eog, Game, Timeline};
use ls_model::winprob::draft::{game_draft, live_draft};
use ls_model::winprob::impact::impacts;
use ls_model::winprob::live::{LiveData, state_from_live};
use ls_model::winprob::model::{INPUTS, MODEL_INPUTS, WinModel, evaluate, fit, score};
use ls_model::winprob::pending::compute_pending;
use ls_model::winprob::state::{State, blue_win, frame_states};
use proptest::prelude::*;
use serde_json::{Value, json};

/// Modèle synthétique : poids non nuls, moyennes nulles, échelles 1, biais `bias`.
fn model(bias: f64) -> WinModel {
    let inputs: Vec<String> = INPUTS.iter().map(|s| (*s).to_owned()).collect();
    let d = 2 * inputs.len();
    let weights = (0..=d)
        .map(|i| {
            if i == d {
                bias
            } else {
                0.05 * f64::from(i32::try_from(i % 5).unwrap() - 2)
            }
        })
        .collect();
    WinModel::new(inputs, vec![0.0; d], vec![1.0; d], weights, None).unwrap()
}

/// État dont toutes les variables sont renversées (les deux camps échangés), temps conservé.
fn mirrored(s: &State) -> State {
    State {
        time_min: s.time_min,
        kills: -s.kills,
        towers: -s.towers,
        inhibitors: -s.inhibitors,
        dragons: -s.dragons,
        soul: -s.soul,
        herald: -s.herald,
        grubs: -s.grubs,
        baron: -s.baron,
        elder: -s.elder,
        level: -s.level,
        cs: -s.cs,
        gold: -s.gold,
        dead: -s.dead,
        dead_s: -s.dead_s,
        draft: -s.draft,
    }
}

proptest! {
    #[test]
    fn predict_stays_inside_open_unit_interval(
        values in prop::collection::vec(-1.0e6_f64..1.0e6, 11),
        time in 0.0_f64..120.0,
        draft in -10.0_f64..10.0,
        bias in -50.0_f64..50.0,
    ) {
        let s = State {
            time_min: time, kills: values[0], towers: values[1], inhibitors: values[2],
            dragons: values[3], soul: values[4], herald: values[5], grubs: values[6],
            baron: values[7], elder: values[8], level: values[9], dead_s: values[10],
            draft, ..State::default()
        };
        let p = model(bias).predict(&s);
        prop_assert!(p > 0.0 && p < 1.0, "p = {p}");
    }

    #[test]
    fn predict_is_symmetric_between_camps(
        values in prop::collection::vec(-30.0_f64..30.0, 11),
        time in 0.0_f64..90.0,
        draft in -4.0_f64..4.0,
    ) {
        let s = State {
            time_min: time, kills: values[0], towers: values[1], inhibitors: values[2],
            dragons: values[3], soul: values[4], herald: values[5], grubs: values[6],
            baron: values[7], elder: values[8], level: values[9], dead_s: values[10],
            draft, ..State::default()
        };
        let m = model(0.0);
        let (p, q) = (m.predict(&s), m.predict(&mirrored(&s)));
        prop_assert!((p + q - 1.0).abs() < 1e-12, "{p} + {q}");
    }
}

#[test]
fn json_round_trip_keeps_the_model_and_its_version() {
    let m = WinModel::new(
        vec!["kills".into(), "draft".into()],
        vec![0.1 + 0.2, 1.0 / 3.0, -2.5e-7, 4.0],
        vec![1.0, 2.0 / 7.0, 3.3, 1e5],
        vec![0.123_456_789_012_345_6, -1.0 / 3.0, 5.0, 1e-9, 0.7],
        Some(json!({"games": 3, "patch": "16.21"})),
    )
    .unwrap();
    let back = WinModel::from_json(&m.to_json().unwrap()).unwrap();
    assert_eq!(back, m);
    let version = m.version();
    assert!(
        version.len() == 11
            && version.starts_with("wp-")
            && version[3..].bytes().all(|b| b.is_ascii_hexdigit()),
        "{version}"
    );
}

#[test]
fn inconsistent_models_are_refused() {
    let bad_name = WinModel::new(
        vec!["nope".into()],
        vec![0.0; 2],
        vec![1.0; 2],
        vec![0.0; 3],
        None,
    );
    assert!(bad_name.is_err());
    let bad_len = WinModel::new(
        vec!["kills".into()],
        vec![0.0; 2],
        vec![1.0; 2],
        vec![0.0; 2],
        None,
    );
    assert!(bad_len.is_err());
    assert!(WinModel::from_json("{").is_err());
}

/// `allgamedata` synthétique à 10 minutes : bleus niveau 6, rouges niveau 5, un rouge mort 12 s.
fn live_data(positions: bool) -> Value {
    let lanes = ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"];
    let champions = ["Aatrox", "Ahri", "Annie", "Ashe", "Brand"];
    let players: Vec<Value> = (0..10)
        .map(|i| {
            let blue = i < 5;
            json!({
                "team": if blue { "ORDER" } else { "CHAOS" },
                "level": if blue { 6 } else { 5 },
                "scores": {"creepScore": if blue { 60 } else { 50 }},
                "isDead": i == 5,
                "respawnTimer": if i == 5 { 12.0 } else { 0.0 },
                "summonerName": format!("Joueur{i}"),
                "riotId": format!("Pseudo{i}#EUW"),
                "rawChampionName": format!("game_character_displayname_{}", champions[i % 5]),
                "position": if positions || i != 3 { lanes[i % 5] } else { "" },
            })
        })
        .collect();
    json!({
        "gameData": {"gameTime": 600.0},
        "allPlayers": players,
        "events": {"Events": [
            {"EventName": "ChampionKill", "EventTime": 300.5, "KillerName": "Joueur0",
             "VictimName": "Joueur5", "Assisters": ["Pseudo1"]},
            {"EventName": "TurretKilled", "EventTime": 400.0, "KillerName": "Joueur1",
             "TurretKilled": "Turret_TChaos_L1_A"},
            {"EventName": "DragonKill", "EventTime": 450.0, "KillerName": "Joueur2", "DragonType": "Fire"},
            {"EventName": "BaronKill", "EventTime": 500.0, "KillerName": "Joueur6"},
            {"EventName": "GameStart", "EventTime": 0.0},
        ]},
    })
}

#[test]
fn state_from_live_rebuilds_the_difference_vector() {
    let data: LiveData = serde_json::from_value(live_data(true)).unwrap();
    let s = state_from_live(&data).unwrap();
    assert_eq!(s.time_min, 10.0);
    assert_eq!(s.kills, 1.0);
    assert_eq!(s.towers, 1.0);
    assert_eq!(s.dragons, 1.0);
    assert_eq!(
        s.baron, -1.0,
        "Nashor rouge pris à 500 s, buff encore actif à 600 s"
    );
    assert_eq!(s.level, 5.0);
    assert_eq!(s.cs, 50.0);
    assert_eq!(s.dead, -1.0, "le mort vient de isDead, pas de l'événement");
    assert_eq!(s.dead_s, -12.0);
    assert_eq!(s.gold, 0.0);
    let no_time: LiveData = serde_json::from_value(json!({"allPlayers": []})).unwrap();
    assert!(state_from_live(&no_time).is_none());
}

#[test]
fn live_draft_waits_for_the_ten_positions() {
    let matrix = MatchupMatrix::from_rows(
        ["Aatrox", "Ahri", "Annie", "Ashe", "Brand"]
            .iter()
            .enumerate()
            .map(|(i, n)| (ChampionId(u32::try_from(i).unwrap() + 1), (*n).to_owned()))
            .collect(),
        vec![],
        vec![],
        vec![],
    );
    let evaluator = GameEvaluator::new(&matrix, 500.0, 500.0);
    let resolve = |name: &str| matrix.id_of(name);
    let ready: LiveData = serde_json::from_value(live_data(true)).unwrap();
    assert!(live_draft(&ready, &evaluator, resolve).is_some());
    let waiting: LiveData = serde_json::from_value(live_data(false)).unwrap();
    assert!(live_draft(&waiting, &evaluator, resolve).is_none());
}

/// Partie synthétique : bleus 1 à 5, rouges 6 à 10, un poste par `roleBoundItem`.
fn game_json(queue: i64, with_items: bool) -> Value {
    let items = [1220, 1209, 1206, 3006, 1208];
    let participants: Vec<Value> = (1..=10)
        .map(|pid: i64| {
            let item = items[usize::try_from((pid - 1) % 5).unwrap()];
            json!({
                "participantId": pid,
                "teamId": if pid <= 5 { 100 } else { 200 },
                "championId": pid,
                "spell1Id": 4,
                "spell2Id": 14,
                "stats": {"roleBoundItem": if with_items { json!(item) } else { Value::Null }},
            })
        })
        .collect();
    json!({
        "queueId": queue,
        "participants": participants,
        "participantIdentities": (1..=10)
            .map(|pid| json!({"participantId": pid, "player": {"puuid": format!("p{pid}")}}))
            .collect::<Vec<_>>(),
        "teams": [{"teamId": 100, "win": "Win"}, {"teamId": 200, "win": "Fail"}],
    })
}

/// Timeline synthétique : 4 images, un kill, une tour, un dragon (ou aucun événement).
fn timeline_json(events: bool) -> Value {
    let frame = |ts: i64, level: i64, events: Vec<Value>| {
        let pfs: serde_json::Map<String, Value> = (1..=10)
            .map(|pid: i64| {
                (
                    pid.to_string(),
                    json!({"level": level, "minionsKilled": 10 * level, "jungleMinionsKilled": 0,
                           "totalGold": 500 * level, "position": {"x": 1000 * pid, "y": 0}}),
                )
            })
            .collect();
        json!({"timestamp": ts, "participantFrames": pfs, "events": events})
    };
    let at_minute_two = if events {
        vec![
            json!({"type": "CHAMPION_KILL", "timestamp": 90_000, "victimId": 6, "killerId": 1,
                   "assistingParticipantIds": [2]}),
            json!({"type": "BUILDING_KILL", "timestamp": 100_000, "teamId": 200,
                   "buildingType": "TOWER_BUILDING", "killerId": 1, "position": {"x": 1000, "y": 0}}),
            json!({"type": "ELITE_MONSTER_KILL", "timestamp": 110_000, "killerId": 3,
                   "monsterType": "DRAGON", "monsterSubType": "", "position": {"x": 1000, "y": 0}}),
        ]
    } else {
        vec![]
    };
    json!({"frames": [
        frame(0, 1, vec![]), frame(60_000, 2, vec![]),
        frame(120_000, 3, at_minute_two), frame(180_000, 4, vec![]),
    ]})
}

fn game_row(id: i64, timeline: bool) -> (GameRow, RawGame) {
    (
        GameRow {
            id,
            account_id: 1,
            queue_id: 420,
            created_ms: 1_000 + id,
            duration_s: Some(1800),
            participant_id: Some(1),
            captured_ms: 2_000,
        },
        RawGame {
            game: game_json(420, true).to_string(),
            timeline: timeline.then(|| timeline_json(true).to_string()),
            eog: None,
        },
    )
}

#[tokio::test]
async fn compute_pending_stores_and_reports_games_to_catch_up() {
    let db = Db::open_in_memory().await.unwrap();
    let mut broken = game_row(13, true);
    broken.1.timeline = Some("pas du json".to_owned());
    let mut quiet = game_row(14, true);
    quiet.1.timeline = Some(timeline_json(false).to_string());
    let mut tx = db.begin().await.unwrap();
    insert_accounts(
        &mut tx,
        &[AccountRow {
            id: 1,
            puuid: "p1".into(),
        }],
    )
    .await
    .unwrap();
    insert_games(
        &mut tx,
        &[
            game_row(10, true),  // jamais calculée
            game_row(11, true),  // calculée sous l'ancienne convention
            game_row(12, true),  // déjà à jour
            game_row(15, false), // sans timeline : jamais sélectionnée
            broken,              // brut illisible : passée
            quiet,               // sans événement : rien à ranger
        ],
    )
    .await
    .unwrap();
    let old = |game_id, version: &str| GameImpactRow {
        game_id,
        participant_id: 1,
        event_ms: 5,
        event_type: "kill".into(),
        delta_p: 0.01,
        model_version: version.into(),
    };
    insert_game_impacts(&mut tx, &[old(11, "wp-old+c2"), old(12, "wp-old+c3")])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let m = model(0.0);
    let done = compute_pending(&db, &m).await.unwrap();
    let ids: Vec<i64> = done.iter().map(|(id, _)| *id).collect();
    assert_eq!(
        ids,
        [10, 11],
        "10 et 11 seulement ; 12 est à jour, 13 à 15 sont passées"
    );
    for (_, lines) in &done {
        assert!(
            lines[0].starts_with("[DATA] Impact sur la win chance : "),
            "{lines:?}"
        );
        assert!(lines.iter().any(|l| l.contains("Courbe de ton équipe")));
    }
    let rows = list_game_impacts(&db).await.unwrap();
    let by_game = |id| rows.iter().filter(|r| r.game_id == id).collect::<Vec<_>>();
    let version = format!("{}+c3", m.version());
    assert!(by_game(10).iter().all(|r| r.model_version == version) && !by_game(10).is_empty());
    assert!(
        by_game(11).iter().all(|r| r.model_version == version),
        "ancien impact remplacé"
    );
    assert_eq!(by_game(12).len(), 1, "partie à jour intacte");
    assert!(by_game(13).is_empty() && by_game(14).is_empty() && by_game(15).is_empty());

    // Un second passage ne retrouve que les parties qui n'ont pas pu être rangées.
    let pending: Vec<i64> = games_without_impact(&db, 3)
        .await
        .unwrap()
        .iter()
        .map(|g| g.game_id)
        .collect();
    assert_eq!(pending, [13, 14]);
    assert!(compute_pending(&db, &m).await.unwrap().is_empty());
}

#[test]
fn a_game_without_event_has_no_impact() {
    let game: Game = serde_json::from_value(game_json(420, true)).unwrap();
    let timeline: Timeline = serde_json::from_value(timeline_json(false)).unwrap();
    let result = impacts(&model(0.0), &game, &timeline, None);
    assert!(result.rows.is_empty() && result.teams.is_empty());
    assert_eq!(frame_states(&game, &timeline).len(), 4);
    assert_eq!(blue_win(&game), Some(true));
}

#[test]
fn impacts_split_kill_tower_and_dragon_between_players() {
    let game: Game = serde_json::from_value(game_json(420, true)).unwrap();
    let timeline: Timeline = serde_json::from_value(timeline_json(true)).unwrap();
    let result = impacts(&model(0.0), &game, &timeline, None);
    let of = |pid, kind: &str| {
        result
            .rows
            .iter()
            .filter(|r| r.participant_id == pid && r.event_type == kind)
            .count()
    };
    assert_eq!(of(6, "death"), 1, "mort avec assistance : pas solo");
    assert_eq!(of(1, "kill"), 1);
    assert_eq!(of(2, "assist"), 1);
    assert_eq!(of(3, "dragon"), 1);
    assert_eq!(
        of(2, "tower"),
        1,
        "coéquipier présent à moins de 2 500 unités"
    );
    assert_eq!(of(4, "tower"), 0, "coéquipier absent");
    assert!((6..=10).all(|p| of(p, "lost_tower") + of(p, "lost_dragon") == 2));
    assert_eq!(
        result
            .rows
            .iter()
            .filter(|r| r.event_type == "levels")
            .count(),
        10
    );
    let (blue, red) = (result.team(100).unwrap(), result.team(200).unwrap());
    assert!((blue.total + red.total).abs() < 1e-12);
    assert!((blue.attributed + blue.unattributed - blue.total).abs() < 1e-12);
}

#[test]
fn roles_come_from_items_then_elimination_then_the_end_screen() {
    let game: Game = serde_json::from_value(game_json(420, true)).unwrap();
    let roles = participant_roles(&game, None);
    assert_eq!(roles[&1], Some(Role::Top));
    assert_eq!(roles[&4], Some(Role::Bottom), "des bottes : tireur");
    assert_eq!(roles[&10], Some(Role::Support));

    // Un inconnu par équipe : le dernier poste libre lui revient.
    let mut one = game_json(420, true);
    one["participants"][2]["stats"]["roleBoundItem"] = Value::Null;
    let game: Game = serde_json::from_value(one).unwrap();
    assert_eq!(participant_roles(&game, None)[&3], Some(Role::Middle));

    // Deux inconnus : ambigu. Un poste revendiqué deux fois l'est aussi.
    let mut two = game_json(420, true);
    two["participants"][2]["stats"]["roleBoundItem"] = Value::Null;
    two["participants"][1]["stats"]["roleBoundItem"] = Value::Null;
    two["participants"][4]["stats"]["roleBoundItem"] = json!(1220);
    let game: Game = serde_json::from_value(two).unwrap();
    let roles = participant_roles(&game, None);
    assert_eq!(
        (roles[&1], roles[&2], roles[&3], roles[&5]),
        (None, None, None, None)
    );

    // L'écran de fin fait foi.
    let game: Game = serde_json::from_value(game_json(420, false)).unwrap();
    let eog: Eog = serde_json::from_value(json!({"teams": [{"players": [
        {"detectedTeamPosition": "UTILITY", "teamId": 100, "championId": 1},
        {"detectedTeamPosition": "JUNGLE", "teamId": 200, "championId": 7},
        {"detectedTeamPosition": "", "teamId": 200, "championId": 8},
    ]}]}))
    .unwrap();
    let roles = participant_roles(&game, Some(&eog));
    assert_eq!(
        (roles[&1], roles[&7], roles[&8]),
        (Some(Role::Support), Some(Role::Jungle), None)
    );
}

#[test]
fn remake_is_detected_and_draft_needs_ranked_queue_and_ten_positions() {
    let mut remake = game_json(420, true);
    remake["participants"][0]["stats"]["gameEndedInEarlySurrender"] = json!(true);
    assert!(is_remake(&serde_json::from_value::<Game>(remake).unwrap()));
    assert!(!is_remake(
        &serde_json::from_value::<Game>(game_json(420, true)).unwrap()
    ));

    let matrix = MatchupMatrix::from_rows(
        vec![(ChampionId(1), "Aatrox".into())],
        vec![],
        vec![],
        vec![],
    );
    let evaluator = GameEvaluator::new(&matrix, 500.0, 500.0);
    let aram: Game = serde_json::from_value(game_json(450, true)).unwrap();
    assert_eq!(game_draft(&aram, &evaluator, None), 0.0);
    let incomplete: Game = serde_json::from_value(game_json(420, false)).unwrap();
    assert_eq!(game_draft(&incomplete, &evaluator, None), 0.0);
    let ranked: Game = serde_json::from_value(game_json(420, true)).unwrap();
    let blue: Vec<_> = (1..=5)
        .zip(Role::ALL)
        .map(|(c, r)| (ChampionId(c), Some(r)))
        .collect();
    let red: Vec<_> = (6..=10)
        .zip(Role::ALL)
        .map(|(c, r)| (ChampionId(c), Some(r)))
        .collect();
    assert_eq!(
        game_draft(&ranked, &evaluator, None),
        evaluator.team_logit(&blue, &red)
    );
}

#[test]
fn unknown_roles_fall_back_to_the_opposing_mean() {
    let game: Game = serde_json::from_value(game_json(420, true)).unwrap();
    let unknown: BTreeMap<i64, Option<Role>> = (1..=10).map(|p| (p, None)).collect();
    // Postes tous inconnus : `impacts` retombe sur la moyenne adverse sans lever d'erreur.
    let timeline: Timeline = serde_json::from_value(timeline_json(true)).unwrap();
    let with_unknown = impacts(&model(0.0), &game, &timeline, Some(&unknown));
    let without = impacts(&model(0.0), &game, &timeline, None);
    assert_eq!(with_unknown, without);
}

/// Images synthétiques : l'équipe bleue gagne exactement quand elle mène aux kills.
fn separable_games() -> (Vec<State>, Vec<i64>) {
    let states: Vec<State> = (0..200_u32)
        .map(|i| State {
            time_min: 5.0 + f64::from(i % 30),
            kills: f64::from(i % 7) - 3.0 + if i % 7 == 3 { 1.0 } else { 0.0 },
            towers: f64::from(i % 3) - 1.0,
            ..State::default()
        })
        .collect();
    let wins = states.iter().map(|s| i64::from(s.kills > 0.0)).collect();
    (states, wins)
}

#[test]
fn fit_learns_the_sign_of_a_separating_variable() {
    let (states, wins) = separable_games();
    let model = fit(&states, &wins, &MODEL_INPUTS).unwrap();
    let kills = MODEL_INPUTS.iter().position(|n| *n == "kills").unwrap();
    let draft = MODEL_INPUTS.iter().position(|n| *n == "draft").unwrap();
    assert!(model.weights[kills] > 0.0, "{:?}", model.weights);
    // `draft` reste à 0 sur toutes les images : moyenne nulle, échelle ramenée à 1.
    assert_eq!((model.mean[draft], model.scale[draft]), (0.0, 1.0));
    let (ahead, behind) = (
        State {
            time_min: 20.0,
            kills: 4.0,
            ..State::default()
        },
        State {
            time_min: 20.0,
            kills: -4.0,
            ..State::default()
        },
    );
    assert!(model.predict(&ahead) > 0.9 && model.predict(&behind) < 0.1);
    let measured = evaluate(&model, &states, &wins).unwrap();
    assert!(measured.brier < 0.05 && measured.accepted, "{measured:?}");
    // Le modèle relu depuis son JSON prédit pareil.
    let again = WinModel::from_json(&model.to_json().unwrap()).unwrap();
    assert_eq!(again.predict(&ahead), model.predict(&ahead));
}

#[test]
fn fit_refuses_no_image_and_unknown_inputs() {
    assert!(fit(&[], &[], &MODEL_INPUTS).is_err());
    let (states, wins) = separable_games();
    assert!(fit(&states, &wins, &["inconnue"]).is_err());
}

#[test]
fn score_needs_images_after_the_evaluation_minute() {
    // Rien après 10 min : aucun décile, aucune mesure (le Python lève).
    assert!(score([(0.6, 1, 4.0), (0.4, 0, 9.9)]).is_none());
    assert!(score(std::iter::empty()).is_none());
    // Moins de dix images : les déciles vides sont ignorés, les autres tiennent une image.
    let few = score([(0.9, 1, 12.0), (0.1, 0, 12.0), (0.8, 1, 30.0)]).unwrap();
    assert_eq!(few.images, 3);
    assert!(
        (few.max_gap - 0.2).abs() < 1e-12 && !few.accepted,
        "{few:?}"
    );
    // Triées par (p, issue) : les dix défaites tombent dans les premiers déciles (écart 0,9).
    let bad = score((0..20).map(|i| (0.9, i64::from(i >= 10), 15.0))).unwrap();
    assert!(
        (bad.max_gap - 0.9).abs() < 1e-12 && !bad.accepted,
        "{bad:?}"
    );
}
