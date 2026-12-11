//! Base du crawl (SPEC-64 §4.3, tâche 336) : import de `crawl_parity.db` (zlib vers zstd), dépôt
//! (`store_game`, `store_history`, `read_games`), refus d'une destination non vide. Jamais `data/`.

#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::ZlibEncoder;
use ls_db::CrawlDb;
use ls_db::legacy::{ImportError, import_crawl};
use ls_db::repo::crawl::{GameMeta, HistoryRow, count_read, read_games, store_game, store_history};
use serde_json::Value;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Connection, Sqlite, SqliteConnection};

/// `crawl_parity.db` du dépôt, depuis le `CARGO_MANIFEST_DIR` de ce crate.
fn crawl_parity() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("parity")
        .join("crawl_parity.db")
}

async fn imported() -> CrawlDb {
    let dst = CrawlDb::open_in_memory().await.unwrap();
    import_crawl(&crawl_parity(), &dst).await.unwrap();
    dst
}

async fn count(db: &CrawlDb, table: &'static str) -> i64 {
    let sql: &'static str = match table {
        "crawl_games" => "SELECT count(*) FROM crawl_games",
        "crawl_histories" => "SELECT count(*) FROM crawl_histories",
        _ => "SELECT count(*) FROM crawl_players",
    };
    sqlx::query_scalar::<Sqlite, i64>(sql)
        .fetch_one(db.pool())
        .await
        .unwrap()
}

/// Vrai si le JSON contient une chaîne de 78 caractères (forme d'un `puuid` Riot).
fn has_puuid_shape(value: &Value) -> bool {
    match value {
        Value::String(s) => s.chars().count() == 78,
        Value::Array(items) => items.iter().any(has_puuid_shape),
        Value::Object(map) => map.values().any(has_puuid_shape),
        _ => false,
    }
}

/// Toutes les parties lues, par pages, dans l'ordre de lecture.
async fn all_games(db: &CrawlDb) -> Vec<ls_db::repo::crawl::CrawlGame> {
    let mut out = Vec::new();
    let mut after = None;
    loop {
        let batch = read_games(db, after).await.unwrap();
        let Some(last) = batch.last() else { break };
        after = Some((last.created_ms, last.game_id));
        out.extend(batch);
    }
    out
}

#[tokio::test]
async fn import_de_crawl_parity_lues_egal_ecrites() {
    let dst = CrawlDb::open_in_memory().await.unwrap();
    let report = import_crawl(&crawl_parity(), &dst).await.unwrap();
    let table = |name: &str| report.tables.iter().find(|t| t.name == name).unwrap();
    assert_eq!(
        (table("crawl_games").read, table("crawl_games").written),
        (500, 500)
    );
    assert_eq!(
        (
            table("crawl_histories").read,
            table("crawl_histories").written
        ),
        (3147, 3147)
    );
    assert_eq!(
        (table("crawl_players").read, table("crawl_players").written),
        (0, 0)
    );
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(count(&dst, "crawl_games").await, 500);
    assert_eq!(count(&dst, "crawl_histories").await, 3147);
    assert_eq!(count_read(&dst).await.unwrap(), 500);
}

#[tokio::test]
async fn les_parties_importees_se_relisent_par_pages_dans_l_ordre() {
    let dst = imported().await;
    let games = all_games(&dst).await;
    assert_eq!(games.len(), 500);
    assert!(
        games
            .windows(2)
            .all(|w| (w[0].created_ms, w[0].game_id) < (w[1].created_ms, w[1].game_id))
    );
    for game in &games {
        let value: Value = serde_json::from_str(&game.json).unwrap();
        assert_eq!(value["game"]["gameId"], game.game_id);
        assert_eq!(game.created_ms % 1000, 0, "tronqué à la seconde");
    }
}

#[tokio::test]
async fn aucune_chaine_de_78_caracteres_dans_le_crawl_importe() {
    let dst = imported().await;
    for game in all_games(&dst).await {
        let value: Value = serde_json::from_str(&game.json).unwrap();
        assert!(!has_puuid_shape(&value), "partie {}", game.game_id);
    }
    let puuids = sqlx::query_scalar::<Sqlite, String>("SELECT DISTINCT puuid FROM crawl_histories")
        .fetch_all(dst.pool())
        .await
        .unwrap();
    assert!(!puuids.is_empty());
    assert!(puuids.iter().all(|p| p.chars().count() != 78));
}

