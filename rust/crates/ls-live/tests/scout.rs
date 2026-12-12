//! Éclaireur (SPEC-66, tâche 356) : ordre de lecture, places en vol, cache de `crawl.db`, 429, arrêt.
//! Bases en mémoire, faux client, jamais le vrai.

#![allow(clippy::unwrap_used)]

mod common;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{FakeLcu, START_MS, alerts, drain};
use ls_db::repo::artifacts::{ArtifactRow, insert_artifacts};
use ls_db::repo::crawl::{has_history, progress, store_game, stored_raw};
use ls_db::{CrawlDb, Db};
use ls_lcu::{Lcu, Method, Reply};
use ls_live::{Clock, Event, Player, Scout, ScoutReport, Shared, Step};
use ls_model::winprob::crawl::{prepare_game, unpack};
use ls_model::winprob::form::player_impact;
use ls_model::winprob::model::WinModel;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

const GAME: i64 = 7000;

/// Faux client de l'éclaireur : réponses de `FakeLcu`, plus ce qu'il faut pour observer les places en
/// vol, bloquer les requêtes et rendre un `Yielded` une fois.
#[derive(Default)]
struct TestLcu {
    inner: FakeLcu,
    delay: Duration,
    gate: Option<Semaphore>,
    yield_once: Mutex<BTreeSet<String>>,
    asked: Mutex<Vec<String>>,
    active: [AtomicUsize; 2],
    peak: [AtomicUsize; 2],
    completed: AtomicUsize,
}

impl TestLcu {
    fn slow() -> Self {
        Self {
            delay: Duration::from_millis(15),
            ..Self::default()
        }
    }

    fn gated() -> Self {
        Self {
            gate: Some(Semaphore::new(0)),
            ..Self::default()
        }
    }

    fn release(&self) {
        if let Some(gate) = &self.gate {
            gate.add_permits(1000);
        }
    }

    fn peak(&self, kind: usize) -> usize {
        self.peak[kind].load(Ordering::SeqCst)
    }

    /// Chemins demandés depuis le dernier appel.
    fn take_asked(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }
}

/// 0 : historique d'un joueur ; 1 : partie ou timeline.
fn kind_of(path: &str) -> Option<usize> {
    if path.contains("/matches") {
        Some(0)
    } else if path.contains("/games/") || path.contains("/game-timelines/") {
        Some(1)
    } else {
        None
    }
}

impl Lcu for TestLcu {
    async fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Reply {
        self.asked.lock().unwrap().push(path.to_owned());
        if self.yield_once.lock().unwrap().remove(path) {
            return Reply::Yielded;
        }
        let kind = kind_of(path);
        if let Some(kind) = kind {
            let now = self.active[kind].fetch_add(1, Ordering::SeqCst) + 1;
            self.peak[kind].fetch_max(now, Ordering::SeqCst);
        }
        if !self.delay.is_zero() {
            tokio::time::sleep(self.delay).await;
        }
        if let Some(gate) = &self.gate {
            drop(gate.acquire().await.unwrap());
        }
        self.completed.fetch_add(1, Ordering::SeqCst);
        if let Some(kind) = kind {
            self.active[kind].fetch_sub(1, Ordering::SeqCst);
        }
        self.inner.request(method, path, body).await
    }

    async fn live(&self) -> Option<Value> {
        self.inner.live().await
    }
}

fn history_path(puuid: &str) -> String {
    format!("/lol-match-history/v1/products/lol/{puuid}/matches?begIndex=0&endIndex=19")
}

fn game_path(id: i64) -> String {
    format!("/lol-match-history/v1/games/{id}")
}

fn timeline_path(id: i64) -> String {
    format!("/lol-match-history/v1/game-timelines/{id}")
}

fn puuid(i: usize) -> String {
    format!("a{i}")
}

fn players() -> Vec<Player> {
    (0..10)
        .map(|i| Player {
            puuid: puuid(i),
            champion_id: Some(i64::try_from(i).unwrap() + 1),
            team: if i < 5 { 100 } else { 200 },
        })
        .collect()
}

/// Entrée de l'historique d'un joueur, jouée sur le champion 3.
fn entry(game_id: i64, created_ms: i64) -> Value {
    json!({
        "gameId": game_id, "queueId": 420, "gameCreation": created_ms, "gameDuration": 1800,
        "participants": [{
            "championId": 3,
            "stats": {"win": true, "kills": 1, "deaths": 2, "assists": 3,
                      "totalMinionsKilled": 100, "neutralMinionsKilled": 10},
        }],
    })
}

