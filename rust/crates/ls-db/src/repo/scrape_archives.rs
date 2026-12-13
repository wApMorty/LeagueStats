//! Dépôt des référentiels remplacés (`0006_scrape_archives.sql`) : les derniers scrapes distincts,
//! pour la moyenne du générateur de pool (`db_backup.distinct_snapshots` du Python).

use ls_domain::config::SCRAPE_ARCHIVES_KEPT;
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;

use super::games::{compress, decompress};
use super::reference::{ChampionRoleRow, MatchupRow, SynergyRow};
use crate::{Db, DbError};

/// Un référentiel archivé. Les champions n'y sont pas : leurs noms sont ceux du référentiel courant.
#[derive(Debug, Clone, PartialEq)]
pub struct ScrapeArchive {
    /// Fin du scrape, en ms depuis l'époque Unix (UTC) ; 0 pour des données importées.
    pub scraped_ms: i64,
    /// Lignes du référentiel.
    pub content: ArchivedReference,
}

/// Contenu d'une archive, sérialisé en JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedReference {
    /// Postes des champions.
    pub roles: Vec<ChampionRoleRow>,
    /// Matchups.
    pub matchups: Vec<MatchupRow>,
    /// Synergies.
    pub synergies: Vec<SynergyRow>,
}

/// Archive le référentiel courant dans `conn`, puis ne garde que les [`SCRAPE_ARCHIVES_KEPT`]
/// derniers. Sans matchup (base neuve), rien à archiver.
///
/// À appeler dans la transaction du scrape, avant [`replace_scraped`](super::reference::replace_scraped).
///
/// # Errors
///
/// Erreur de sérialisation, de compression ou `sqlx`.
pub async fn archive_current(conn: &mut SqliteConnection) -> Result<(), DbError> {
    let matchups = sqlx::query_as!(
        MatchupRow,
        "SELECT champion_id, enemy_id, role, winrate, delta1, delta2, pickrate, games \
         FROM matchups ORDER BY champion_id, enemy_id, role"
    )
    .fetch_all(&mut *conn)
    .await?;
    if matchups.is_empty() {
        return Ok(());
    }
    let roles = sqlx::query_as!(
        ChampionRoleRow,
        "SELECT champion_id, role, share FROM champion_roles ORDER BY champion_id, role"
    )
    .fetch_all(&mut *conn)
    .await?;
    let synergies = sqlx::query_as!(
        SynergyRow,
        "SELECT champion_id, ally_id, role, winrate, delta1, delta2, pickrate, games \
         FROM synergies ORDER BY champion_id, ally_id, role"
    )
    .fetch_all(&mut *conn)
    .await?;
    let scraped_ms = sqlx::query_scalar!(
        "SELECT finished_ms FROM scrape_runs WHERE status IN ('ok', 'partial') \
         ORDER BY id DESC LIMIT 1"
    )
    .fetch_optional(&mut *conn)
    .await?
    .unwrap_or(0);
    let content = compress(&serde_json::to_string(&ArchivedReference {
        roles,
        matchups,
        synergies,
    })?)?;
    sqlx::query!(
        "INSERT INTO scrape_archives (scraped_ms, content) VALUES (?, ?)",
        scraped_ms,
        content,
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "DELETE FROM scrape_archives WHERE id NOT IN \
         (SELECT id FROM scrape_archives ORDER BY id DESC LIMIT ?)",
        SCRAPE_ARCHIVES_KEPT
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Relit les archives, de la plus récente à la plus ancienne ; une archive illisible est écartée
/// avec une alerte.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_archives(db: &Db) -> Result<Vec<ScrapeArchive>, DbError> {
    let rows = sqlx::query!("SELECT id, scraped_ms, content FROM scrape_archives ORDER BY id DESC")
        .fetch_all(db.pool())
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| match decode(&row.content) {
            Ok(content) => Some(ScrapeArchive {
                scraped_ms: row.scraped_ms,
                content,
            }),
            Err(err) => {
                tracing::warn!(id = row.id, %err, "[ALERTE] archive de scrape illisible, ignorée");
                None
            }
        })
        .collect())
}

/// Les versions des archives (`scraped_ms`), de la plus récente à la plus ancienne, sans les décoder :
/// la clé du cache du générateur de pool les lit à chaque ouverture de l'écran.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_archive_versions(db: &Db) -> Result<Vec<i64>, DbError> {
    Ok(
        sqlx::query_scalar!("SELECT scraped_ms FROM scrape_archives ORDER BY id DESC")
            .fetch_all(db.pool())
            .await?,
    )
}

fn decode(blob: &[u8]) -> Result<ArchivedReference, DbError> {
    Ok(serde_json::from_str(&decompress(blob)?)?)
}
