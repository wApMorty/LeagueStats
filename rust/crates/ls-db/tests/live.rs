//! Requêtes de la boucle du Live Coach (SPEC-66, tâche 353) : parties capturées, prédictions et
//! leurs issues, files et purge de la collecte, dernier modèle. Bases en mémoire, jamais `data/`.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use ls_db::repo::artifacts::{ArtifactRow, insert_artifacts, latest_artifact};
use ls_db::repo::crawl::{
    CrawlGameRow, CrawlProgress, GameMeta, HistoryRow, Purge, add_player, discover_game,
    has_history, insert_crawl_games, mark_self, mark_unavailable, mark_visited, next_game,
    next_player, progress, purge, store_game, store_history, stored_raw, version_counts,
};
use ls_db::repo::games::{
    GameRow, RawGame, RecentGame, captured_ids, insert_game_if_absent, list_accounts, recent_games,
    upsert_account,
};
use ls_db::repo::predictions::{
    NewPrediction, insert_prediction, labelled_game_ids, labelled_rows, list_prediction_picks,
    list_predictions, pending_predictions, set_outcome,
};
use ls_db::{CrawlDb, Db};

fn game(id: i64, account_id: i64, created_ms: i64) -> GameRow {
    GameRow {
        id,
        account_id,
        queue_id: 420,
        created_ms,
        duration_s: Some(1800),
        participant_id: Some(3),
        captured_ms: created_ms + 1,
    }
}

fn raw(text: &str) -> RawGame {
    RawGame {
        game: text.to_owned(),
        timeline: None,
        eog: None,
    }
}

#[tokio::test]
async fn compte_cree_une_fois() {
    let db = Db::open_in_memory().await.unwrap();
    let first = upsert_account(&db, "p0001").await.unwrap();
    assert_eq!(upsert_account(&db, "p0001").await.unwrap(), first);
    assert_ne!(upsert_account(&db, "p0002").await.unwrap(), first);
    assert_eq!(list_accounts(&db).await.unwrap().len(), 2);
}

#[tokio::test]
async fn partie_capturee_une_fois_et_parties_recentes() {
    let db = Db::open_in_memory().await.unwrap();
    let me = upsert_account(&db, "p0001").await.unwrap();
    assert!(
        insert_game_if_absent(&db, &game(1, me, 1000), &raw("un"))
            .await
            .unwrap()
    );
    assert!(
        !insert_game_if_absent(&db, &game(1, me, 1000), &raw("autre"))
            .await
            .unwrap(),
        "déjà capturée"
    );
    assert_eq!(db.raw_game(1).await.unwrap().unwrap().game, "un");
    for (id, created_ms) in [(2, 3000), (3, 2000)] {
        insert_game_if_absent(&db, &game(id, me, created_ms), &raw("x"))
            .await
            .unwrap();
    }
    assert_eq!(captured_ids(&db).await.unwrap(), BTreeSet::from([1, 2, 3]));
    let recent: Vec<RecentGame> = recent_games(&db, 2).await.unwrap();
    assert_eq!(recent.iter().map(|g| g.id).collect::<Vec<_>>(), [2, 3]);
    assert_eq!(recent[0].participant_id, Some(3));
    assert!(
        insert_game_if_absent(&db, &game(4, 99, 1), &raw("x"))
            .await
            .is_err(),
        "compte inconnu"
    );
    assert!(!captured_ids(&db).await.unwrap().contains(&4));
}

fn prediction<'a>(account_id: Option<i64>, created_ms: i64) -> NewPrediction<'a> {
    NewPrediction {
        account_id,
        created_ms,
        strategy: Some("Arbre"),
        model_version: "m1",
        probability: 0.55,
        recommended_champion_id: Some(83),
        picked_champion_id: Some(39),
        adherence_gap_pts: Some(1.5),
        allies: &[(39, Some("top")), (64, None)],
        enemies: &[(2, Some("top"))],
    }
}

async fn pending_ids(db: &Db, limit: i64) -> Vec<i64> {
    let rows = pending_predictions(db, limit).await.unwrap();
    rows.iter().map(|p| p.id).collect()
}