fn history(entries: &[Value]) -> Value {
    json!({"games": {"games": entries}})
}

fn created(rank: i64) -> i64 {
    START_MS - 3_600_000 - rank * 1000
}

/// Partie à dix joueurs `a0` à `a9`, avec un meurtre qui donne un impact.
fn real_game() -> (Value, Value) {
    let participants: Vec<Value> = (1..=10)
        .map(|id| {
            let team = if id <= 5 { 100 } else { 200 };
            json!({"participantId": id, "teamId": team, "championId": id, "stats": {}})
        })
        .collect();
    let identities: Vec<Value> = (0..10)
        .map(|i| json!({"participantId": i + 1, "player": {"puuid": puuid(i)}}))
        .collect();
    let game = json!({
        "gameId": GAME, "queueId": 420, "gameVersion": "16.20.1.1", "gameCreation": created(0),
        "gameDuration": 1800, "teams": [{"teamId": 100, "win": "Win"}, {"teamId": 200, "win": "Fail"}],
        "participants": participants, "participantIdentities": identities,
    });
    let frame = |t: i64, events: Value| {
        let mut frames = serde_json::Map::new();
        for id in 1..=10 {
            let level = 3 + t / 60_000;
            frames.insert(
                id.to_string(),
                json!({"level": level, "minionsKilled": 20, "jungleMinionsKilled": 0,
                       "totalGold": 1500, "xp": 0, "position": {"x": 1000, "y": 1000}}),
            );
        }
        json!({"timestamp": t, "participantFrames": frames, "events": events})
    };
    let kill = json!([{
        "type": "CHAMPION_KILL", "timestamp": 150_000, "killerId": 1, "victimId": 6,
        "assistingParticipantIds": [2], "position": {"x": 1000, "y": 1000},
    }]);
    let timeline = json!({"frames": [
        frame(0, json!([])), frame(60_000, json!([])), frame(120_000, json!([])),
        frame(180_000, kill),
    ]});
    (game, timeline)
}

fn model() -> WinModel {
    let (inputs, mean, scale) = (vec!["kills".to_owned()], vec![0.0; 2], vec![1.0; 2]);
    WinModel::new(inputs, mean, scale, vec![0.5, 0.0, 0.0], None).unwrap()
}

/// Ce que l'éclaireur doit trouver comme impact de `a0` sur la partie.
fn expected_impact() -> f64 {
    let (game, timeline) = real_game();
    let (_, _, packed) = prepare_game(game.as_object().unwrap(), Some(&timeline)).unwrap();
    let packed = unpack(&packed).unwrap();
    player_impact(&model(), &packed.game, packed.timeline.as_ref(), "a0").unwrap()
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
    crawl: CrawlDb,
    lcu: Arc<TestLcu>,
    scout: Scout<TestLcu>,
}

async fn bench(lcu: TestLcu, with_model: bool) -> Bench {
    let db = Db::open_in_memory().await.unwrap();
    let crawl = CrawlDb::open_in_memory().await.unwrap();
    if with_model {
        install_model(&db).await;
    }
    let shared = Shared::new(db, Some(crawl.clone()), Clock::manual(START_MS));
    let lcu = Arc::new(lcu);
    let scout = Scout::new(Arc::clone(&shared), Arc::clone(&lcu));
    Bench {
        shared,
        crawl,
        lcu,
        scout,
    }
}

impl Bench {
    /// Chaque joueur a joué `games` parties : les siennes (`1000 * rang + i`), dont la première est la
    /// partie commune [`GAME`] si `shared_game`.
    fn serve_histories(&self, ranks: i64, shared_game: bool) {
        for i in 0..10 {
            let me = i64::try_from(i).unwrap();
            let entries: Vec<Value> = (0..ranks)
                .map(|rank| match (rank, shared_game) {
                    (0, true) => entry(GAME, created(0)),
                    _ => entry(1000 * (rank + 1) + me, created(rank)),
                })
                .collect();
            self.lcu
                .inner
                .set(&history_path(&puuid(i)), history(&entries));
        }
    }

    fn serve_game_reads(&self, ranks: i64) {
        for rank in 0..ranks {
            for i in 0..10 {
                let id = 1000 * (rank + 1) + i;
                let (game, timeline) = real_game();
                self.lcu.inner.set(&game_path(id), game);
                self.lcu.inner.set(&timeline_path(id), timeline);
            }
        }
    }

    fn start(&self) {
        self.shared.players.send_replace(Some(players()));
    }

