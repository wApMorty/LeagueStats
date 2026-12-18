//! Import de `crawl.db` du Python (zlib) vers la base du crawl Rust (zstd) (SPEC-64 §4.3, D4).
//!
//! Lecture seule de la source, par lots (`crawl.db` pèse des centaines de Mo), écriture dans une
//! transaction unique : une erreur n'écrit rien. Les comptes lus et écrits sont ceux de chaque
//! table. Une partie dont le zlib est illisible est rangée « indisponible » (brut vide) et signalée.

use std::io::Read;
use std::path::Path;
use std::time::Instant;

use flate2::read::ZlibDecoder;
use ls_domain::config::RAW_ZSTD_LEVEL;
use ls_domain::config::winprob::CRAWL_READ_BATCH;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use sqlx::{FromRow, Sqlite, SqliteConnection};

use super::source::open;
use super::{ImportError, ImportReport, parse_timestamp_ms};
use crate::CrawlDb;
use crate::repo::crawl::{
    CrawlGameRow, CrawlPlayerRow, HistoryRow, insert_crawl_games, insert_crawl_players,
    store_history,
};

/// Colonnes lues de `crawl_games` (`read_utc` est facultative : bases créées avant son ajout).
const GAME_COLUMNS: [&str; 8] = [
    "game_id",
    "queue_id",
    "game_version",
    "game_creation_utc",
    "duration_s",
    "blue_win",
    "depth",
    "raw",
];

const HISTORY_COLUMNS: [&str; 11] = [
    "puuid",
    "game_id",
    "creation_utc",
    "queue_id",
    "champion_id",
    "win",
    "kills",
    "deaths",
    "assists",
    "cs",
    "duration_s",
];

const PLAYER_COLUMNS: [&str; 5] = [
    "puuid",
    "depth",
    "priority",
    "discovered_utc",
    "visited_utc",
];

const SQL_GAMES: &str = "SELECT game_id, queue_id, game_version, game_creation_utc, duration_s, \
     blue_win, depth, read_utc, raw FROM crawl_games WHERE game_id > ? ORDER BY game_id LIMIT ?";

const SQL_GAMES_NO_READ: &str = "SELECT game_id, queue_id, game_version, game_creation_utc, \
     duration_s, blue_win, depth, NULL AS read_utc, raw FROM crawl_games \
     WHERE game_id > ? ORDER BY game_id LIMIT ?";

const SQL_PLAYERS: &str = "SELECT rowid AS row_id, puuid, depth, priority, discovered_utc, \
     visited_utc FROM crawl_frontier WHERE rowid > ? ORDER BY rowid LIMIT ?";

const SQL_HISTORIES: &str = "SELECT rowid AS row_id, puuid, game_id, creation_utc, queue_id, \
     champion_id, win, kills, deaths, assists, cs, duration_s FROM crawl_histories \
     WHERE rowid > ? ORDER BY rowid LIMIT ?";

#[derive(FromRow)]
struct SourceGame {
    game_id: i64,
    queue_id: Option<i64>,
    game_version: Option<String>,
    game_creation_utc: String,
    duration_s: Option<i64>,
    blue_win: Option<i64>,
    depth: i64,
    read_utc: Option<String>,
    raw: Option<Vec<u8>>,
}

#[derive(FromRow)]
struct SourcePlayer {
    row_id: i64,
    puuid: String,
    depth: i64,
    priority: i64,
    discovered_utc: String,
    visited_utc: Option<String>,
}

#[derive(FromRow)]
struct SourceHistory {
    row_id: i64,
    puuid: String,
    game_id: i64,
    creation_utc: String,
    queue_id: Option<i64>,
    champion_id: Option<i64>,
    win: Option<i64>,
    kills: Option<i64>,
    deaths: Option<i64>,
    assists: Option<i64>,
    cs: Option<i64>,
    duration_s: Option<i64>,
}

/// Colonnes de la table `table` de la source ; vide si la table est absente.
/// `true` si `path` est un `crawl.db` du Python (`crawl_games` sans la table des migrations
/// `sqlx`), lu en lecture seule :
/// [`CrawlDb::open`] le refuse avant toute écriture.
pub(crate) async fn is_python_crawl(path: &Path) -> Result<bool, sqlx::Error> {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(path).read_only(true))
        .await?;
    let found = sqlx::query_scalar::<Sqlite, i64>(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'crawl_games' \
         AND NOT EXISTS (SELECT 1 FROM sqlite_master WHERE name = '_sqlx_migrations')",
    )
    .fetch_one(&pool)
    .await?;
    pool.close().await;
    Ok(found > 0)
}

