//! Dépôt du coaching (`0002_personal.sql`) : `coaching_goals`, `goal_verdicts`, `game_findings`.
//!
//! Les `insert_*` écrivent dans une connexion fournie ; les `list_*` relisent, triés par clé.

use sqlx::SqliteConnection;

use crate::{Db, DbError};

/// Ligne de `coaching_goals` : objectif de progression.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct CoachingGoalRow {
    /// Identifiant de l'objectif.
    pub id: i64,
    /// Métrique visée.
    pub metric: String,
    /// Poste.
    pub role: String,
    /// Cible de la métrique.
    pub target: f64,
    /// Origine (`player` ou `proposed`).
    pub origin: String,
    /// Statut (`active`, `acquired` ou `dropped`).
    pub status: String,
    /// Référence (`norm`, `objective` ou `fixed`).
    pub reference: String,
    /// Début de l'objectif, en ms depuis l'époque Unix (UTC).
    pub started_ms: i64,
    /// Date d'acquisition, si acquis.
    pub acquired_ms: Option<i64>,
}

/// Ligne de `goal_verdicts` : verdict d'un objectif sur une partie.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct GoalVerdictRow {
    /// Objectif jugé.
    pub goal_id: i64,
    /// Partie jugée.
    pub game_id: i64,
    /// Valeur mesurée dans la partie.
    pub value: f64,
    /// Vrai si l'objectif est tenu.
    pub held: bool,
}

/// Ligne de `game_findings` : écart remarquable d'une partie.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct GameFindingRow {
    /// Partie.
    pub game_id: i64,
    /// Métrique concernée.
    pub metric: String,
    /// Polarité (`positive` ou `negative`).
    pub polarity: String,
    /// Z-score de l'écart.
    pub z: f64,
    /// Référence de la comparaison.
    pub reference: String,
    /// Rang de l'écart dans la partie.
    pub rank: i64,
}

/// Écrit les objectifs dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_coaching_goals(
    conn: &mut SqliteConnection,
    rows: &[CoachingGoalRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO coaching_goals \
             (id, metric, role, target, origin, status, reference, started_ms, acquired_ms) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            row.id,
            row.metric,
            row.role,
            row.target,
            row.origin,
            row.status,
            row.reference,
            row.started_ms,
            row.acquired_ms,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les objectifs, triés par identifiant.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_coaching_goals(db: &Db) -> Result<Vec<CoachingGoalRow>, DbError> {
    Ok(sqlx::query_as!(
        CoachingGoalRow,
        "SELECT id, metric, role, target, origin, status, reference, started_ms, acquired_ms \
         FROM coaching_goals ORDER BY id"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Écrit les verdicts dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_goal_verdicts(
    conn: &mut SqliteConnection,
    rows: &[GoalVerdictRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO goal_verdicts (goal_id, game_id, value, held) VALUES (?, ?, ?, ?)",
            row.goal_id,
            row.game_id,
            row.value,
            row.held,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les verdicts, triés par objectif puis partie.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_goal_verdicts(db: &Db) -> Result<Vec<GoalVerdictRow>, DbError> {
    Ok(sqlx::query_as!(
        GoalVerdictRow,
        "SELECT goal_id, game_id, value, held AS \"held: bool\" FROM goal_verdicts \
         ORDER BY goal_id, game_id"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Écrit les écarts remarquables dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_game_findings(
    conn: &mut SqliteConnection,
    rows: &[GameFindingRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO game_findings (game_id, metric, polarity, z, reference, rank) \
             VALUES (?, ?, ?, ?, ?, ?)",
            row.game_id,
            row.metric,
            row.polarity,
            row.z,
            row.reference,
            row.rank,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les écarts remarquables, triés par partie puis métrique.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_game_findings(db: &Db) -> Result<Vec<GameFindingRow>, DbError> {
    Ok(sqlx::query_as!(
        GameFindingRow,
        "SELECT game_id, metric, polarity, z, reference, rank FROM game_findings \
         ORDER BY game_id, metric"
    )
    .fetch_all(db.pool())
    .await?)
}