    /// Fait avancer l'éclaireur jusqu'à la fin de l'éclairage.
    async fn run_to_end(&mut self) {
        for _ in 0..300 {
            self.scout.step().await;
            if !*self.shared.scout_active.borrow() {
                return;
            }
        }
        panic!("l'éclaireur ne finit pas");
    }
}

fn last_report(events: &[Event]) -> ScoutReport {
    events
        .iter()
        .rev()
        .find_map(|event| match event {
            Event::Scout(Some(report)) => Some(report.clone()),
            _ => None,
        })
        .expect("aucun relevé publié")
}

#[tokio::test]
async fn les_historiques_un_a_un_puis_les_parties_par_rang_dans_l_ordre_des_joueurs() {
    let mut bench = bench(TestLcu::default(), true).await;
    bench.serve_histories(2, false);
    bench.serve_game_reads(2);
    bench.start();
    bench.run_to_end().await;

    let asked = bench.lcu.take_asked();
    let histories: Vec<String> = (0..10).map(|i| history_path(&puuid(i))).collect();
    assert_eq!(
        asked[..10],
        histories,
        "un historique à la fois, dans l'ordre des joueurs"
    );
    let games: Vec<String> = asked
        .iter()
        .filter(|path| path.contains("/games/"))
        .cloned()
        .collect();
    let expected: Vec<String> = [1000, 2000]
        .iter()
        .flat_map(|base| (0..10).map(move |i| game_path(base + i)))
        .collect();
    assert_eq!(games, expected, "rang 0 des dix joueurs, puis rang 1");
}

#[tokio::test]
async fn un_seul_historique_a_la_fois_et_quatre_places_pendant_le_chargement() {
    let mut bench = bench(TestLcu::slow(), true).await;
    bench.serve_histories(2, false);
    bench.serve_game_reads(2);
    bench.start();
    bench.run_to_end().await;
    assert_eq!(bench.lcu.peak(0), 1, "historiques");
    assert_eq!(bench.lcu.peak(1), 4, "parties");
}

#[tokio::test]
async fn deux_places_en_partie() {
    let mut bench = bench(TestLcu::slow(), true).await;
    bench.serve_histories(2, false);
    bench.serve_game_reads(2);
    bench
        .lcu
        .inner
        .set_live(Some(json!({"gameData": {"gameTime": 12.5}})));
    bench.start();
    bench.run_to_end().await;
    assert_eq!(bench.lcu.peak(1), 2);
}

#[tokio::test]
async fn l_eclaireur_rend_la_forme_et_l_impact_des_dix_joueurs_et_range_ce_qu_il_lit() {
    let mut bench = bench(TestLcu::default(), true).await;
    let mut events = bench.shared.events();
    bench.serve_histories(1, true);
    let (game, timeline) = real_game();
    bench.lcu.inner.set(&game_path(GAME), game);
    bench.lcu.inner.set(&timeline_path(GAME), timeline);
    bench.start();
    bench.scout.step().await;
    assert!(
        *bench.shared.scout_active.borrow(),
        "la collecte se tait pendant l'éclairage"
    );
    bench.run_to_end().await;

    let events = drain(&mut events);
    assert!(alerts(&events).is_empty(), "{events:?}");
    let report = last_report(&events);
    assert_eq!(report.len(), 10);
    let a0 = &report["a0"];
    assert!(a0.ready && !a0.failed);
    assert_eq!((a0.champion_id, a0.team, a0.pending), (Some(1), 100, 0));
    let five = &a0.windows[&5];
    assert_eq!((five.n, five.impact_n, five.on_champion), (1, 1, 0));
    let expected = expected_impact();
    assert!(expected.abs() > 1e-9, "le meurtre doit peser");
    assert!((five.impact.unwrap() - expected).abs() < 1e-9);
    assert_eq!(report["a9"].windows[&5].impact_n, 1);

    assert_eq!(
        bench
            .lcu
            .take_asked()
            .iter()
            .filter(|p| p.contains("/games/"))
            .count(),
        1
    );
    assert!(
        stored_raw(&bench.crawl, GAME).await.unwrap().is_some(),
        "partie rangée"
    );
    assert!(
        has_history(&bench.crawl, "a4", GAME).await.unwrap(),
        "historique rangé"
    );
    assert_eq!(
        progress(&bench.crawl, 0).await.unwrap().players,
        0,
        "joueurs marqués visités"
    );
    assert!(!*bench.shared.scout_active.borrow());
}

