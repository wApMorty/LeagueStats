//! Dépôt des plans de partie (`0002_personal.sql`) : `game_plans`.
//!
//! `insert_game_plans` écrit dans une connexion fournie ; `list_game_plans` relit par clé.

use sqlx::SqliteConnection;

use crate::{Db, DbError};

/// Ligne de `game_plans` : plan de matchup (`opponent_id` 0 = plan général).
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct GamePlanRow {
    /// Identifiant du plan.
    pub id: i64,
    /// Champion joué.
    pub champion_id: i64,
    /// Poste.
    pub role: String,
    /// Adversaire de voie, 0 pour un plan général.
    pub opponent_id: i64,
    /// Identité du champion.
    pub identity: Option<String>,
    /// Pics de puissance.
    pub power_spikes: Option<String>,
    /// Première priorité (`moi`, `lui` ou `egal`).
    pub prio_1: Option<String>,
    /// Deuxième priorité.
    pub prio_2: Option<String>,
    /// Troisième priorité.
    pub prio_3: Option<String>,
    /// Note sur les priorités.
    pub prio_note: Option<String>,
    /// Gestion des vagues.
    pub wave_plan: Option<String>,
    /// Note sur les vagues.
    pub wave_note: Option<String>,
    /// Menaces.
    pub threats: Option<String>,
    /// Milieu de partie.
    pub mid_game: Option<String>,
    /// Source du plan.
    pub source: Option<String>,
    /// Dernière mise à jour, en ms depuis l'époque Unix (UTC).
    pub updated_ms: i64,
}

/// Écrit les plans dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_game_plans(
    conn: &mut SqliteConnection,
    rows: &[GamePlanRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO game_plans \
             (id, champion_id, role, opponent_id, identity, power_spikes, prio_1, prio_2, prio_3, \
              prio_note, wave_plan, wave_note, threats, mid_game, source, updated_ms) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            row.id,
            row.champion_id,
            row.role,
            row.opponent_id,
            row.identity,
            row.power_spikes,
            row.prio_1,
            row.prio_2,
            row.prio_3,
            row.prio_note,
            row.wave_plan,
            row.wave_note,
            row.threats,
            row.mid_game,
            row.source,
            row.updated_ms,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les plans, triés par champion, poste puis adversaire.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_game_plans(db: &Db) -> Result<Vec<GamePlanRow>, DbError> {
    Ok(sqlx::query_as!(
        GamePlanRow,
        "SELECT id, champion_id, role, opponent_id, identity, power_spikes, prio_1, prio_2, prio_3, \
         prio_note, wave_plan, wave_note, threats, mid_game, source, updated_ms \
         FROM game_plans ORDER BY champion_id, role, opponent_id"
    )
    .fetch_all(db.pool())
    .await?)
}
