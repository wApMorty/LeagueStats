//! Dépôt du suivi des scrapes (`0003_scrape_runs.sql`) : une ligne par run de `ls-scrape`.

use sqlx::SqliteConnection;

use crate::{Db, DbError};

/// Ligne de `scrape_runs`.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct ScrapeRunRow {
    /// Identifiant du run ; ignoré à l'insertion (attribué par la base).
    pub id: i64,
    /// Début, en ms depuis l'époque Unix (UTC).
    pub started_ms: i64,
    /// Fin, en ms depuis l'époque Unix (UTC).
    pub finished_ms: i64,
    /// Issue : `ok`, `partial` (avertissements ou pages ratées) ou `failed` (rien écrit).
    pub status: String,
    /// Fenêtre Lolalytics (`patch=`), en jours.
    pub window: String,
    /// Tier scrapé (`master_plus`…).
    pub tier: String,
    /// Pages (build et équipes) lues.
    pub pages_ok: i64,
    /// Pages en échec après tous les essais.
    pub pages_failed: i64,
    /// Matchups écrits.
    pub matchups: i64,
    /// Synergies écrites.
    pub synergies: i64,
    /// JSON par poste : `success`, `failed`, `total`, `duration_s` (forme de
    /// `db_meta.last_scrape_lanes` du Python).
    pub lanes: String,
    /// JSON : tableau des avertissements et messages bloquants.
    pub warnings: String,
    /// Erreur qui a interrompu le run, le cas échéant.
    pub error: Option<String>,
}

/// Écrit un run dans `conn` et renvoie son identifiant (`row.id` est ignoré).
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_scrape_run(
    conn: &mut SqliteConnection,
    row: &ScrapeRunRow,
) -> Result<i64, DbError> {
    let done = sqlx::query!(
        "INSERT INTO scrape_runs \
         (started_ms, finished_ms, status, \"window\", tier, pages_ok, pages_failed, matchups, \
          synergies, lanes, warnings, error) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        row.started_ms,
        row.finished_ms,
        row.status,
        row.window,
        row.tier,
        row.pages_ok,
        row.pages_failed,
        row.matchups,
        row.synergies,
        row.lanes,
        row.warnings,
        row.error,
    )
    .execute(&mut *conn)
    .await?;
    Ok(done.last_insert_rowid())
}

/// Relit les runs, du plus ancien au plus récent.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_scrape_runs(db: &Db) -> Result<Vec<ScrapeRunRow>, DbError> {
    Ok(sqlx::query_as!(
        ScrapeRunRow,
        "SELECT id, started_ms, finished_ms, status, \"window\" AS \"window!\", tier, pages_ok, \
         pages_failed, matchups, synergies, lanes, warnings, error \
         FROM scrape_runs ORDER BY id"
    )
    .fetch_all(db.pool())
    .await?)
}
