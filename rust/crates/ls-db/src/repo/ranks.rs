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
