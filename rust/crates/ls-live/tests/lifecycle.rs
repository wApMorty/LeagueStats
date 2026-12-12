//! Cycle de vie de la boucle (SPEC-66, tâche 353) : file trouvée, esquive, sortie de champ select,
//! éclaireur, journal des tours, reprise après un `panic`.

#![allow(clippy::unwrap_used)]

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{CHAMP_SELECT, FakeLcu, FakePages, GAMEFLOW, alerts, drain, shared};
use ls_db::Db;
use ls_db::repo::settings::{SettingsRow, insert_settings};
use ls_domain::config::lcu::{TASK_RESTART_S, TICK_LOG_FILENAME};
use ls_lcu::{Lcu, Method, Reply};
use ls_live::{Event, Journal, Monitor, PhaseKind, Shared, Step, serve};
use serde_json::{Value, json};
use tokio::sync::watch;

const ACCEPT: &str = "/lol-matchmaking/v1/ready-check/accept";

async fn enable_auto_accept(db: &Db) {
    let mut tx = db.begin().await.unwrap();
    let settings = SettingsRow {
        id: 1,
        auto_hover: None,
        auto_accept_queue: Some(true),
        auto_ban_hover: None,
        active_pool_id: None,
        motion: None,
        active_strategy: None,
        meta_role: None,
        scrape_tier: None,
    };
    insert_settings(&mut tx, &settings).await.unwrap();
    tx.commit().await.unwrap();
}

fn monitor(shared: &Arc<Shared>, lcu: &Arc<FakeLcu>) -> Monitor<FakeLcu, FakePages> {
    Monitor::new(
        Arc::clone(shared),
        Arc::clone(lcu),
        Arc::new(FakePages::default()),
        None,
    )
}

fn accepted(lcu: &FakeLcu) -> usize {
    let writes = lcu.take_writes();
    assert!(writes.iter().all(|w| w.0 == Method::Post && w.1 == ACCEPT));
    writes.len()
}

#[tokio::test]
async fn file_acceptee_une_fois_puis_de_nouveau_apres_le_delai() {
    let shared = shared().await;
    enable_auto_accept(&shared.db).await;
    let lcu = Arc::new(FakeLcu::default());
    let mut monitor = monitor(&shared, &lcu);
    lcu.phase("Matchmaking");
    monitor.tick().await;
    assert_eq!(accepted(&lcu), 0);

    lcu.phase("ReadyCheck");
    monitor.tick().await;
    assert_eq!(accepted(&lcu), 1);
    shared.clock.advance(5_000);
    monitor.tick().await;
    assert_eq!(accepted(&lcu), 0, "déjà acceptée");
    shared.clock.advance(1);
    monitor.tick().await;
    assert_eq!(accepted(&lcu), 1, "encore proposée : une autre partie");

    lcu.phase("Matchmaking");
    monitor.tick().await;
    lcu.phase("ReadyCheck");
    monitor.tick().await;
    assert_eq!(accepted(&lcu), 1, "un joueur a refusé, nouvelle file");
}

#[tokio::test]
async fn acceptation_refusee_retentee_au_tour_suivant() {
    let shared = shared().await;
    enable_auto_accept(&shared.db).await;
    let lcu = Arc::new(FakeLcu::default());
    let mut monitor = monitor(&shared, &lcu);
    lcu.phase("ReadyCheck");
    lcu.reply(ACCEPT, Reply::Status(500));
    monitor.tick().await;
    lcu.set(ACCEPT, json!({}));
    monitor.tick().await;
    monitor.tick().await;
    assert_eq!(accepted(&lcu), 2);
}

#[tokio::test]
async fn file_jamais_acceptee_sans_le_reglage() {
    let shared = shared().await;
    let lcu = Arc::new(FakeLcu::default());
    let mut monitor = monitor(&shared, &lcu);
    lcu.phase("ReadyCheck");
    monitor.tick().await;
    assert_eq!(accepted(&lcu), 0);
}