#[tokio::test]
async fn prediction_ecrite_puis_labellisee() {
    let db = Db::open_in_memory().await.unwrap();
    let me = upsert_account(&db, "p0001").await.unwrap();
    let other = upsert_account(&db, "p0002").await.unwrap();
    let a = insert_prediction(&db, &prediction(Some(me), 1_700_000_123_456))
        .await
        .unwrap();
    let b = insert_prediction(&db, &prediction(Some(other), 1_700_000_200_000))
        .await
        .unwrap();

    let rows = list_predictions(&db).await.unwrap();
    assert_eq!(rows[0].strategy.as_deref(), Some("Arbre"));
    assert_eq!(rows[0].outcome, None);
    let picks = list_prediction_picks(&db).await.unwrap();
    assert_eq!(picks.len(), 6);
    assert_eq!(
        (picks[0].side.as_str(), picks[0].slot, picks[0].champion_id),
        ("ally", 0, 39)
    );
    assert_eq!(picks[1].role, None);

    assert_eq!(pending_ids(&db, 10).await, [b, a]);
    assert_eq!(pending_ids(&db, 1).await, [b]);
    let pending = pending_predictions(&db, 10).await.unwrap();
    assert_eq!(pending[1].created_utc, "2023-11-14 22:15:23");
    assert_eq!(pending[1].allies, [39, 64]);
    assert_eq!(pending[1].enemies, [2]);

    assert!(set_outcome(&db, a, true, 777).await.unwrap());
    assert!(
        !set_outcome(&db, b, true, 777).await.unwrap(),
        "une partie ne labellise qu'une prédiction"
    );
    assert!(!set_outcome(&db, 999, true, 1).await.unwrap(), "inconnue");
    assert_eq!(labelled_game_ids(&db).await.unwrap(), BTreeSet::from([777]));
    assert_eq!(
        pending_ids(&db, 10).await,
        [b],
        "le refus laisse la prédiction en attente"
    );

    assert!(set_outcome(&db, b, false, 778).await.unwrap());
    assert_eq!(
        labelled_rows(&db, "m1", None).await.unwrap(),
        [(0.55, true), (0.55, false)]
    );
    assert_eq!(
        labelled_rows(&db, "m1", Some(other)).await.unwrap(),
        [(0.55, false)]
    );
    assert!(labelled_rows(&db, "m2", None).await.unwrap().is_empty());
}

#[tokio::test]
async fn prediction_refusee_sans_rien_ecrire() {
    let db = Db::open_in_memory().await.unwrap();
    let mut new = prediction(None, 1);
    new.enemies = &[(2, Some("poste inconnu"))];
    assert!(insert_prediction(&db, &new).await.is_err());
    assert!(list_predictions(&db).await.unwrap().is_empty());
    assert!(list_prediction_picks(&db).await.unwrap().is_empty());
}

#[tokio::test]
async fn dernier_artefact_par_nom() {
    let db = Db::open_in_memory().await.unwrap();
    assert_eq!(latest_artifact(&db, "winprob").await.unwrap(), None);
    let row = |name: &str, version: &str, created_ms| ArtifactRow {
        name: name.to_owned(),
        version: version.to_owned(),
        content: "{}".to_owned(),
        created_ms,
    };
    let rows = [
        row("winprob", "z-vieux", 1),
        row("winprob", "a-neuf", 2),
        row("calibration", "c", 3),
    ];
    let mut tx = db.begin().await.unwrap();
    insert_artifacts(&mut tx, &rows).await.unwrap();
    tx.commit().await.unwrap();
    let latest = latest_artifact(&db, "winprob").await.unwrap().unwrap();
    assert_eq!(latest.version, "a-neuf");
}

fn meta(version: &str, created_ms: i64) -> GameMeta {
    GameMeta {
        queue_id: Some(420),
        game_version: Some(version.to_owned()),
        created_ms,
        duration_s: Some(1500),
        blue_win: Some(true),
    }
}

