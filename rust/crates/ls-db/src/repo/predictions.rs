//! Dépôt des prédictions (`0002_personal.sql`) : `predictions` et leurs choix `prediction_picks`.
//!
//! Les `insert_*` écrivent dans une connexion fournie ; les `list_*` relisent, triés par clé.

use sqlx::SqliteConnection;

use crate::{Db, DbError};

/// Ligne de `predictions`.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct PredictionRow {
    /// Identifiant de la prédiction.
    pub id: i64,
    /// Compte joueur ; `None` pour un extrait anonymisé.
    pub account_id: Option<i64>,
    /// Création, en ms depuis l'époque Unix (UTC).
    pub created_ms: i64,
    /// Partie associée, si elle a été jouée.
    pub game_id: Option<i64>,
    /// Stratégie de recommandation.
    pub strategy: Option<String>,
    /// Version du modèle.
    pub model_version: String,
    /// Probabilité de victoire prédite.
    pub probability: f64,
    /// Issue réelle, si connue.
    pub outcome: Option<bool>,
    /// Champion recommandé.
    pub recommended_champion_id: Option<i64>,
    /// Champion effectivement joué.
    pub picked_champion_id: Option<i64>,
    /// Écart d'adhésion à la recommandation, en points.
    pub adherence_gap_pts: Option<f64>,
}

/// Ligne de `prediction_picks` : un champion de la draft, côté et emplacement.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct PredictionPickRow {
    /// Prédiction concernée.
    pub prediction_id: i64,
    /// Côté (`ally` ou `enemy`).
    pub side: String,
    /// Emplacement dans le côté, de 0 à 4.
    pub slot: i64,
    /// Champion.
    pub champion_id: i64,
    /// Poste, si connu.
    pub role: Option<String>,
}

/// Écrit les prédictions dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_predictions(
    conn: &mut SqliteConnection,
    rows: &[PredictionRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO predictions \
             (id, account_id, created_ms, game_id, strategy, model_version, probability, outcome, \
              recommended_champion_id, picked_champion_id, adherence_gap_pts) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            row.id,
            row.account_id,
            row.created_ms,
            row.game_id,
            row.strategy,
            row.model_version,
            row.probability,
            row.outcome,
            row.recommended_champion_id,
            row.picked_champion_id,
            row.adherence_gap_pts,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les prédictions, triées par identifiant.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_predictions(db: &Db) -> Result<Vec<PredictionRow>, DbError> {
    Ok(sqlx::query_as!(
        PredictionRow,
        "SELECT id, account_id, created_ms, game_id, strategy, model_version, probability, \
         outcome AS \"outcome: bool\", recommended_champion_id, picked_champion_id, adherence_gap_pts \
         FROM predictions ORDER BY id"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Prédictions dont l'issue est connue, sous `model_version` (`None` : toutes versions), comme
/// `count_labelled_predictions` du Python (garde-fou de `lane_restante`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn count_labelled(db: &Db, model_version: Option<&str>) -> Result<i64, DbError> {
    Ok(sqlx::query_scalar!(
        "SELECT COUNT(*) FROM predictions \
         WHERE outcome IS NOT NULL AND (?1 IS NULL OR model_version = ?1)",
        model_version
    )
    .fetch_one(db.pool())
    .await?)
}

/// Écrit les choix de draft dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_prediction_picks(
    conn: &mut SqliteConnection,
    rows: &[PredictionPickRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO prediction_picks (prediction_id, side, slot, champion_id, role) \
             VALUES (?, ?, ?, ?, ?)",
            row.prediction_id,
            row.side,
            row.slot,
            row.champion_id,
            row.role,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les choix de draft, triés par prédiction, côté puis emplacement.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_prediction_picks(db: &Db) -> Result<Vec<PredictionPickRow>, DbError> {
    Ok(sqlx::query_as!(
        PredictionPickRow,
        "SELECT prediction_id, side, slot, champion_id, role FROM prediction_picks \
         ORDER BY prediction_id, side, slot"
    )
    .fetch_all(db.pool())
    .await?)
}