#[tokio::test]
async fn phase_publiee_a_chaque_changement() {
    let shared = shared().await;
    let mut events = shared.events();
    let lcu = Arc::new(FakeLcu::default());
    let mut monitor = monitor(&shared, &lcu);
    for phase in ["Lobby", "Lobby", "ChampSelect"] {
        lcu.phase(phase);
        monitor.tick().await;
    }
    let kinds: Vec<PhaseKind> = drain(&mut events)
        .iter()
        .filter_map(|e| match e {
            Event::Phase(info) => Some(info.kind),
            _ => None,
        })
        .collect();
    assert_eq!(kinds, [PhaseKind::Idle, PhaseKind::Draft]);
    assert!(shared.draft_pending() && shared.crawl_paused());
}

fn cleared(events: &[Event]) -> usize {
    let empty = |e: &&Event| matches!(e, Event::Draft(None));
    events.iter().filter(empty).count()
}

#[tokio::test]
async fn ecran_de_draft_vide_apres_trois_tours_dehors() {
    let shared = shared().await;
    let mut events = shared.events();
    let lcu = Arc::new(FakeLcu::default());
    let mut monitor = monitor(&shared, &lcu);
    lcu.phase("ChampSelect");
    monitor.tick().await;
    lcu.phase("GameStart");
    monitor.tick().await;
    monitor.tick().await;
    assert_eq!(cleared(&drain(&mut events)), 0);
    monitor.tick().await;
    assert_eq!(cleared(&drain(&mut events)), 1);
    monitor.tick().await;
    assert_eq!(cleared(&drain(&mut events)), 0, "une seule fois");
}

#[tokio::test]
async fn client_muet_en_draft_garde_la_phase_dix_secondes() {
    let shared = shared().await;
    let lcu = Arc::new(FakeLcu::default());
    let mut monitor = monitor(&shared, &lcu);
    lcu.phase("ChampSelect");
    monitor.tick().await;
    lcu.close();
    shared.clock.advance(9_000);
    monitor.tick().await;
    assert!(shared.draft_pending());
    shared.clock.advance(1_000);
    monitor.tick().await;
    assert_eq!(shared.phase.borrow().kind, PhaseKind::Closed);
}

fn gameflow(players: usize) -> Value {
    let team = |from: usize, to: usize| -> Vec<Value> {
        (from..to.min(players))
            .map(|n| json!({"puuid": format!("p{n:04}"), "championId": n + 1}))
            .collect()
    };
    json!({"phase": "InProgress", "gameData": {"teamOne": team(0, 5), "teamTwo": team(5, 10)}})
}

#[tokio::test]
async fn dix_joueurs_donnes_une_fois_puis_oublies_a_la_draft_suivante() {
    let shared = shared().await;
    let mut events = shared.events();
    let lcu = Arc::new(FakeLcu::default());
    let dir = tempfile::tempdir().unwrap();
    let mut monitor = Monitor::new(
        Arc::clone(&shared),
        Arc::clone(&lcu),
        Arc::new(FakePages::default()),
        Some(Journal::new(dir.path())),
    );
    lcu.phase("InProgress");
    lcu.set(GAMEFLOW, gameflow(9));
    monitor.tick().await;
    assert!(shared.players.borrow().is_none(), "il en manque un");
    lcu.set(GAMEFLOW, gameflow(10));
    monitor.tick().await;
    let players = shared.players.borrow().clone().unwrap();
    assert_eq!(players.len(), 10);
    assert_eq!((players[0].team, players[9].team), (100, 200));
    assert_eq!(players[9].champion_id, Some(10));
    lcu.take_reads();
    monitor.tick().await;
    assert!(!lcu.take_reads().iter().any(|path| path == GAMEFLOW));

    lcu.phase("ChampSelect");
    shared.clock.advance(1_000);
    drain(&mut events);
    monitor.tick().await;
    assert!(shared.players.borrow().is_none());
    let reset = |e: &Event| matches!(e, Event::Final(None));
    assert_eq!(drain(&mut events).iter().filter(|e| reset(e)).count(), 1);

    // Esquive : une seconde draft, sa ligne au journal, aucune au second tour de la même draft.
    monitor.tick().await;
    lcu.phase("Matchmaking");
    monitor.tick().await;
    lcu.phase("ChampSelect");
    monitor.tick().await;
    let journal = std::fs::read_to_string(dir.path().join(TICK_LOG_FILENAME)).unwrap();
    assert_eq!(journal.matches("draft vue 0.0 s après l'entrée").count(), 2);
}