#[tokio::test]
async fn destination_non_vide_refusee() {
    let dst = imported().await;
    let error = import_crawl(&crawl_parity(), &dst).await.unwrap_err();
    assert!(
        matches!(
            error,
            ImportError::DestinationNotEmpty {
                table: "crawl_games"
            }
        ),
        "{error:?}"
    );
    assert_eq!(count(&dst, "crawl_games").await, 500);
}

fn meta(created_ms: i64) -> GameMeta {
    GameMeta {
        queue_id: Some(420),
        game_version: Some("16.19.1.1".to_owned()),
        created_ms,
        duration_s: Some(1800),
        blue_win: Some(true),
    }
}

#[tokio::test]
async fn store_game_deux_fois_garde_la_profondeur_minimale() {
    let db = CrawlDb::open_in_memory().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    store_game(
        &mut tx,
        7,
        &meta(1_700_000_123_456),
        r#"{"game":{"v":1}}"#,
        2,
        1000,
    )
    .await
    .unwrap();
    store_game(
        &mut tx,
        7,
        &meta(1_700_000_999_999),
        r#"{"game":{"v":2}}"#,
        1,
        2000,
    )
    .await
    .unwrap();
    store_game(&mut tx, 7, &meta(0), r#"{"game":{"v":3}}"#, 3, 3000)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(count(&db, "crawl_games").await, 1);
    let row = sqlx::query!("SELECT depth, created_ms, read_ms, blue_win FROM crawl_games")
        .fetch_one(db.pool())
        .await
        .unwrap();
    // Profondeur minimale, création de la première écriture tronquée à la seconde, lecture et
    // brut de la dernière.
    assert_eq!(row.depth, 1);
    assert_eq!(row.created_ms, 1_700_000_123_000);
    assert_eq!(row.read_ms, Some(3000));
    assert_eq!(row.blue_win, Some(1));
    let games = read_games(&db, None).await.unwrap();
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].json, r#"{"game":{"v":3}}"#);
}

