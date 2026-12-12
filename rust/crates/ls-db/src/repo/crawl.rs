//! Dépôt du crawl (`migrations_crawl/0001_crawl.sql`) : parties lues, joueurs, historiques
//! (SPEC-64 §4.3, D4). Les bruts sont du JSON en texte, compressés en zstd à l'écriture.

use ls_domain::config::winprob::CRAWL_READ_BATCH;
use sqlx::SqliteConnection;

use super::games::{compress, decompress};
use crate::{CrawlDb, DbError};

/// Métadonnées d'une partie lue (colonnes de `crawl_games` hors profondeur, lecture et brut).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameMeta {
    /// File de jeu.
    pub queue_id: Option<i64>,
    /// Version du jeu (`16.19.821.7343`).
    pub game_version: Option<String>,
    /// Création de la partie, en ms depuis l'époque Unix (UTC) ; tronquée à la seconde à l'écriture.
    pub created_ms: i64,
    /// Durée en secondes.
    pub duration_s: Option<i64>,
    /// Victoire de l'équipe bleue, si les équipes sont connues.
    pub blue_win: Option<bool>,
}

/// Ligne de `crawl_games` telle que stockée (import) : `raw_zst` NULL = à lire, vide = indisponible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlGameRow {
    /// Identifiant de partie Riot.
    pub game_id: i64,
    /// File de jeu.
    pub queue_id: Option<i64>,
    /// Version du jeu.
    pub game_version: Option<String>,
    /// Création, en ms depuis l'époque Unix (UTC).
    pub created_ms: i64,
    /// Durée en secondes.
    pub duration_s: Option<i64>,
    /// Victoire bleue (0 ou 1).
    pub blue_win: Option<i64>,
    /// Profondeur de découverte (1 : partie d'un joueur connu).
    pub depth: i64,
    /// Lecture, en ms depuis l'époque Unix (UTC).
    pub read_ms: Option<i64>,
    /// JSON `{"game", "timeline"}` compressé en zstd.
    pub raw_zst: Option<Vec<u8>>,
}

/// Ligne de `crawl_players` : un joueur à visiter ou déjà visité.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlPlayerRow {
    /// `puuid` Riot.
    pub puuid: String,
    /// Profondeur (0 : le joueur lui-même, jamais visité).
    pub depth: i64,
    /// Création (ms) de la partie la plus récente vue.
    pub priority: i64,
    /// Découverte, en ms depuis l'époque Unix (UTC).
    pub discovered_ms: i64,
    /// Visite, en ms depuis l'époque Unix (UTC).
    pub visited_ms: Option<i64>,
}

/// Une partie de l'historique classé d'un joueur (`crawl_histories`, sans le `puuid`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    /// Identifiant de partie.
    pub game_id: i64,
    /// Création, en ms depuis l'époque Unix (UTC) ; tronquée à la seconde à l'écriture.
    pub creation_ms: i64,
    /// File de jeu.
    pub queue_id: Option<i64>,
    /// Champion joué.
    pub champion_id: Option<i64>,
    /// Victoire (0 ou 1).
    pub win: Option<i64>,
    /// Kills.
    pub kills: Option<i64>,
    /// Morts.
    pub deaths: Option<i64>,
    /// Assistances.
    pub assists: Option<i64>,
    /// Sbires et monstres de la jungle tués.
    pub cs: Option<i64>,
    /// Durée en secondes.
    pub duration_s: Option<i64>,
}

/// Une partie lue : identifiant, création et JSON `{"game", "timeline"}` décompressé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlGame {
    /// Identifiant de partie Riot.
    pub game_id: i64,
    /// Création, en ms depuis l'époque Unix (UTC).
    pub created_ms: i64,
    /// JSON de la partie et de sa timeline (voir `ls_model::winprob::crawl::pack`).
    pub json: String,
}

/// Tronque un instant (ms) à la seconde, comme le `_utc` du Python.
fn to_second(ms: i64) -> i64 {
    ms - ms.rem_euclid(1000)
}

