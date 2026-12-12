//! Collecte (SPEC-66, tâche 356) : files de travail, 429, pauses, amorçage, purge. Bases en mémoire,
//! faux client, horloge manuelle.

#![allow(clippy::unwrap_used)]

mod common;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use common::{FakeLcu, START_MS, alerts, drain};
use ls_db::repo::crawl::{
    CrawlGameRow, add_player, discover_game, has_history, insert_crawl_games, mark_visited,
    next_game, next_player, progress, stored_raw, version_counts,
};
use ls_db::repo::games::{GameRow, RawGame, insert_game_if_absent, upsert_account};
use ls_db::{CrawlDb, Db};
use ls_domain::config::lcu::CREDENTIALS_RETRY_S;
use ls_domain::config::winprob::{CRAWL_BACKOFF_S, CRAWL_REQUEST_INTERVAL_S};
use ls_lcu::Reply;
use ls_live::{Clock, Crawler, PhaseInfo, PhaseKind, Shared, Step};
use serde_json::{Value, json};

const DAY_MS: i64 = 86_400_000;

async fn setup() -> (Arc<Shared>, CrawlDb, Arc<FakeLcu>, Crawler<FakeLcu>) {
    let db = Db::open_in_memory().await.unwrap();
    let crawl = CrawlDb::open_in_memory().await.unwrap();
    let shared = Shared::new(db, Some(crawl.clone()), Clock::manual(START_MS));
    set_phase(&shared, Some("Lobby"));
    let lcu = Arc::new(FakeLcu::default());
    let crawler = Crawler::new(Arc::clone(&shared), Arc::clone(&lcu));
    (shared, crawl, lcu, crawler)
}