#[tokio::test]
async fn une_partie_deja_rangee_est_servie_sans_requete() {
    let mut bench = bench(TestLcu::default(), true).await;
    let mut events = bench.shared.events();
    bench.serve_histories(1, true);
    let (game, timeline) = real_game();
    let (id, meta, packed) = prepare_game(game.as_object().unwrap(), Some(&timeline)).unwrap();
    let mut tx = bench.crawl.begin().await.unwrap();
    store_game(&mut tx, id, &meta, &packed, 1, START_MS)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    bench.start();
    bench.run_to_end().await;

    let asked = bench.lcu.take_asked();
    assert!(
        asked
            .iter()
            .all(|path| !path.contains("/games/") && !path.contains("timelines"))
    );
    let report = last_report(&drain(&mut events));
    let impact = report["a0"].windows[&5].impact.unwrap();
    assert!((impact - expected_impact()).abs() < 1e-9);
}

#[tokio::test]
async fn sans_modele_aucune_partie_n_est_lue_et_rien_ne_s_annonce() {
    let mut bench = bench(TestLcu::default(), false).await;
    let mut events = bench.shared.events();
    bench.serve_histories(2, false);
    bench.start();
    bench.run_to_end().await;
    let asked = bench.lcu.take_asked();
    assert_eq!(asked.len(), 10, "dix historiques, aucune partie");
    let events = drain(&mut events);
    assert!(alerts(&events).is_empty());
    let report = last_report(&events);
    assert!(report.values().all(|form| form.ready && form.pending == 2));
    assert!(report["a0"].windows[&5].impact.is_none());
}

#[tokio::test]
async fn un_429_arrete_les_requetes_et_recule_la_collecte() {
    let mut bench = bench(TestLcu::default(), true).await;
    let mut events = bench.shared.events();
    bench.serve_histories(2, false);
    bench
        .lcu
        .inner
        .reply(&history_path("a3"), Reply::Status(429));
    bench.start();
    bench.run_to_end().await;

    let asked = bench.lcu.take_asked();
    assert_eq!(asked.len(), 4, "a0 à a3 seulement : {asked:?}");
    assert_eq!(
        bench.shared.crawl_hold_until_ms.load(Ordering::Relaxed),
        START_MS + 900_000
    );
    let events = drain(&mut events);
    assert_eq!(
        alerts(&events).iter().filter(|m| m.contains("429")).count(),
        1
    );
    let report = last_report(&events);
    assert!(report["a3"].failed && report["a3"].ready);
    assert!(!report["a4"].ready, "jamais demandé");
}

#[tokio::test]
async fn un_429_sur_une_partie_arrete_aussi_les_suivantes() {
    let mut bench = bench(TestLcu::default(), true).await;
    bench.serve_histories(2, false);
    bench.serve_game_reads(2);
    bench.lcu.inner.reply(&game_path(1000), Reply::Status(429));
    bench.start();
    bench.run_to_end().await;
    let asked = bench.lcu.take_asked();
    let games = asked.iter().filter(|path| path.contains("/games/")).count();
    assert!(games <= 4, "au plus les parties déjà en vol : {games}");
    assert_eq!(
        bench.shared.crawl_hold_until_ms.load(Ordering::Relaxed),
        START_MS + 900_000
    );
}

#[tokio::test]
async fn un_historique_remis_par_la_draft_est_redemande_sans_compter_comme_un_echec() {
    let mut bench = bench(TestLcu::default(), true).await;
    let mut events = bench.shared.events();
    bench.serve_histories(1, false);
    bench.serve_game_reads(1);
    bench
        .lcu
        .yield_once
        .lock()
        .unwrap()
        .insert(history_path("a0"));
    bench.lcu.yield_once.lock().unwrap().insert(game_path(1003));
    bench.start();
    bench.run_to_end().await;

    let asked = bench.lcu.take_asked();
    assert_eq!(
        asked.iter().filter(|p| **p == history_path("a0")).count(),
        2
    );
    assert_eq!(asked.iter().filter(|p| **p == game_path(1003)).count(), 2);
    let events = drain(&mut events);
    assert!(alerts(&events).is_empty());
    let report = last_report(&events);
    assert!(
        report
            .values()
            .all(|form| form.ready && !form.failed && form.pending == 0)
    );
}

