//! Dépôt des rangs (`0002_personal.sql`) : `rank_snapshots`.
//!
//! `insert_rank_snapshots` écrit dans une connexion fournie ; `list_rank_snapshots` relit par
//! identifiant.

use sqlx::SqliteConnection;

use crate::{Db, DbError};

/// Ligne de `rank_snapshots` : rang d'un compte à un instant.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct RankSnapshotRow {
    /// Identifiant du relevé.
    pub id: i64,
    /// Compte joueur.
    pub account_id: i64,
    /// Capture, en ms depuis l'époque Unix (UTC).
    pub captured_ms: i64,
    /// File (`RANKED_SOLO_5x5` ou `RANKED_FLEX_SR`).
    pub queue: String,
    /// Palier (`GOLD`, `EMERALD`…).
    pub tier: String,
    /// Division, si le palier en a une.
    pub division: Option<String>,
    /// Points de ligue.
    pub lp: i64,
    /// Victoires de la saison.
    pub wins: Option<i64>,
    /// Défaites de la saison.
    pub losses: Option<i64>,
    /// Variation de points depuis le relevé précédent.
    pub lp_delta: Option<i64>,
    /// Partie qui a produit le relevé, si connue.
    pub game_id: Option<i64>,
}

/// Écrit les relevés de rang dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_rank_snapshots(
    conn: &mut SqliteConnection,
    rows: &[RankSnapshotRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO rank_snapshots \
             (id, account_id, captured_ms, queue, tier, division, lp, wins, losses, lp_delta, game_id) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            row.id,
            row.account_id,
            row.captured_ms,
            row.queue,
            row.tier,
            row.division,
            row.lp,
            row.wins,
            row.losses,
            row.lp_delta,
            row.game_id,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les relevés de rang, triés par identifiant.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_rank_snapshots(db: &Db) -> Result<Vec<RankSnapshotRow>, DbError> {
    Ok(sqlx::query_as!(
        RankSnapshotRow,
        "SELECT id, account_id, captured_ms, queue, tier, division, lp, wins, losses, lp_delta, \
         game_id FROM rank_snapshots ORDER BY id"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Relevé de rang lu pour le bilan : capture formatée `YYYY-MM-DD HH:MM:SS` (UTC), comme le
/// `captured_utc` du Python.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankShot {
    /// Capture, `YYYY-MM-DD HH:MM:SS` en UTC.
    pub captured: String,
    /// File.
    pub queue: String,
    /// Palier.
    pub tier: String,
    /// Division, si le palier en a une.
    pub division: Option<String>,
    /// Points de ligue.
    pub lp: i64,
    /// Victoires de la saison.
    pub wins: Option<i64>,
    /// Défaites de la saison.
    pub losses: Option<i64>,
    /// Variation de points depuis le relevé précédent.
    pub lp_delta: Option<i64>,
    /// Partie qui a produit le relevé, si connue.
    pub game_id: Option<i64>,
}

/// Relevés du compte `account_id`, du plus ancien au plus récent ; vide sans compte
/// (`CoachingRepository.rank_snapshots`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn rank_snapshots(db: &Db, account_id: Option<i64>) -> Result<Vec<RankShot>, DbError> {
    let Some(account_id) = account_id else {
        return Ok(Vec::new());
    };
    let rows = sqlx::query!(
        "SELECT strftime('%Y-%m-%d %H:%M:%S', captured_ms / 1000, 'unixepoch') AS \"captured!: String\", \
                queue, tier, division, lp, wins, losses, lp_delta, game_id \
         FROM rank_snapshots WHERE account_id = ? ORDER BY id",
        account_id
    )
    .fetch_all(db.pool())
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| RankShot {
            captured: r.captured,
            queue: r.queue,
            tier: r.tier,
            division: r.division,
            lp: r.lp,
            wins: r.wins,
            losses: r.losses,
            lp_delta: r.lp_delta,
            game_id: r.game_id,
        })
        .collect())
}

/// Compte du relevé le plus récent (`CoachingRepository.rank_account`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn rank_account(db: &Db) -> Result<Option<i64>, DbError> {
    let row = sqlx::query!("SELECT account_id FROM rank_snapshots ORDER BY id DESC LIMIT 1")
        .fetch_optional(db.pool())
        .await?;
    Ok(row.map(|r| r.account_id))
}

/// Relevé pris à l'instant, à insérer par [`insert_rank_snapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRankSnapshot<'a> {
    /// Compte joueur.
    pub account_id: i64,
    /// File.
    pub queue: &'a str,
    /// Palier.
    pub tier: &'a str,
    /// Division.
    pub division: Option<&'a str>,
    /// Points de ligue.
    pub lp: i64,
    /// Victoires.
    pub wins: Option<i64>,
    /// Défaites.
    pub losses: Option<i64>,
    /// Variation de points.
    pub lp_delta: Option<i64>,
    /// Partie qui a produit le relevé.
    pub game_id: Option<i64>,
}

/// Insère un relevé daté de maintenant ; `false` si la partie en a déjà un
/// (`insert_rank_snapshot`, `INSERT OR IGNORE`).
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_rank_snapshot(db: &Db, shot: &NewRankSnapshot<'_>) -> Result<bool, DbError> {
    let result = sqlx::query!(
        "INSERT OR IGNORE INTO rank_snapshots \
         (account_id, captured_ms, queue, tier, division, lp, wins, losses, lp_delta, game_id) \
         VALUES (?, CAST(strftime('%s', 'now') AS INTEGER) * 1000, ?, ?, ?, ?, ?, ?, ?, ?)",
        shot.account_id,
        shot.queue,
        shot.tier,
        shot.division,
        shot.lp,
        shot.wins,
        shot.losses,
        shot.lp_delta,
        shot.game_id,
    )
    .execute(db.pool())
    .await?;
    Ok(result.rows_affected() > 0)
}

/// La photo de rang prise à la fin d'une partie (`CoachingRepository.rank_after_game`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankAfterGame {
    /// File.
    pub queue: String,
    /// Palier.
    pub tier: String,
    /// Division, si le palier en a une.
    pub division: Option<String>,
    /// Points de ligue.
    pub lp: i64,
    /// Variation de LP depuis la partie précédente, si connue.
    pub lp_delta: Option<i64>,
}

/// La photo de classement prise à la fin de la partie, si elle existe.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn rank_after_game(db: &Db, game_id: i64) -> Result<Option<RankAfterGame>, DbError> {
    let row = sqlx::query!(
        "SELECT queue, tier, division, lp, lp_delta FROM rank_snapshots WHERE game_id = ?",
        game_id
    )
    .fetch_optional(db.pool())
    .await?;
    Ok(row.map(|r| RankAfterGame {
        queue: r.queue,
        tier: r.tier,
        division: r.division,
        lp: r.lp,
        lp_delta: r.lp_delta,
    }))
}