async fn columns(pool: &SqlitePool, table: &'static str) -> Result<Vec<String>, ImportError> {
    Ok(
        sqlx::query_scalar::<Sqlite, String>("SELECT name FROM pragma_table_info(?)")
            .bind(table)
            .fetch_all(pool)
            .await?,
    )
}

fn require(
    present: &[String],
    table: &'static str,
    wanted: &[&'static str],
) -> Result<(), ImportError> {
    match wanted.iter().find(|c| !present.iter().any(|p| p == *c)) {
        Some(column) => Err(ImportError::MissingColumn { table, column }),
        None => Ok(()),
    }
}

fn ts(table: &'static str, key: impl std::fmt::Display, value: &str) -> Result<i64, ImportError> {
    parse_timestamp_ms(value).ok_or_else(|| ImportError::BadTimestamp {
        table,
        key: key.to_string(),
        value: value.to_owned(),
    })
}

/// zlib → JSON (texte UTF-8) ; `None` si le zlib ou l'UTF-8 est illisible.
fn inflate(raw: &[u8]) -> Option<String> {
    let mut text = String::new();
    ZlibDecoder::new(raw).read_to_string(&mut text).ok()?;
    Some(text)
}

async fn count(conn: &mut SqliteConnection, sql: &'static str) -> Result<usize, ImportError> {
    let n = sqlx::query_scalar::<Sqlite, i64>(sql)
        .fetch_one(&mut *conn)
        .await?;
    Ok(usize::try_from(n).unwrap_or(0))
}

/// Brut d'une partie : zlib du Python vers zstd. NULL reste NULL (à lire), vide reste vide
/// (indisponible), un zlib illisible devient vide (compté dans `unreadable`).
fn convert_raw(
    raw: Option<Vec<u8>>,
    src: &Path,
    report: &mut ImportReport,
    unreadable: &mut usize,
) -> Result<Option<Vec<u8>>, ImportError> {
    let Some(raw) = raw else { return Ok(None) };
    if raw.is_empty() {
        return Ok(Some(raw));
    }
    let Some(json) = inflate(&raw) else {
        *unreadable += 1;
        return Ok(Some(Vec::new()));
    };
    let zst = zstd::stream::encode_all(json.as_bytes(), RAW_ZSTD_LEVEL).map_err(|source| {
        ImportError::Io {
            path: src.to_path_buf(),
            source,
        }
    })?;
    report.raw_bytes_before += json.len() as u64;
    report.raw_bytes_after += zst.len() as u64;
    Ok(Some(zst))
}

async fn import_games(
    src: &Path,
    pool: &SqlitePool,
    has_read: bool,
    conn: &mut SqliteConnection,
    report: &mut ImportReport,
) -> Result<(), ImportError> {
    let sql = if has_read {
        SQL_GAMES
    } else {
        SQL_GAMES_NO_READ
    };
    let (mut read, mut unreadable, mut after) = (0, 0, i64::MIN);
    loop {
        let batch = sqlx::query_as::<Sqlite, SourceGame>(sql)
            .bind(after)
            .bind(CRAWL_READ_BATCH)
            .fetch_all(pool)
            .await?;
        let Some(last) = batch.last() else { break };
        after = last.game_id;
        read += batch.len();
        let mut rows = Vec::with_capacity(batch.len());
        for game in batch {
            rows.push(CrawlGameRow {
                game_id: game.game_id,
                queue_id: game.queue_id,
                game_version: game.game_version,
                created_ms: ts("crawl_games", game.game_id, &game.game_creation_utc)?,
                duration_s: game.duration_s,
                blue_win: game.blue_win,
                depth: game.depth,
                read_ms: game
                    .read_utc
                    .as_deref()
                    .map(|v| ts("crawl_games", game.game_id, v))
                    .transpose()?,
                raw_zst: convert_raw(game.raw, src, report, &mut unreadable)?,
            });
        }
        insert_crawl_games(conn, &rows).await?;
    }
    let written = count(conn, "SELECT count(*) FROM crawl_games").await?;
    report.table("crawl_games", read, written);
    if unreadable > 0 {
        report.warnings.push(format!(
            "{unreadable} partie(s) au zlib illisible rangée(s) comme indisponibles"
        ));
    }
    Ok(())
}

async fn import_players(
    pool: &SqlitePool,
    conn: &mut SqliteConnection,
    report: &mut ImportReport,
) -> Result<(), ImportError> {
    let (mut read, mut after) = (0, i64::MIN);
    loop {
        let batch = sqlx::query_as::<Sqlite, SourcePlayer>(SQL_PLAYERS)
            .bind(after)
            .bind(CRAWL_READ_BATCH)
            .fetch_all(pool)
            .await?;
        let Some(last) = batch.last() else { break };
        after = last.row_id;
        read += batch.len();
        let mut rows = Vec::with_capacity(batch.len());
        for player in batch {
            rows.push(CrawlPlayerRow {
                discovered_ms: ts("crawl_frontier", &player.puuid, &player.discovered_utc)?,
                visited_ms: player
                    .visited_utc
                    .as_deref()
                    .map(|v| ts("crawl_frontier", &player.puuid, v))
                    .transpose()?,
                puuid: player.puuid,
                depth: player.depth,
                priority: player.priority,
            });
        }
        insert_crawl_players(conn, &rows).await?;
    }
    let written = count(conn, "SELECT count(*) FROM crawl_players").await?;
    report.table("crawl_players", read, written);
    Ok(())
}

async fn import_histories(
    pool: &SqlitePool,
    conn: &mut SqliteConnection,
    report: &mut ImportReport,
) -> Result<(), ImportError> {
    let (mut read, mut after) = (0, i64::MIN);
    loop {
        let batch = sqlx::query_as::<Sqlite, SourceHistory>(SQL_HISTORIES)
            .bind(after)
            .bind(CRAWL_READ_BATCH)
            .fetch_all(pool)
            .await?;
        let Some(last) = batch.last() else { break };
        after = last.row_id;
        read += batch.len();
        for h in batch {
            let row = HistoryRow {
                game_id: h.game_id,
                creation_ms: ts("crawl_histories", &h.puuid, &h.creation_utc)?,
                queue_id: h.queue_id,
                champion_id: h.champion_id,
                win: h.win,
                kills: h.kills,
                deaths: h.deaths,
                assists: h.assists,
                cs: h.cs,
                duration_s: h.duration_s,
            };
            store_history(conn, &h.puuid, std::slice::from_ref(&row)).await?;
        }
    }
    let written = count(conn, "SELECT count(*) FROM crawl_histories").await?;
    report.table("crawl_histories", read, written);
    Ok(())
}

/// Refuse une base du crawl qui contient déjà des lignes.
pub(super) async fn check_empty(conn: &mut SqliteConnection) -> Result<(), ImportError> {
    for (table, sql) in [
        ("crawl_games", "SELECT count(*) FROM crawl_games"),
        ("crawl_players", "SELECT count(*) FROM crawl_players"),
        ("crawl_histories", "SELECT count(*) FROM crawl_histories"),
    ] {
        if count(conn, sql).await? > 0 {
            return Err(ImportError::DestinationNotEmpty { table });
        }
    }
    Ok(())
}

/// Importe `crawl.db` du Python (`src`, ouvert en lecture seule) dans `dst`, en une seule
/// transaction.
///
/// `crawl_frontier` devient `crawl_players` (absente de la source : zéro ligne, signalé).
/// `read_utc` absent ou NULL donne `read_ms` NULL. Les instants texte sont lus en UTC.
///
/// # Errors
///
/// [`ImportError::MissingColumn`] (source), [`ImportError::BadTimestamp`],
/// [`ImportError::DestinationNotEmpty`] si `dst` contient déjà des lignes, ou erreur `sqlx` ou de
/// la base de destination.
pub async fn import_crawl(src: &Path, dst: &CrawlDb) -> Result<ImportReport, ImportError> {
    let started = Instant::now();
    let pool = open(src).await?;
    let game_columns = columns(&pool, "crawl_games").await?;
    require(&game_columns, "crawl_games", &GAME_COLUMNS)?;
    let has_read = game_columns.iter().any(|c| c == "read_utc");
    let player_columns = columns(&pool, "crawl_frontier").await?;
    let has_players = !player_columns.is_empty();
    if has_players {
        require(&player_columns, "crawl_frontier", &PLAYER_COLUMNS)?;
    }
    require(
        &columns(&pool, "crawl_histories").await?,
        "crawl_histories",
        &HISTORY_COLUMNS,
    )?;

    let mut report = ImportReport::default();
    let mut tx = dst.begin().await?;
    let conn: &mut SqliteConnection = &mut tx;
    check_empty(conn).await?;
    import_games(src, &pool, has_read, conn, &mut report).await?;
    if has_players {
        import_players(&pool, conn, &mut report).await?;
    } else {
        report
            .infos
            .push("crawl_frontier absente de la source : aucun joueur importé".to_owned());
        report.table("crawl_players", 0, 0);
    }
    import_histories(&pool, conn, &mut report).await?;
    tx.commit().await?;
    pool.close().await;
    report.duration = started.elapsed();
    Ok(report)
}