fn set_phase(shared: &Shared, phase: Option<&str>) {
    shared.phase.send_replace(PhaseInfo {
        phase: phase.map(str::to_owned),
        kind: PhaseKind::of(phase),
        since_ms: START_MS,
    });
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

/// Entrée de l'historique d'un joueur.
fn entry(game_id: i64, queue_id: i64, created_ms: i64) -> Value {
    json!({
        "gameId": game_id, "queueId": queue_id, "gameCreation": created_ms, "gameDuration": 1800,
        "participants": [{
            "championId": 7,
            "stats": {"win": true, "kills": 1, "deaths": 2, "assists": 3,
                      "totalMinionsKilled": 100, "neutralMinionsKilled": 10},
        }],
    })
}

fn history(entries: &[Value]) -> Value {
    json!({"games": {"games": entries}})
}

/// Une partie lue : un participant et une identité par `puuid`.
fn game_json(created_ms: i64, version: &str, puuids: &[&str]) -> Value {
    // Au moins un participant : sans lui, la partie est illisible.
    let participants: Vec<Value> = (1..=puuids.len().max(1))
        .map(|id| json!({"participantId": id, "teamId": 100, "championId": id, "stats": {}}))
        .collect();
    let identities: Vec<Value> = (1..).zip(puuids).map(|(id, puuid)| {
        json!({"participantId": id, "player": {"puuid": puuid, "summonerName": "Nom"}})
    }).collect();
    json!({
        "queueId": 420, "gameVersion": version, "gameCreation": created_ms, "gameDuration": 1800,
        "teams": [{"teamId": 100, "win": "Win"}],
        "participants": participants, "participantIdentities": identities,
    })
}

fn timeline_json() -> Value {
    json!({"frames": [{"timestamp": 0, "participantFrames": {}}]})
}

fn serve_game(lcu: &FakeLcu, id: i64, game: Value) {
    lcu.set(&game_path(id), game);
    lcu.set(&timeline_path(id), timeline_json());
}

async fn discover(crawl: &CrawlDb, games: &[(i64, i64, i64)], players: &[(&str, i64, i64)]) {
    let mut tx = crawl.begin().await.unwrap();
    for &(id, depth, created_ms) in games {
        discover_game(&mut tx, id, 420, created_ms, depth)
            .await
            .unwrap();
    }
    for &(puuid, depth, priority) in players {
        add_player(&mut tx, puuid, depth, priority, false, START_MS)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}

async fn unvisited(crawl: &CrawlDb) -> i64 {
    progress(crawl, 0).await.unwrap().players
}

fn interval() -> Duration {
    Duration::from_secs_f64(CRAWL_REQUEST_INTERVAL_S)
}

#[tokio::test]
async fn les_parties_puis_les_joueurs_dans_l_ordre_des_files() {
    let (_, crawl, lcu, mut crawler) = setup().await;
    let t = START_MS - 3_600_000;
    // A (profondeur 1, ancienne), B (profondeur 1, récente), C (profondeur 2, la plus récente).
    discover(
        &crawl,
        &[(1, 1, t), (2, 1, t + 1000), (3, 2, t + 2000)],
        &[("p1", 1, 5), ("p2", 1, 9), ("p3", 2, 99)],
    )
    .await;
    let mut reads = Vec::new();
    for _ in 0..6 {
        assert_eq!(crawler.step().await, interval());
        reads.extend(lcu.take_reads());
    }
    let expected = [
        game_path(2),
        game_path(1),
        game_path(3),
        history_path("p2"),
        history_path("p1"),
        history_path("p3"),
    ];
    assert_eq!(reads, expected);
    assert_eq!(
        next_game(&crawl).await.unwrap(),
        None,
        "illisibles : plus demandées"
    );
    assert_eq!(unvisited(&crawl).await, 0);
}

#[tokio::test]
async fn la_couverture_passe_avant_les_parties_a_lire() {
    let (_, crawl, lcu, mut crawler) = setup().await;
    let t = START_MS - 3_600_000;
    discover(&crawl, &[(10, 1, t + 1000), (11, 1, t)], &[]).await;
    serve_game(&lcu, 10, game_json(t, "16.20.1.1", &["a", "b", "c"]));
    for puuid in ["a", "b", "c"] {
        lcu.set(&history_path(puuid), history(&[entry(10, 420, t)]));
    }
    crawler.step().await;
    assert_eq!(lcu.take_reads(), [game_path(10), timeline_path(10)]);
    assert_eq!(
        unvisited(&crawl).await,
        3,
        "joueurs de la partie, à profondeur 2"
    );

    for puuid in ["a", "b", "c"] {
        crawler.step().await;
        assert_eq!(
            lcu.take_reads(),
            [history_path(puuid)],
            "couverture d'abord"
        );
        assert!(has_history(&crawl, puuid, 10).await.unwrap());
    }
    assert_eq!(
        unvisited(&crawl).await,
        3,
        "la couverture ne marque personne visité"
    );
    crawler.step().await;
    assert_eq!(lcu.take_reads(), [game_path(11)], "puis la partie suivante");
}

#[tokio::test]
async fn une_partie_ancienne_n_est_pas_couverte_mais_ses_joueurs_sont_en_file() {
    let (_, crawl, lcu, mut crawler) = setup().await;
    let created = START_MS - 3 * DAY_MS;
    discover(&crawl, &[(10, 1, created)], &[]).await;
    serve_game(&lcu, 10, game_json(created, "16.20.1.1", &["a", "b"]));
    crawler.step().await;
    assert_eq!(unvisited(&crawl).await, 2);
    crawler.step().await;
    assert_eq!(
        unvisited(&crawl).await,
        1,
        "visité par la file des joueurs, pas par la couverture"
    );
}

#[tokio::test]
async fn la_profondeur_maximale_n_ajoute_pas_de_joueurs() {
    let (_, crawl, lcu, mut crawler) = setup().await;
    let created = START_MS - 3_600_000;
    discover(&crawl, &[(10, 2, created)], &[]).await;
    serve_game(&lcu, 10, game_json(created, "16.20.1.1", &["a", "b"]));
    crawler.step().await;
    assert_eq!(next_player(&crawl).await.unwrap(), None);
    assert!(
        stored_raw(&crawl, 10).await.unwrap().is_some(),
        "la partie est rangée"
    );
}

#[tokio::test]
async fn un_429_recule_la_collecte_de_quinze_minutes() {
    let (shared, crawl, lcu, mut crawler) = setup().await;
    let mut events = shared.events();
    discover(&crawl, &[(1, 1, START_MS - 1000)], &[]).await;
    lcu.reply(&game_path(1), Reply::Status(429));
    crawler.step().await;
    assert_eq!(lcu.take_reads(), [game_path(1)]);
    let hold = shared.crawl_hold_until_ms.load(Ordering::Relaxed);
    assert_eq!(hold, START_MS + 900_000);
    assert!((CRAWL_BACKOFF_S - 900.0).abs() < f64::EPSILON);
    let events = drain(&mut events);
    assert!(
        alerts(&events).iter().any(|m| m.contains("429")),
        "{events:?}"
    );
    assert_eq!(
        next_game(&crawl).await.unwrap(),
        Some((1, 1)),
        "pas marquée illisible"
    );

    shared.clock.advance(899_999);
    crawler.step().await;
    assert!(lcu.take_reads().is_empty(), "toujours en recul");
    shared.clock.advance(1);
    crawler.step().await;
    assert_eq!(lcu.take_reads(), [game_path(1)], "le recul est fini");
}

#[tokio::test]
async fn un_429_sur_un_historique_recule_aussi() {
    let (shared, crawl, lcu, mut crawler) = setup().await;
    discover(&crawl, &[], &[("p1", 1, 1)]).await;
    lcu.reply(&history_path("p1"), Reply::Status(429));
    crawler.step().await;
    assert_eq!(
        shared.crawl_hold_until_ms.load(Ordering::Relaxed),
        START_MS + 900_000
    );
    assert_eq!(unvisited(&crawl).await, 1, "à revisiter");
}

#[tokio::test]
async fn la_collecte_se_tait_en_draft_a_l_acceptation_et_avec_l_eclaireur() {
    let (shared, crawl, lcu, mut crawler) = setup().await;
    discover(&crawl, &[(1, 1, START_MS - 1000)], &[]).await;
    for phase in ["ChampSelect", "ReadyCheck"] {
        set_phase(&shared, Some(phase));
        assert_eq!(crawler.step().await, interval());
        assert!(lcu.take_reads().is_empty(), "{phase}");
    }
    set_phase(&shared, Some("Lobby"));
    shared.scout_active.send_replace(true);
    crawler.step().await;
    assert!(lcu.take_reads().is_empty(), "éclaireur actif");

    shared.scout_active.send_replace(false);
    set_phase(&shared, None);
    let retry = Duration::from_secs_f64(CREDENTIALS_RETRY_S);
    assert_eq!(
        crawler.step().await,
        retry,
        "client fermé : identifiants à relire"
    );
    assert!(lcu.take_reads().is_empty(), "client fermé");

    set_phase(&shared, Some("Lobby"));
    crawler.step().await;
    assert_eq!(lcu.take_reads(), [game_path(1)], "la collecte reprend");
}

#[tokio::test]
async fn sans_reponse_le_travail_est_remis_et_un_404_rend_la_partie_illisible() {
    let (shared, crawl, lcu, mut crawler) = setup().await;
    let mut events = shared.events();
    discover(&crawl, &[(1, 1, START_MS - 1000)], &[]).await;
    for reply in [Reply::Yielded, Reply::Unreachable] {
        lcu.reply(&game_path(1), reply);
        crawler.step().await;
        assert_eq!(next_game(&crawl).await.unwrap(), Some((1, 1)));
    }
    assert_eq!(shared.crawl_hold_until_ms.load(Ordering::Relaxed), 0);
    assert!(drain(&mut events).is_empty(), "ni échec ni alerte");

    lcu.reply(&game_path(1), Reply::Status(404));
    crawler.step().await;
    assert_eq!(next_game(&crawl).await.unwrap(), None);
}

#[tokio::test]
async fn sans_timeline_la_partie_est_remise_puis_rangee_sans_elle() {
    let (_, crawl, lcu, mut crawler) = setup().await;
    let created = START_MS - 3_600_000;
    discover(&crawl, &[(1, 1, created)], &[]).await;
    lcu.set(&game_path(1), game_json(created, "16.20.1.1", &["a"]));
    lcu.reply(&timeline_path(1), Reply::Yielded);
    crawler.step().await;
    assert_eq!(
        next_game(&crawl).await.unwrap(),
        Some((1, 1)),
        "timeline remise à plus tard"
    );
    lcu.reply(&timeline_path(1), Reply::Status(404));
    crawler.step().await;
    assert_eq!(next_game(&crawl).await.unwrap(), None);
    let raw: Value = serde_json::from_str(&stored_raw(&crawl, 1).await.unwrap().unwrap()).unwrap();
    assert_eq!(raw["timeline"], Value::Null);
}

#[tokio::test]
async fn la_visite_range_l_historique_et_ne_decouvre_que_les_parties_classees_recentes() {
    let (_, crawl, lcu, mut crawler) = setup().await;
    discover(&crawl, &[], &[("p1", 2, 1)]).await;
    let recent = START_MS - 3_600_000;
    let entries = [
        entry(100, 420, recent),
        entry(101, 450, recent),
        entry(102, 440, START_MS - 43 * DAY_MS),
    ];
    lcu.set(&history_path("p1"), history(&entries));
    crawler.step().await;
    assert_eq!(
        next_game(&crawl).await.unwrap(),
        Some((100, 2)),
        "à la profondeur du joueur"
    );
    assert_eq!(unvisited(&crawl).await, 0);
    assert!(has_history(&crawl, "p1", 100).await.unwrap());
    assert!(
        !has_history(&crawl, "p1", 101).await.unwrap(),
        "file non classée"
    );
    assert!(
        has_history(&crawl, "p1", 102).await.unwrap(),
        "historique gardé même vieux"
    );
    assert_eq!(
        progress(&crawl, 0).await.unwrap().pending,
        1,
        "la trop vieille n'est pas à lire"
    );
}

#[tokio::test]
async fn un_joueur_injoignable_reste_a_visiter() {
    let (_, crawl, lcu, mut crawler) = setup().await;
    discover(&crawl, &[], &[("p1", 1, 1)]).await;
    lcu.reply(&history_path("p1"), Reply::Unreachable);
    crawler.step().await;
    assert_eq!(unvisited(&crawl).await, 1);
}

/// Une partie de moi dans la base de l'application : moi (participant 3), `x` et `y`.
async fn my_game(db: &Db, id: i64, created_ms: i64) {
    let account = upsert_account(db, "me").await.unwrap();
    let row = GameRow {
        id,
        account_id: account,
        queue_id: 420,
        created_ms,
        duration_s: Some(1800),
        participant_id: Some(3),
        captured_ms: created_ms,
    };
    let game = json!({
        "gameCreation": created_ms,
        "participantIdentities": [
            {"participantId": 1, "player": {"puuid": "x"}},
            {"participantId": 2, "player": {"puuid": "y"}},
            {"participantId": 3, "player": {"puuid": "me"}},
        ],
    });
    let raw = RawGame {
        game: game.to_string(),
        timeline: None,
        eog: None,
    };
    assert!(insert_game_if_absent(db, &row, &raw).await.unwrap());
}

#[tokio::test]
async fn l_amorcage_revisite_les_joueurs_de_mes_parties_une_seule_fois_par_partie() {
    let (shared, crawl, _, mut crawler) = setup().await;
    set_phase(&shared, Some("ChampSelect")); // l'amorçage ne dépend pas de la pause
    let mut tx = crawl.begin().await.unwrap();
    add_player(&mut tx, "x", 1, 100, false, START_MS)
        .await
        .unwrap();
    mark_visited(&mut tx, "x", 100, START_MS).await.unwrap();
    tx.commit().await.unwrap();
    my_game(&shared.db, 1, START_MS - 7_200_000).await;
    assert_eq!(unvisited(&crawl).await, 0);

    crawler.step().await;
    // x revisité (partie plus récente que sa visite), y nouveau, moi (profondeur 0) jamais.
    assert_eq!(unvisited(&crawl).await, 2);

    let mut tx = crawl.begin().await.unwrap();
    mark_visited(&mut tx, "x", 100, START_MS).await.unwrap();
    tx.commit().await.unwrap();
    my_game(&shared.db, 2, START_MS - 3_600_000).await;
    crawler.step().await;
    assert_eq!(
        unvisited(&crawl).await,
        1,
        "sans signal, la nouvelle partie attend"
    );
    shared.seed.notify_one();
    crawler.step().await;
    assert_eq!(
        unvisited(&crawl).await,
        2,
        "x revisité pour la nouvelle partie"
    );
    crawler.step().await;
    assert_eq!(
        unvisited(&crawl).await,
        2,
        "une partie déjà amorcée ne rouvre rien"
    );
}

fn stored_rows(
    range: std::ops::Range<i64>,
    version: Option<&str>,
    created_ms: i64,
) -> Vec<CrawlGameRow> {
    range
        .map(|game_id| CrawlGameRow {
            game_id,
            queue_id: Some(420),
            game_version: version.map(str::to_owned),
            created_ms: created_ms + game_id,
            duration_s: Some(1800),
            blue_win: Some(1),
            depth: 1,
            read_ms: Some(START_MS),
            raw_zst: Some(vec![1]),
        })
        .collect()
}

async fn fill(crawl: &CrawlDb, rows: &[CrawlGameRow]) {
    let mut tx = crawl.begin().await.unwrap();
    insert_crawl_games(&mut tx, rows).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn la_purge_ne_garde_que_le_dernier_patch_une_fois_ses_cinq_mille_parties_atteintes() {
    let (shared, crawl, _, mut crawler) = setup().await;
    set_phase(&shared, Some("ChampSelect"));
    let recent = START_MS - DAY_MS;
    fill(&crawl, &stored_rows(1..5001, Some("16.20.1.1"), recent)).await;
    fill(&crawl, &stored_rows(6000..6003, Some("16.19.1.1"), recent)).await;
    fill(&crawl, &stored_rows(7000..7003, Some("16.18.1.1"), recent)).await;
    fill(&crawl, &stored_rows(8000..8001, None, recent)).await;
    fill(
        &crawl,
        &stored_rows(9000..9001, Some("16.20.1.1"), START_MS - 50 * DAY_MS),
    )
    .await;
    my_game(&shared.db, 1, START_MS - 7_200_000).await; // une partie neuve déclenche la purge
    crawler.step().await;
    let counts = version_counts(&crawl, 0).await.unwrap();
    assert_eq!(
        counts,
        [("16.20.1.1".to_owned(), 5000)],
        "ni anciens patchs, ni partie de 50 jours"
    );
    assert_eq!(
        progress(&crawl, 0).await.unwrap().read,
        5001,
        "sans version : gardée"
    );
}

#[tokio::test]
async fn la_purge_garde_les_patchs_recents_tant_que_le_dernier_est_trop_petit() {
    let (shared, crawl, _, mut crawler) = setup().await;
    set_phase(&shared, Some("ChampSelect"));
    let recent = START_MS - DAY_MS;
    fill(&crawl, &stored_rows(1..4, Some("16.20.1.1"), recent)).await;
    fill(&crawl, &stored_rows(10..13, Some("16.19.1.1"), recent)).await;
    my_game(&shared.db, 1, START_MS - 7_200_000).await;
    crawler.step().await;
    let versions: Vec<String> = version_counts(&crawl, 0)
        .await
        .unwrap()
        .into_iter()
        .map(|v| v.0)
        .collect();
    assert_eq!(
        versions,
        ["16.19.1.1", "16.20.1.1"],
        "moins de 5000 parties : le patch d'avant reste"
    );
}

#[tokio::test]
async fn la_purge_borne_les_parties_lues_au_plafond_en_retirant_les_plus_anciennes() {
    let (shared, crawl, _, mut crawler) = setup().await;
    set_phase(&shared, Some("ChampSelect"));
    let recent = START_MS - DAY_MS;
    fill(&crawl, &stored_rows(1..100_002, Some("16.20.1.1"), recent)).await;
    my_game(&shared.db, 1, START_MS - 7_200_000).await;
    crawler.step().await;
    assert_eq!(progress(&crawl, 0).await.unwrap().read, 100_000);
    assert!(
        matches!(stored_raw(&crawl, 1).await, Ok(None)),
        "la plus ancienne est partie"
    );
    assert!(
        !matches!(stored_raw(&crawl, 2).await, Ok(None)),
        "la suivante reste"
    );
}

#[tokio::test]
async fn la_purge_passe_toutes_les_cinq_cents_lectures() {
    let (_, crawl, lcu, mut crawler) = setup().await;
    let recent = START_MS - DAY_MS;
    fill(&crawl, &stored_rows(1..5001, Some("16.20.1.1"), recent)).await;
    fill(&crawl, &stored_rows(6000..6003, Some("16.19.1.1"), recent)).await;
    let pending: Vec<(i64, i64, i64)> = (10_000..10_500).map(|id| (id, 1, recent + id)).collect();
    discover(&crawl, &pending, &[]).await;
    for (id, _, created) in &pending {
        serve_game(&lcu, *id, game_json(*created, "16.20.1.1", &[]));
    }
    let old_patch = || async { version_counts(&crawl, 0).await.unwrap().len() };
    for _ in 0..499 {
        crawler.step().await;
    }
    assert_eq!(old_patch().await, 2, "499 lectures : rien n'est purgé");
    crawler.step().await;
    assert_eq!(old_patch().await, 1, "la 500e purge l'ancien patch");
}

#[tokio::test]
async fn une_base_en_erreur_n_arrete_rien_et_ne_s_annonce_qu_une_fois() {
    let (shared, crawl, _, mut crawler) = setup().await;
    let mut events = shared.events();
    crawl.pool().close().await;
    for _ in 0..3 {
        assert_eq!(crawler.step().await, interval());
    }
    let events = drain(&mut events);
    assert_eq!(
        alerts(&events).len(),
        2,
        "amorçage puis travail, chacun une fois : {events:?}"
    );
}

#[tokio::test]
async fn sans_base_de_collecte_rien_ne_se_passe() {
    let db = Db::open_in_memory().await.unwrap();
    let shared = Shared::new(db, None, Clock::manual(START_MS));
    set_phase(&shared, Some("Lobby"));
    let lcu = Arc::new(FakeLcu::default());
    let mut crawler = Crawler::new(Arc::clone(&shared), Arc::clone(&lcu));
    crawler.step().await;
    assert!(lcu.take_reads().is_empty());
}