/// Écrit les parties de `rows` telles quelles (import).
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_crawl_games(
    conn: &mut SqliteConnection,
    rows: &[CrawlGameRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO crawl_games \
             (game_id, queue_id, game_version, created_ms, duration_s, blue_win, depth, read_ms, raw_zst) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            row.game_id,
            row.queue_id,
            row.game_version,
            row.created_ms,
            row.duration_s,
            row.blue_win,
            row.depth,
            row.read_ms,
            row.raw_zst,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Écrit les joueurs de `rows` tels quels (import).
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_crawl_players(
    conn: &mut SqliteConnection,
    rows: &[CrawlPlayerRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO crawl_players (puuid, depth, priority, discovered_ms, visited_ms) \
             VALUES (?, ?, ?, ?, ?)",
            row.puuid,
            row.depth,
            row.priority,
            row.discovered_ms,
            row.visited_ms,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Range une partie lue (`store_game` du Python), ligne créée si absente. Partagée par la collecte
/// et l'éclaireur : `raw_json` est le JSON de `pack`. Sur un conflit, la version, la durée,
/// l'issue, la lecture et le brut sont remplacés, la profondeur garde la plus petite. Sans commit :
/// l'appelant valide.
///
/// # Errors
///
/// Erreur de compression, ou erreur `sqlx` (connexion).
pub async fn store_game(
    conn: &mut SqliteConnection,
    game_id: i64,
    meta: &GameMeta,
    raw_json: &str,
    depth: i64,
    now_ms: i64,
) -> Result<(), DbError> {
    let created_ms = to_second(meta.created_ms);
    let blue_win = meta.blue_win.map(i64::from);
    let raw_zst = compress(raw_json)?;
    sqlx::query!(
        "INSERT INTO crawl_games \
         (game_id, queue_id, game_version, created_ms, duration_s, blue_win, depth, read_ms, raw_zst) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(game_id) DO UPDATE SET game_version = excluded.game_version, \
         duration_s = excluded.duration_s, blue_win = excluded.blue_win, \
         read_ms = excluded.read_ms, raw_zst = excluded.raw_zst, \
         depth = MIN(depth, excluded.depth)",
        game_id,
        meta.queue_id,
        meta.game_version,
        created_ms,
        meta.duration_s,
        blue_win,
        depth,
        now_ms,
        raw_zst,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Range l'historique classé d'un joueur (`store_history` du Python). Une partie déjà rangée est
/// ignorée : une revisite n'ajoute rien. Sans commit : l'appelant valide.
///
/// # Errors
///
/// Erreur `sqlx` (connexion).
pub async fn store_history(
    conn: &mut SqliteConnection,
    puuid: &str,
    games: &[HistoryRow],
) -> Result<(), DbError> {
    for game in games {
        let creation_ms = to_second(game.creation_ms);
        sqlx::query!(
            "INSERT OR IGNORE INTO crawl_histories \
             (puuid, game_id, creation_ms, queue_id, champion_id, win, kills, deaths, assists, cs, \
              duration_s) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            puuid,
            game.game_id,
            creation_ms,
            game.queue_id,
            game.champion_id,
            game.win,
            game.kills,
            game.deaths,
            game.assists,
            game.cs,
            game.duration_s,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Au plus `CRAWL_READ_BATCH` parties lues (brut non vide) après `after`, dans l'ordre
/// `(created_ms, game_id)`, bruts décompressés. `after` est la clé `(created_ms, game_id)` de la
/// dernière partie reçue (`None` : depuis le début) ; un lot vide marque la fin. Une partie à la
/// fois en mémoire : `crawl.db` pèse des centaines de Mo.
///
/// # Errors
///
/// Erreur `sqlx` (lecture), zstd ou UTF-8 invalide à la décompression.
pub async fn read_games(
    db: &CrawlDb,
    after: Option<(i64, i64)>,
) -> Result<Vec<CrawlGame>, DbError> {
    let (after_created, after_id) = after.unwrap_or((i64::MIN, i64::MIN));
    let rows = sqlx::query!(
        r#"SELECT game_id, created_ms, raw_zst AS "raw_zst!: Vec<u8>" FROM crawl_games
           WHERE raw_zst IS NOT NULL AND length(raw_zst) > 0 AND (created_ms, game_id) > (?, ?)
           ORDER BY created_ms, game_id LIMIT ?"#,
        after_created,
        after_id,
        CRAWL_READ_BATCH,
    )
    .fetch_all(db.pool())
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(CrawlGame {
                game_id: row.game_id,
                created_ms: row.created_ms,
                json: decompress(&row.raw_zst)?,
            })
        })
        .collect()
}

/// Parties lues (`read_ms` renseigné), brut indisponible compris.
///
/// # Errors
///
/// Erreur `sqlx` (lecture).
pub async fn count_read(db: &CrawlDb) -> Result<i64, DbError> {
    Ok(sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!: i64" FROM crawl_games WHERE read_ms IS NOT NULL"#
    )
    .fetch_one(db.pool())
    .await?)
}

/// La prochaine partie à lire, `(partie, profondeur)` : la plus proche de mes parties, puis la plus
/// récente.
///
/// # Errors
///
/// Erreur `sqlx` (lecture).
pub async fn next_game(db: &CrawlDb) -> Result<Option<(i64, i64)>, DbError> {
    Ok(sqlx::query!(
        "SELECT game_id, depth FROM crawl_games WHERE raw_zst IS NULL \
         ORDER BY depth, created_ms DESC LIMIT 1"
    )
    .fetch_optional(db.pool())
    .await?
    .map(|r| (r.game_id, r.depth)))
}

/// Le prochain joueur à visiter, `(puuid, profondeur)`.
///
/// # Errors
///
/// Erreur `sqlx` (lecture).
pub async fn next_player(db: &CrawlDb) -> Result<Option<(String, i64)>, DbError> {
    Ok(sqlx::query!(
        "SELECT puuid AS \"puuid!: String\", depth FROM crawl_players WHERE visited_ms IS NULL \
         ORDER BY depth, priority DESC LIMIT 1"
    )
    .fetch_optional(db.pool())
    .await?
    .map(|r| (r.puuid, r.depth)))
}

/// L'historique de `puuid` contient-il déjà la partie `game_id` ?
///
/// # Errors
///
/// Erreur `sqlx` (lecture).
pub async fn has_history(db: &CrawlDb, puuid: &str, game_id: i64) -> Result<bool, DbError> {
    Ok(sqlx::query_scalar!(
        "SELECT game_id FROM crawl_histories WHERE puuid = ? AND game_id = ?",
        puuid,
        game_id
    )
    .fetch_optional(db.pool())
    .await?
    .is_some())
}

/// Ajoute une partie à lire ; sans effet si elle est connue. Sans commit : l'appelant valide.
///
/// # Errors
///
/// Erreur `sqlx` (connexion).
pub async fn discover_game(
    conn: &mut SqliteConnection,
    game_id: i64,
    queue_id: i64,
    created_ms: i64,
    depth: i64,
) -> Result<(), DbError> {
    let created_ms = to_second(created_ms);
    sqlx::query!(
        "INSERT OR IGNORE INTO crawl_games (game_id, queue_id, created_ms, depth) VALUES (?, ?, ?, ?)",
        game_id,
        queue_id,
        created_ms,
        depth,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Marque une partie que le client ne sert pas : brut vide, plus jamais demandée.
///
/// # Errors
///
/// Erreur `sqlx` (connexion).
pub async fn mark_unavailable(db: &CrawlDb, game_id: i64) -> Result<(), DbError> {
    sqlx::query!(
        "UPDATE crawl_games SET raw_zst = x'' WHERE game_id = ?",
        game_id
    )
    .execute(db.pool())
    .await?;
    Ok(())
}

/// Ajoute un joueur à visiter (`_add_player`). Venu d'une de mes parties (`from_my_game`), plus
/// récente que sa dernière, il est à revisiter, sauf moi-même (profondeur 0). Sans commit :
/// l'appelant valide.
///
/// # Errors
///
/// Erreur `sqlx` (connexion).
pub async fn add_player(
    conn: &mut SqliteConnection,
    puuid: &str,
    depth: i64,
    priority: i64,
    from_my_game: bool,
    now_ms: i64,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO crawl_players (puuid, depth, priority, discovered_ms) VALUES (?, ?, ?, ?) \
         ON CONFLICT(puuid) DO UPDATE SET \
         depth = MIN(depth, excluded.depth), \
         visited_ms = CASE WHEN ? AND excluded.priority > priority AND depth > 0 \
                      THEN NULL ELSE visited_ms END, \
         priority = CASE WHEN ? THEN MAX(priority, excluded.priority) ELSE priority END",
        puuid,
        depth,
        priority,
        now_ms,
        from_my_game,
        from_my_game,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Marque un joueur visité : son historique vient d'être lu. Joueur inconnu : ajouté à la
/// profondeur 1. Sans commit : l'appelant valide.
///
/// # Errors
///
/// Erreur `sqlx` (connexion).
pub async fn mark_visited(
    conn: &mut SqliteConnection,
    puuid: &str,
    priority: i64,
    now_ms: i64,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO crawl_players (puuid, depth, priority, discovered_ms, visited_ms) \
         VALUES (?, 1, ?, ?, ?) \
         ON CONFLICT(puuid) DO UPDATE SET visited_ms = excluded.visited_ms",
        puuid,
        priority,
        now_ms,
        now_ms,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Marque mon propre compte : profondeur 0, jamais visité par la collecte. Sans commit : l'appelant
/// valide.
///
/// # Errors
///
/// Erreur `sqlx` (connexion).
pub async fn mark_self(
    conn: &mut SqliteConnection,
    puuid: &str,
    priority: i64,
    now_ms: i64,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO crawl_players (puuid, depth, priority, discovered_ms, visited_ms) \
         VALUES (?, 0, ?, ?, ?) \
         ON CONFLICT(puuid) DO UPDATE SET depth = 0, visited_ms = excluded.visited_ms",
        puuid,
        priority,
        now_ms,
        now_ms,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Le JSON d'une partie déjà lue ; `None` si elle est inconnue, à lire ou indisponible.
///
/// # Errors
///
/// Erreur `sqlx` (lecture), zstd ou UTF-8 invalide à la décompression.
pub async fn stored_raw(db: &CrawlDb, game_id: i64) -> Result<Option<String>, DbError> {
    sqlx::query_scalar!(
        "SELECT raw_zst AS \"raw!: Vec<u8>\" FROM crawl_games \
         WHERE game_id = ? AND raw_zst IS NOT NULL AND length(raw_zst) > 0",
        game_id
    )
    .fetch_optional(db.pool())
    .await?
    .map(|raw| decompress(&raw))
    .transpose()
}

/// Avancement de la collecte (`Crawler.progress`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrawlProgress {
    /// Parties lues.
    pub read: i64,
    /// Dont lues depuis l'instant demandé.
    pub recent: i64,
    /// Parties à lire.
    pub pending: i64,
    /// Joueurs à visiter.
    pub players: i64,
}

/// Avancement de la collecte ; `recent` compte les parties lues depuis `since_ms`.
///
/// # Errors
///
/// Erreur `sqlx` (lecture).
pub async fn progress(db: &CrawlDb, since_ms: i64) -> Result<CrawlProgress, DbError> {
    Ok(sqlx::query_as!(
        CrawlProgress,
        r#"SELECT
           (SELECT count(*) FROM crawl_games WHERE read_ms IS NOT NULL) AS "read!: i64",
           (SELECT count(*) FROM crawl_games WHERE read_ms >= ?) AS "recent!: i64",
           (SELECT count(*) FROM crawl_games WHERE raw_zst IS NULL) AS "pending!: i64",
           (SELECT count(*) FROM crawl_players WHERE visited_ms IS NULL) AS "players!: i64""#,
        since_ms
    )
    .fetch_one(db.pool())
    .await?)
}

/// Parties par version de jeu, parmi celles créées depuis `oldest_ms`.
///
/// # Errors
///
/// Erreur `sqlx` (lecture).
pub async fn version_counts(db: &CrawlDb, oldest_ms: i64) -> Result<Vec<(String, i64)>, DbError> {
    Ok(sqlx::query!(
        r#"SELECT game_version AS "version!: String", count(*) AS "n!: i64" FROM crawl_games
           WHERE game_version IS NOT NULL AND created_ms >= ?
           GROUP BY game_version ORDER BY game_version"#,
        oldest_ms
    )
    .fetch_all(db.pool())
    .await?
    .into_iter()
    .map(|r| (r.version, r.n))
    .collect())
}

/// Ce que [`purge`] supprime.
#[derive(Debug, Clone, Copy)]
pub struct Purge<'a> {
    /// Parties créées avant cet instant (ms).
    pub oldest_ms: i64,
    /// Versions de jeu des patchs abandonnés.
    pub versions: &'a [String],
    /// Parties gardées au plus, les plus récentes.
    pub max_games: i64,
    /// Plancher de la purge précédente (ms) : rien de plus vieux n'est à relire.
    pub floor_ms: i64,
}

/// Supprime les parties trop vieilles, celles des patchs abandonnés, puis au-delà du plafond
/// (`Crawler._purge`), en une transaction. Rend le plancher : la création de la plus vieille partie
/// gardée quand un patch ou le plafond a joué, sinon `floor_ms` ; les parties à lire plus vieilles
/// sont alors oubliées.
///
/// # Errors
///
/// Erreur `sqlx` (connexion) : rien n'est supprimé.
pub async fn purge(db: &CrawlDb, what: Purge<'_>) -> Result<i64, DbError> {
    let mut tx = db.begin().await?;
    sqlx::query!(
        "DELETE FROM crawl_games WHERE created_ms < ?",
        what.oldest_ms
    )
    .execute(&mut *tx)
    .await?;
    let mut trimmed = 0;
    for version in what.versions {
        trimmed += sqlx::query!("DELETE FROM crawl_games WHERE game_version = ?", version)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    }
    trimmed += sqlx::query!(
        "DELETE FROM crawl_games WHERE game_id IN (SELECT game_id FROM crawl_games \
         WHERE raw_zst IS NOT NULL ORDER BY created_ms DESC LIMIT -1 OFFSET ?)",
        what.max_games
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let mut floor_ms = what.floor_ms;
    if trimmed > 0 {
        let first = sqlx::query_scalar!(
            "SELECT created_ms FROM crawl_games \
             WHERE raw_zst IS NOT NULL AND length(raw_zst) > 0 ORDER BY created_ms LIMIT 1"
        )
        .fetch_optional(&mut *tx)
        .await?;
        floor_ms = floor_ms.max(first.unwrap_or(floor_ms));
        sqlx::query!(
            "DELETE FROM crawl_games WHERE raw_zst IS NULL AND created_ms < ?",
            floor_ms
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(floor_ms)
}