#[tokio::test]
async fn store_history_ignore_une_partie_deja_rangee() {
    let db = CrawlDb::open_in_memory().await.unwrap();
    let game = |id: i64, kills: i64| HistoryRow {
        game_id: id,
        creation_ms: 1_700_000_123_456,
        queue_id: Some(420),
        champion_id: Some(7),
        win: Some(1),
        kills: Some(kills),
        deaths: Some(2),
        assists: Some(3),
        cs: Some(150),
        duration_s: Some(1800),
    };
    let mut tx = db.begin().await.unwrap();
    store_history(&mut tx, "p0001", &[game(1, 5), game(2, 6)])
        .await
        .unwrap();
    store_history(&mut tx, "p0001", &[game(1, 99)])
        .await
        .unwrap();
    store_history(&mut tx, "p0002", &[game(1, 7)])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(count(&db, "crawl_histories").await, 3);
    let kills = sqlx::query_scalar!(
        "SELECT kills FROM crawl_histories WHERE puuid = 'p0001' AND game_id = 1"
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(kills, Some(5));
    let creation = sqlx::query_scalar!("SELECT creation_ms FROM crawl_histories LIMIT 1")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(creation, 1_700_000_123_000);
}

/// Base Python minimale : `crawl_frontier`, pas de `read_utc`, deux parties dont un zlib illisible.
async fn legacy_source(dir: &Path) -> PathBuf {
    let path = dir.join("crawl.db");
    let options = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true);
    let pool = SqlitePoolOptions::new()
        .connect_with(options)
        .await
        .unwrap();
    for ddl in [
        "CREATE TABLE crawl_games (game_id INTEGER PRIMARY KEY, queue_id INTEGER, game_version TEXT, \
         game_creation_utc TEXT NOT NULL, duration_s INTEGER, blue_win INTEGER, depth INTEGER NOT NULL, \
         raw BLOB)",
        "CREATE TABLE crawl_frontier (puuid TEXT PRIMARY KEY, depth INTEGER NOT NULL, \
         priority INTEGER NOT NULL, discovered_utc TEXT NOT NULL, visited_utc TEXT)",
        "CREATE TABLE crawl_histories (puuid TEXT NOT NULL, game_id INTEGER NOT NULL, \
         creation_utc TEXT NOT NULL, queue_id INTEGER, champion_id INTEGER, win INTEGER, kills INTEGER, \
         deaths INTEGER, assists INTEGER, cs INTEGER, duration_s INTEGER, PRIMARY KEY (puuid, game_id))",
    ] {
        sqlx::query::<Sqlite>(ddl).execute(&pool).await.unwrap();
    }
    let mut zlib = ZlibEncoder::new(Vec::new(), Compression::default());
    zlib.write_all(br#"{"game":{"gameId":1},"timeline":null}"#)
        .unwrap();
    let good = zlib.finish().unwrap();
    for (id, raw) in [
        (1_i64, Some(good)),
        (2, Some(b"pas du zlib".to_vec())),
        (3, Some(Vec::new())),
        (4, None),
    ] {
        sqlx::query::<Sqlite>(
            "INSERT INTO crawl_games VALUES (?, 420, '16.19.1.1', '2026-11-18 07:49:43', 1800, 1, 1, ?)",
        )
        .bind(id)
        .bind(raw)
        .execute(&pool)
        .await
        .unwrap();
    }
    sqlx::query::<Sqlite>(
        "INSERT INTO crawl_frontier VALUES ('p0001', 0, 1700000000000, '2026-11-18 07:49:43', NULL), \
         ('p0002', 1, 1700000001000, '2026-11-18 07:49:44', '2026-11-19 08:00:00')",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    path
}

#[tokio::test]
async fn import_d_une_source_avec_frontiere_sans_read_utc() {
    let dir = tempfile::tempdir().unwrap();
    let src = legacy_source(dir.path()).await;
    let dst = CrawlDb::open_in_memory().await.unwrap();
    let report = import_crawl(&src, &dst).await.unwrap();
    let written: Vec<(&str, usize, usize)> = report
        .tables
        .iter()
        .map(|t| (t.name, t.read, t.written))
        .collect();
    assert_eq!(
        written,
        [
            ("crawl_games", 4, 4),
            ("crawl_players", 2, 2),
            ("crawl_histories", 0, 0)
        ]
    );
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    // `read_utc` absent : aucune partie lue au sens de `read_ms`, mais la lisible se relit.
    assert_eq!(count_read(&dst).await.unwrap(), 0);
    let games = read_games(&dst, None).await.unwrap();
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].game_id, 1);
    let raws = sqlx::query!(
        r#"SELECT game_id, length(raw_zst) AS "len: i64" FROM crawl_games ORDER BY game_id"#
    )
    .fetch_all(dst.pool())
    .await
    .unwrap();
    // Illisible et indisponible : brut vide ; à lire : NULL.
    assert_eq!(raws[1].len, Some(0));
    assert_eq!(raws[2].len, Some(0));
    assert_eq!(raws[3].len, None);
    let players =
        sqlx::query!("SELECT puuid, discovered_ms, visited_ms FROM crawl_players ORDER BY puuid")
            .fetch_all(dst.pool())
            .await
            .unwrap();
    assert_eq!(players[0].visited_ms, None);
    assert_eq!(players[1].visited_ms, Some(1_795_075_200_000));
}

#[tokio::test]
async fn colonne_manquante_refusee() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crawl.db");
    let mut conn = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true),
    )
    .await
    .unwrap();
    sqlx::query::<Sqlite>("CREATE TABLE crawl_games (game_id INTEGER)")
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();
    let dst = CrawlDb::open_in_memory().await.unwrap();
    let error = import_crawl(&path, &dst).await.unwrap_err();
    assert!(
        matches!(
            error,
            ImportError::MissingColumn {
                table: "crawl_games",
                column: "queue_id"
            }
        ),
        "{error:?}"
    );
}

/// Un `crawl.db` du Python passé à `CrawlDb::open` est refusé sans être touché : ni octet changé,
/// ni fichier `-wal` ou `-shm` (écart du vérificateur de SPEC-64).
#[tokio::test]
async fn open_refuse_un_crawl_python_sans_l_ecrire() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crawl.db");
    std::fs::copy(crawl_parity(), &path).unwrap();
    let before = std::fs::read(&path).unwrap();

    let err = CrawlDb::open(&path).await.unwrap_err();

    assert!(matches!(err, ls_db::DbError::PythonCrawl(_)), "{err}");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    for suffix in ["crawl.db-wal", "crawl.db-shm"] {
        assert!(!dir.path().join(suffix).exists(), "{suffix} créé");
    }
}