#[tokio::test]
async fn files_de_la_collecte() {
    let db = CrawlDb::open_in_memory().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    for (id, created_ms, depth) in [(10, 5_500, 2), (11, 1_000, 1), (12, 3_000, 1), (12, 9, 1)] {
        discover_game(&mut tx, id, 420, created_ms, depth)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    assert_eq!(
        next_game(&db).await.unwrap(),
        Some((12, 1)),
        "la moins profonde, puis la plus récente ; la seconde découverte ne change rien"
    );
    mark_unavailable(&db, 12).await.unwrap();
    assert_eq!(next_game(&db).await.unwrap(), Some((11, 1)));
    assert_eq!(stored_raw(&db, 12).await.unwrap(), None, "indisponible");
    assert_eq!(stored_raw(&db, 11).await.unwrap(), None, "à lire");

    let mut tx = db.begin().await.unwrap();
    let text = "{\"game\":1}";
    store_game(&mut tx, 11, &meta("16.1.1", 1_000), text, 1, 50_000)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(stored_raw(&db, 11).await.unwrap().as_deref(), Some(text));
    assert_eq!(next_game(&db).await.unwrap(), Some((10, 2)));
    let expected = CrawlProgress {
        read: 1,
        recent: 0,
        pending: 1,
        players: 0,
    };
    assert_eq!(progress(&db, 60_000).await.unwrap(), expected);
    assert_eq!(progress(&db, 50_000).await.unwrap().recent, 1);
}

async fn next_puuid(db: &CrawlDb) -> Option<String> {
    next_player(db).await.unwrap().map(|(puuid, _)| puuid)
}

#[tokio::test]
async fn joueurs_a_visiter_et_revisite() {
    let db = CrawlDb::open_in_memory().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    mark_self(&mut tx, "moi", 100, 1).await.unwrap();
    add_player(&mut tx, "a", 1, 100, true, 1).await.unwrap();
    add_player(&mut tx, "b", 2, 900, false, 1).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(next_player(&db).await.unwrap(), Some(("a".to_owned(), 1)));

    let mut tx = db.begin().await.unwrap();
    mark_visited(&mut tx, "a", 0, 2).await.unwrap();
    // Revu dans une partie tierce, même plus récente : pas de nouvelle visite.
    add_player(&mut tx, "a", 2, 500, false, 3).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(next_player(&db).await.unwrap(), Some(("b".to_owned(), 2)));

    // Revu dans une partie à moi plus récente : à revisiter, sauf moi-même.
    let mut tx = db.begin().await.unwrap();
    add_player(&mut tx, "a", 1, 500, true, 4).await.unwrap();
    add_player(&mut tx, "moi", 1, 500, true, 4).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(next_puuid(&db).await.as_deref(), Some("a"));

    let mut tx = db.begin().await.unwrap();
    mark_visited(&mut tx, "a", 0, 5).await.unwrap();
    mark_visited(&mut tx, "b", 0, 5).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(next_puuid(&db).await, None, "moi-même, jamais visité");
}

#[tokio::test]
async fn historique_connu_par_joueur_et_partie() {
    let db = CrawlDb::open_in_memory().await.unwrap();
    let row = HistoryRow {
        game_id: 5,
        creation_ms: 1_000,
        queue_id: Some(420),
        champion_id: Some(1),
        win: Some(1),
        kills: None,
        deaths: None,
        assists: None,
        cs: None,
        duration_s: None,
    };
    let mut tx = db.begin().await.unwrap();
    store_history(&mut tx, "a", &[row]).await.unwrap();
    tx.commit().await.unwrap();
    assert!(has_history(&db, "a", 5).await.unwrap());
    assert!(!has_history(&db, "a", 6).await.unwrap());
    assert!(!has_history(&db, "b", 5).await.unwrap());
}

fn stored(game_id: i64, version: &str, created_ms: i64) -> CrawlGameRow {
    CrawlGameRow {
        game_id,
        queue_id: Some(420),
        game_version: Some(version.to_owned()),
        created_ms,
        duration_s: None,
        blue_win: None,
        depth: 1,
        read_ms: Some(1),
        raw_zst: Some(vec![1]),
    }
}

async fn ids(db: &CrawlDb) -> Vec<i64> {
    sqlx::query_scalar::<sqlx::Sqlite, i64>("SELECT game_id FROM crawl_games ORDER BY game_id")
        .fetch_all(db.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn purge_par_age_par_patch_et_par_plafond() {
    let db = CrawlDb::open_in_memory().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    let games = [
        stored(1, "16.1.1", 1_000),
        stored(2, "16.2.1", 10_000),
        stored(3, "16.3.1", 20_000),
        stored(4, "16.3.2", 30_000),
        stored(5, "16.3.2", 40_000),
    ];
    insert_crawl_games(&mut tx, &games).await.unwrap();
    discover_game(&mut tx, 6, 420, 15_000, 1).await.unwrap();
    discover_game(&mut tx, 7, 420, 35_000, 1).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        version_counts(&db, 5_000).await.unwrap(),
        [
            ("16.2.1".to_owned(), 1),
            ("16.3.1".to_owned(), 1),
            ("16.3.2".to_owned(), 2)
        ]
    );

    // Par âge seulement : le plancher ne bouge pas, la partie à lire reste.
    let mut what = Purge {
        oldest_ms: 5_000,
        versions: &[],
        max_games: 100,
        floor_ms: 0,
    };
    assert_eq!(purge(&db, what).await.unwrap(), 0);
    assert_eq!(ids(&db).await, [2, 3, 4, 5, 6, 7]);

    // Patch abandonné : plancher à la plus vieille partie gardée, la partie 6 est oubliée.
    let dropped = ["16.2.1".to_owned()];
    what.versions = &dropped;
    assert_eq!(purge(&db, what).await.unwrap(), 20_000);
    assert_eq!(ids(&db).await, [3, 4, 5, 7]);

    // Plafond : les plus récentes restent.
    what.versions = &[];
    what.max_games = 1;
    what.floor_ms = 20_000;
    assert_eq!(purge(&db, what).await.unwrap(), 40_000);
    assert_eq!(ids(&db).await, [5]);
}
