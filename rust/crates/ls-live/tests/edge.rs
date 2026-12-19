//! Cas limites (SPEC-66, tâche 357) : client coupé, réponses fautives, partie écourtée, échange de
//! champion, postes corrigés en partie, `panic` de la capture. Sur les enregistrements du rejeu, joués par
//! un client qui tombe en panne à la demande.

#![allow(clippy::unwrap_used)]

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::recorded::{Recorded, case_of};
use common::{CHAMP_SELECT, alerts, drain};
use ls_db::repo::games::list_games;
use ls_db::repo::predictions::{list_prediction_picks, list_predictions};
use ls_lcu::{Lcu, Method, ReplayLcu, Reply};
use ls_live::{Event, LiveGame, PostGameEvent, Step};
use serde_json::{Value, json};
use tokio::sync::{Notify, broadcast, watch};

const GAME: &str = "synthetique_partie.jsonl";
/// Première draft esquivée, seconde de 139 s à 300 s : je joue Malphite, reçu d'un échange à 242 s.
const DODGE: &str = "synthetique_esquive.jsonl";
const MALPHITE: i64 = 54;
const HISTORY: &str =
    "/lol-match-history/v1/products/lol/current-summoner/matches?begIndex=0&endIndex=19";
const GAME_DETAIL: &str = "/lol-match-history/v1/games/7998195590";
const TIMELINE: &str = "/lol-match-history/v1/game-timelines/7998195590";
const LIVE: &str = "live:allgamedata";

/// L'enregistrement, qui tombe en panne à la demande.
struct Faulty {
    replay: Arc<ReplayLcu>,
    /// Réponse forcée aux chemins qui commencent par ce préfixe.
    fault: Mutex<Option<(&'static str, Reply)>>,
    /// Panique à chaque lecture de l'historique.
    trapped: AtomicBool,
    /// Signalé à chaque lecture piégée, juste avant le `panic`.
    sprung: Notify,
}

impl Faulty {
    fn wrap(replay: Arc<ReplayLcu>) -> Arc<Self> {
        Arc::new(Self {
            replay,
            fault: Mutex::new(None),
            trapped: AtomicBool::new(false),
            sprung: Notify::new(),
        })
    }
}

impl Lcu for Faulty {
    async fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Reply {
        if path == HISTORY && self.trapped.load(Ordering::SeqCst) {
            self.sprung.notify_one();
            panic!("historique piégé");
        }
        let fault = self.fault.lock().unwrap().clone();
        match fault {
            Some((prefix, reply)) if path.starts_with(prefix) => reply,
            _ => self.replay.request(method, path, body).await,
        }
    }