/// Client lent : chaque lecture de la session de champ select avance l'horloge.
struct SlowLcu {
    inner: FakeLcu,
    shared: Arc<Shared>,
    ms: i64,
}

impl Lcu for SlowLcu {
    async fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Reply {
        if path == CHAMP_SELECT {
            self.shared.clock.advance(self.ms);
        }
        self.inner.request(method, path, body).await
    }

    async fn live(&self) -> Option<Value> {
        None
    }
}

async fn journal_of(ms: i64, ticks: usize) -> (String, Vec<String>) {
    let shared = shared().await;
    let mut events = shared.events();
    let lcu = SlowLcu {
        inner: FakeLcu::default(),
        shared: Arc::clone(&shared),
        ms,
    };
    lcu.inner.phase("ChampSelect");
    let dir = tempfile::tempdir().unwrap();
    let mut monitor = Monitor::new(
        Arc::clone(&shared),
        Arc::new(lcu),
        Arc::new(FakePages::default()),
        Some(Journal::new(dir.path())),
    );
    for _ in 0..ticks {
        monitor.tick().await;
    }
    let journal = std::fs::read_to_string(dir.path().join(TICK_LOG_FILENAME)).unwrap_or_default();
    let events = drain(&mut events);
    (
        journal,
        alerts(&events).iter().map(ToString::to_string).collect(),
    )
}

#[tokio::test]
async fn tour_lent_ecrit_au_format_du_python() {
    assert_eq!(journal_of(3_000, 1).await, (String::new(), vec![]));

    let (journal, alerts) = journal_of(3_100, 1).await;
    let (date, line) = journal.trim_end().split_at(20);
    assert_eq!(line, "tour 3.1 s phase=ChampSelect | champ_select 3.1");
    let shape: String = date
        .chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect();
    assert_eq!(shape, "0000-00-00 00:00:00 ");
    assert!(alerts.is_empty());

    let (journal, alerts) = journal_of(16_000, 2).await;
    assert_eq!(journal.lines().count(), 2);
    assert_eq!(
        alerts,
        ["Boucle du Live Coach : 16 s dans champ_select"],
        "une alerte par étape"
    );
}

/// Tâche qui panique à ses deuxième et troisième pas.
struct Fragile {
    steps: Arc<std::sync::atomic::AtomicUsize>,
}

impl Step for Fragile {
    fn name(&self) -> &'static str {
        "capture"
    }

    async fn step(&mut self) -> Duration {
        let n = self.steps.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        assert!(n != 1 && n != 2, "panne {n}");
        Duration::from_secs(1)
    }
}

#[tokio::test]
async fn tache_relancee_apres_un_panic_puis_arretee() {
    let shared = shared().await;
    tokio::time::pause(); // après l'ouverture de la base, que le temps suspendu ferait échouer
    let mut events = shared.events();
    let steps = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (stop, stopped) = watch::channel(false);
    let task = Fragile {
        steps: Arc::clone(&steps),
    };
    let running = tokio::spawn(serve(task, Arc::clone(&shared), stopped));
    // Pas 0, 1 s, pas 1 (panne), 5 s, pas 2 (panne), 5 s, pas 3.
    tokio::time::sleep(Duration::from_secs_f64(1.5 + 2.0 * TASK_RESTART_S)).await;
    assert_eq!(steps.load(std::sync::atomic::Ordering::SeqCst), 4);
    let events = drain(&mut events);
    assert_eq!(
        alerts(&events),
        ["Live Coach, capture relancé : panne 1"],
        "une alerte par panne continue"
    );
    stop.send(true).unwrap();
    running.await.unwrap();
}