#[tokio::test]
async fn un_historique_en_echec_ou_une_partie_illisible_ne_bloquent_pas_les_autres() {
    let mut bench = bench(TestLcu::default(), true).await;
    let mut events = bench.shared.events();
    bench.serve_histories(1, false);
    bench.serve_game_reads(1);
    bench
        .lcu
        .inner
        .reply(&history_path("a0"), Reply::Status(500));
    bench.lcu.inner.reply(&game_path(1005), Reply::Status(404));
    bench.start();
    bench.run_to_end().await;
    let report = last_report(&drain(&mut events));
    assert!(report["a0"].failed && report["a0"].ready);
    assert_eq!(report["a1"].pending, 0);
    assert_eq!(report["a5"].pending, 0, "illisible : plus attendue");
    assert!(report["a5"].windows[&5].impact.is_none());
}

#[tokio::test]
async fn l_arret_jette_les_resultats_en_retard() {
    let mut bench = bench(TestLcu::gated(), true).await;
    let mut events = bench.shared.events();
    bench.serve_histories(1, false);
    bench.start();
    bench.scout.step().await; // la première requête reste bloquée
    assert!(*bench.shared.scout_active.borrow());
    bench.scout.step().await;

    bench.shared.players.send_replace(None);
    bench.scout.step().await;
    assert!(!*bench.shared.scout_active.borrow());
    assert!(
        drain(&mut events)
            .iter()
            .any(|e| matches!(e, Event::Scout(None)))
    );

    bench.lcu.release();
    tokio::time::sleep(Duration::from_millis(50)).await;
    bench.scout.step().await;
    assert_eq!(
        bench.lcu.completed.load(Ordering::SeqCst),
        0,
        "la requête a été abandonnée"
    );
    assert!(!has_history(&bench.crawl, "a0", 1000).await.unwrap());
    assert_eq!(progress(&bench.crawl, 0).await.unwrap().players, 0);
    assert!(
        drain(&mut events)
            .iter()
            .all(|e| !matches!(e, Event::Scout(Some(_)))),
        "rien n'est republié après l'arrêt"
    );
}

#[tokio::test]
async fn les_memes_joueurs_ne_relancent_rien_et_d_autres_joueurs_repartent_de_zero() {
    let mut bench = bench(TestLcu::default(), false).await;
    bench.serve_histories(1, false);
    bench.start();
    bench.run_to_end().await;
    assert_eq!(bench.lcu.take_asked().len(), 10);

    bench.shared.players.send_replace(Some(players()));
    bench.scout.step().await;
    assert!(
        bench.lcu.take_asked().is_empty(),
        "même partie : déjà éclairée"
    );
    assert!(!*bench.shared.scout_active.borrow());

    let others: Vec<Player> = players()
        .into_iter()
        .map(|p| Player {
            puuid: format!("b{}", p.puuid),
            ..p
        })
        .collect();
    bench.shared.players.send_replace(Some(others));
    bench.scout.step().await;
    assert!(
        *bench.shared.scout_active.borrow(),
        "une autre partie : nouvel éclairage"
    );
    bench.scout.step().await;
    assert_eq!(bench.lcu.take_asked(), [history_path("ba0")]);
}

#[tokio::test]
async fn sans_base_de_collecte_l_eclaireur_lit_sans_ranger() {
    let db = Db::open_in_memory().await.unwrap();
    install_model(&db).await;
    let shared = Shared::new(db, None, Clock::manual(START_MS));
    let lcu = Arc::new(TestLcu::default());
    let mut scout = Scout::new(Arc::clone(&shared), Arc::clone(&lcu));
    let mut events = shared.events();
    for i in 0..10 {
        lcu.inner.set(
            &history_path(&puuid(i)),
            history(&[entry(GAME, created(0))]),
        );
    }
    let (game, timeline) = real_game();
    lcu.inner.set(&game_path(GAME), game);
    lcu.inner.set(&timeline_path(GAME), timeline);
    shared.players.send_replace(Some(players()));
    for _ in 0..50 {
        scout.step().await;
        if !*shared.scout_active.borrow() {
            break;
        }
    }
    let events = drain(&mut events);
    assert!(alerts(&events).is_empty());
    let report = last_report(&events);
    assert!(report["a0"].windows[&5].impact.is_some());
}

#[tokio::test]
async fn tant_que_la_draft_garde_le_client_l_eclaireur_attend_sans_rien_publier() {
    let mut bench = bench(TestLcu::default(), false).await;
    let mut events = bench.shared.events();
    bench.serve_histories(1, false);
    let first = history_path(&puuid(0));
    bench.lcu.inner.reply(&first, Reply::Yielded);
    bench.start();
    bench.scout.step().await;
    for _ in 0..3 {
        // Rendue aussitôt, la requête ne doit pas repartir en boucle serrée.
        assert_eq!(bench.scout.step().await, Duration::from_secs(1));
    }
    assert!(drain(&mut events).is_empty());
}