    async fn live(&self) -> Option<Value> {
        self.replay.live().await
    }
}

/// Décisions sur [`DODGE`] quand les chemins `prefix` rendent `reply` pendant trente secondes de la
/// seconde draft (plus que la péremption de la phase), puis celles du rejeu sans panne.
async fn with_outage(prefix: &'static str, reply: Reply) -> (Vec<Value>, Vec<Value>) {
    let case = case_of(DODGE);
    let recorded = Recorded::new(&case, Faulty::wrap).await;
    let end = recorded.replay.end_ms();
    let actual = recorded
        .decisions(end, |t, lcu| {
            let down = (200_000..230_000).contains(&t);
            *lcu.fault.lock().unwrap() = down.then(|| (prefix, reply.clone()));
        })
        .await;
    let expected = case.output.as_array().unwrap().clone();
    (brief(&actual), brief(&expected))
}

/// Instant, nature et corps des décisions, sans les nombres calculés que `replay.rs` compare déjà.
fn brief(decisions: &[Value]) -> Vec<Value> {
    decisions
        .iter()
        .map(|d| {
            json!([
                d["t"],
                d["what"],
                d["method"],
                d["path"],
                d["body"],
                d["allies"]
            ])
        })
        .collect()
}

#[tokio::test]
async fn client_ferme_en_pleine_draft_puis_rouvert() {
    let (actual, expected) = with_outage("", Reply::Unreachable).await;
    assert_eq!(
        actual, expected,
        "la draft reprend sans rien refaire ni perdre"
    );
}

#[tokio::test]
async fn session_en_500_pendant_la_draft() {
    let (actual, expected) = with_outage(CHAMP_SELECT, Reply::Status(500)).await;
    assert_eq!(actual, expected);
}

/// Un corps illisible vaut `{}` (`ls-lcu`), un corps coupé proprement une session à moitié vide.
#[tokio::test]
async fn session_tronquee_pendant_la_draft() {
    for body in [
        json!({}),
        json!({"localPlayerCellId": 0, "myTeam": [{"cellId": 0}]}),
        json!([]),
    ] {
        let (actual, expected) = with_outage(CHAMP_SELECT, Reply::Ok(body.clone())).await;
        assert_eq!(actual, expected, "{body}");
    }
}

#[tokio::test]
async fn partie_de_trois_minutes_capturee_une_fois_sans_alerte() {
    let recorded = Recorded::new(&case_of(DODGE), |replay| replay).await;
    recorded.seek(0);
    let mut game = recorded.lcu.get(GAME_DETAIL).await.value().unwrap();
    game["gameDuration"] = json!(180);
    let mut timeline = recorded.lcu.get(TIMELINE).await.value().unwrap();
    timeline["frames"].as_array_mut().unwrap().truncate(4);
    recorded.replay.fail(GAME_DETAIL, Reply::Ok(game));
    recorded.replay.fail(TIMELINE, Reply::Ok(timeline));
    let mut events = recorded.shared.events();

    // Avant mon premier lock, dont la page n'est pas enregistrée.
    let decisions = recorded.decisions(40_000, |_, _| {}).await;
    let captures: Vec<&Value> = decisions
        .iter()
        .filter(|d| d["what"] == "capture")
        .collect();
    assert_eq!(captures.len(), 1);
    assert_eq!(captures[0]["duration_s"], 180);
    assert_eq!(captures[0]["timeline"], true);
    let events = drain(&mut events);
    assert!(alerts(&events).is_empty(), "{:?}", alerts(&events));
}

#[tokio::test]
async fn echange_de_champion_la_build_et_la_prediction_suivent() {
    let recorded = Recorded::new(&case_of(DODGE), |replay| replay).await;
    let decisions = recorded
        .decisions(recorded.replay.end_ms(), |_, _| {})
        .await;
    let pages: Vec<&Value> = decisions
        .iter()
        .filter(|d| d["path"] == "/lol-perks/v1/pages")
        .collect();
    assert!(!pages.is_empty());
    for page in &pages {
        assert!(
            page["t"].as_i64().unwrap() >= 242_000,
            "rien avant l'échange"
        );
        assert_eq!(page["body"]["name"], "LS Malphite top");
    }
    let saved = list_predictions(&recorded.shared.db).await.unwrap();
    assert_eq!(saved.len(), 1, "l'esquive n'a pas de prédiction");
    let picks = list_prediction_picks(&recorded.shared.db).await.unwrap();
    let mine = picks.iter().find(|p| p.champion_id == MALPHITE).unwrap();
    assert_eq!((&*mine.side, mine.role.as_deref()), ("ally", Some("top")));
}

/// Les dix champions de [`DODGE`] en partie : joueurs 0 à 4 alliés, Nasus et Ahri à contre-poste.
fn live_data(time: f64) -> Value {
    let players = [
        ("Malphite", "TOP"),
        ("Sejuani", "JUNGLE"),
        ("Orianna", "MIDDLE"),
        ("Caitlyn", "BOTTOM"),
        ("Lulu", "UTILITY"),
        ("Nasus", "MIDDLE"),
        ("Vi", "JUNGLE"),
        ("Ahri", "TOP"),
        ("Jinx", "BOTTOM"),
        ("Thresh", "UTILITY"),
    ];
    let players: Vec<Value> = (0..)
        .zip(players)
        .map(|(i, (champion, position))| {
            json!({
                "summonerName": format!("Nom{i}"), "riotIdGameName": format!("Nom{i}"),
                "riotId": format!("Nom{i}#TAG{i}"), "championName": champion,
                "rawChampionName": format!("game_character_displayname_{champion}"),
                "team": if i < 5 { "ORDER" } else { "CHAOS" }, "position": position,
                "level": 6, "scores": {"creepScore": 50}, "isDead": false, "respawnTimer": 0.0,
                "items": [],
            })
        })
        .collect();
    json!({
        "activePlayer": {"summonerName": "Nom0", "riotId": "Nom0#TAG0", "riotIdGameName": "Nom0",
                         "currentGold": 500.0, "abilities": {}},
        "allPlayers": players,
        "events": {"Events": []},
        "gameData": {"gameTime": time},
    })
}

/// Du relevé de la Live Client API à l'analyse corrigée, par les deux tâches.
#[tokio::test]
async fn postes_corriges_par_le_releve_de_la_partie() {
    let recorded = Recorded::new(&case_of(DODGE), |replay| replay).await;
    let mut monitor = recorded.monitor();
    let mut game = LiveGame::new(Arc::clone(&recorded.shared), Arc::clone(&recorded.lcu));
    for t in (139..300).map(|s| s * 1000) {
        recorded.seek(t);
        monitor.tick().await;
    }
    let mut events = recorded.shared.events();
    let written = recorded.replay.writes().len();
    for (t, time) in (310..340).zip(1_u32..) {
        recorded.seek(t * 1000);
        let data = live_data(f64::from(time));
        recorded.replay.fail(LIVE, Reply::Ok(data));
        monitor.tick().await;
        game.step().await;
    }
    let corrected: Vec<Value> = drain(&mut events)
        .into_iter()
        .filter_map(|event| match event {
            Event::Final(Some(analysis)) => analysis.reality,
            _ => None,
        })
        .collect();
    assert_eq!(corrected.len(), 1, "{corrected:?}");
    assert_eq!(corrected[0]["state"], "corrected");
    let moved: Vec<&Value> = corrected[0]["mismatches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| &m["champion"])
        .collect();
    assert_eq!(moved, ["Ahri", "Nasus"]);
    assert_eq!(
        recorded.replay.writes().len(),
        written,
        "rien d'écrit en partie"
    );
}

/// Attend un événement, une minute au plus ; rend ceux reçus, lui compris.
async fn wait_for(
    events: &mut broadcast::Receiver<Event>,
    what: &str,
    wanted: impl Fn(&Event) -> bool,
) -> Vec<Event> {
    let read = async {
        let mut seen = Vec::new();
        loop {
            seen.push(events.recv().await.unwrap());
            if wanted(&seen[seen.len() - 1]) {
                return seen;
            }
        }
    };
    tokio::time::timeout(Duration::from_mins(1), read)
        .await
        .unwrap_or_else(|_| panic!("{what} jamais reçu"))
}

/// Les vraies tâches, en temps réel : la capture panique, la draft se joue pendant qu'elle est à terre,
/// puis la tâche relancée range la partie.
#[tokio::test]
async fn panic_de_la_capture_la_draft_continue_et_la_tache_repart() {
    let recorded = Recorded::new(&case_of(GAME), Faulty::wrap).await;
    recorded.lcu.trapped.store(true, Ordering::SeqCst);
    let mut events = recorded.shared.events();
    let (stop, stopped) = watch::channel(false);
    let running = tokio::spawn(
        recorded
            .monitor()
            .run(Arc::clone(&recorded.lcu), stopped.clone()),
    );
    let panicked = wait_for(&mut events, "panic", |e| matches!(e, Event::Alert(_))).await;
    assert_eq!(
        alerts(&panicked),
        ["Live Coach, après-partie relancé : historique piégé"]
    );
    recorded.lcu.sprung.notified().await;

    // Capture toujours piégée : premier survol, puis les dix picks et la prédiction.
    recorded.seek(21_000);
    wait_for(&mut events, "premier survol", |e| {
        matches!(e, Event::Recommendation { .. })
    })
    .await;
    recorded.seek(150_000);
    wait_for(&mut events, "analyse", |e| {
        matches!(e, Event::Final(Some(_)))
    })
    .await;
    let shared = &recorded.shared;

    // Fin de partie : elle panique encore, puis, le piège levé, la tâche relancée range la partie. Le
    // panic s'attend lui-même, pas son alerte : sans pas réussi depuis le premier (draft jouée en moins
    // de `TASK_RESTART_S`), `serve` ne l'annonce pas une seconde fois.
    recorded.seek(1_670_000);
    tokio::time::timeout(Duration::from_mins(1), recorded.lcu.sprung.notified())
        .await
        .expect("second panic jamais venu");
    recorded.lcu.trapped.store(false, Ordering::SeqCst);
    recorded.seek(recorded.replay.end_ms());
    let captured = |e: &Event| matches!(e, Event::PostGame(PostGameEvent::Captured { .. }));
    wait_for(&mut events, "capture", captured).await;
    assert_eq!(list_games(&shared.db).await.unwrap().len(), 1);
    assert_eq!(list_predictions(&shared.db).await.unwrap().len(), 1);
    stop.send(true).unwrap();
    running.await.unwrap();
}
