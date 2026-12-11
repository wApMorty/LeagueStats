//! Dépôt du coaching (`0002_personal.sql`) : `coaching_goals`, `goal_verdicts`, `game_findings`, le
//! rattrapage des impacts de win chance (`games_without_impact`, `replace_game_impacts`) et celui de
//! l'analyse des parties (`unanalyzed_games`, `norm_values`, `store_game_analysis`).
//!
//! Les `insert_*` écrivent dans une connexion fournie ; les `list_*` relisent, triés par clé.

use sqlx::SqliteConnection;

use super::games::{
    GameImpactRow, GameMetricRow, decompress, insert_game_impacts, insert_game_metrics,
};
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

/// Partie capturée dont l'impact est à calculer : bruts décompressés.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingGame {
    /// Identifiant de la partie.
    pub game_id: i64,
    /// Participant du joueur, si connu.
    pub participant_id: Option<i64>,
    /// Détail de la partie (JSON).
    pub game: String,
    /// Timeline (JSON).
    pub timeline: String,
    /// Écran de fin (JSON), s'il a été capturé.
    pub eog: Option<String>,
}

/// Parties capturées avec une timeline et sans impact, ou dont l'impact n'a pas la convention
/// `convention` (`model_version` qui ne finit pas par `+c<convention>`), de la plus ancienne à la
/// plus récente (`CoachingRepository.games_without_impact`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture), zstd ou UTF-8 invalide à la décompression d'un brut.
pub async fn games_without_impact(db: &Db, convention: i64) -> Result<Vec<PendingGame>, DbError> {
    let pattern = format!("%+c{convention}");
    let rows = sqlx::query!(
        "SELECT id, participant_id, raw_game, raw_timeline AS \"raw_timeline!: Vec<u8>\", raw_eog \
         FROM games \
         WHERE raw_timeline IS NOT NULL \
           AND (id NOT IN (SELECT DISTINCT game_id FROM game_impacts) \
                OR id IN (SELECT DISTINCT game_id FROM game_impacts \
                          WHERE model_version NOT LIKE ?)) \
         ORDER BY created_ms, id",
        pattern
    )
    .fetch_all(db.pool())
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(PendingGame {
                game_id: row.id,
                participant_id: row.participant_id,
                game: decompress(&row.raw_game)?,
                timeline: decompress(&row.raw_timeline)?,
                eog: row.raw_eog.as_deref().map(decompress).transpose()?,
            })
        })
        .collect()
}

/// Remplace, dans une transaction, les impacts de la partie par `rows`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion) ; la transaction est alors annulée.
pub async fn replace_game_impacts(
    db: &Db,
    game_id: i64,
    rows: &[GameImpactRow],
) -> Result<(), DbError> {
    let mut tx = db.begin().await?;
    sqlx::query!("DELETE FROM game_impacts WHERE game_id = ?", game_id)
        .execute(&mut *tx)
        .await?;
    insert_game_impacts(&mut tx, rows).await?;
    tx.commit().await?;
    Ok(())
}

/// Partie capturée dont l'analyse est à faire : bruts décompressés (`unanalyzed_games`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalysisRecord {
    /// Identifiant de la partie.
    pub game_id: i64,
    /// File de jeu.
    pub queue_id: i64,
    /// Création de la partie, en ms depuis l'époque Unix (UTC).
    pub created_ms: i64,
    /// Durée en secondes, si connue.
    pub duration_s: Option<i64>,
    /// Compte joueur de la partie.
    pub account_id: i64,
    /// Participant du joueur, si connu.
    pub participant_id: Option<i64>,
    /// Détail de la partie (JSON).
    pub game: String,
    /// Timeline (JSON), si capturée.
    pub timeline: Option<String>,
    /// Écran de fin (JSON), s'il a été capturé.
    pub eog: Option<String>,
}

/// Parties capturées sans aucune ligne de métriques, de la plus ancienne à la plus récente
/// (`CoachingRepository.unanalyzed_games`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture), zstd ou UTF-8 invalide à la décompression d'un brut.
pub async fn unanalyzed_games(db: &Db) -> Result<Vec<AnalysisRecord>, DbError> {
    let rows = sqlx::query!(
        "SELECT id, queue_id, created_ms, duration_s, account_id, participant_id, raw_game, \
                raw_timeline, raw_eog \
         FROM games \
         WHERE id NOT IN (SELECT DISTINCT game_id FROM game_metrics) \
         ORDER BY created_ms, id"
    )
    .fetch_all(db.pool())
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(AnalysisRecord {
                game_id: row.id,
                queue_id: row.queue_id,
                created_ms: row.created_ms,
                duration_s: row.duration_s,
                account_id: row.account_id,
                participant_id: row.participant_id,
                game: decompress(&row.raw_game)?,
                timeline: row.raw_timeline.as_deref().map(decompress).transpose()?,
                eog: row.raw_eog.as_deref().map(decompress).transpose()?,
            })
        })
        .collect()
}

/// Vrai si une ligne du joueur porte une autre version de grille que `grid_version`
/// (`has_stale_analysis`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn has_stale_analysis(db: &Db, grid_version: i64) -> Result<bool, DbError> {
    let row = sqlx::query!(
        "SELECT 1 AS \"one!: i64\" FROM game_metrics WHERE is_player = 1 AND grid_version != ? LIMIT 1",
        grid_version
    )
    .fetch_optional(db.pool())
    .await?;
    Ok(row.is_some())
}

/// Vide `game_findings` et `game_metrics`, recalculables ; les objectifs et leurs verdicts restent
/// (`clear_analysis`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion) ; la transaction est alors annulée.
pub async fn clear_analysis(db: &Db) -> Result<(), DbError> {
    let mut tx = db.begin().await?;
    sqlx::query!("DELETE FROM game_findings")
        .execute(&mut *tx)
        .await?;
    sqlx::query!("DELETE FROM game_metrics")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Valeurs des autres joueurs du poste `role`, sur les `window` parties du compte `account_id`
/// précédant `before_ms` (SPEC-57 : une partie est comparée aux lobbys de son compte), triées par
/// partie puis participant.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn norm_values(
    db: &Db,
    role: &str,
    metric: &str,
    before_ms: i64,
    window: i64,
    account_id: i64,
) -> Result<Vec<f64>, DbError> {
    let rows = sqlx::query!(
        "SELECT m.value AS \"value!: f64\" FROM game_metrics m \
         WHERE m.is_player = 0 AND m.role = ? AND m.metric = ? \
           AND m.game_id IN ( \
               SELECT id FROM games WHERE created_ms < ? AND account_id = ? \
               ORDER BY created_ms DESC, id DESC LIMIT ?) \
         ORDER BY m.game_id, m.participant_id",
        role,
        metric,
        before_ms,
        account_id,
        window
    )
    .fetch_all(db.pool())
    .await?;
    Ok(rows.into_iter().map(|row| row.value).collect())
}

/// Écrit, dans une transaction, les métriques et les constats d'une partie, en remplaçant ceux
/// qu'elle aurait déjà (`insert_metrics` et `insert_findings`, `INSERT OR REPLACE` du Python).
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion) ; la transaction est alors annulée.
pub async fn store_game_analysis(
    db: &Db,
    game_id: i64,
    metrics: &[GameMetricRow],
    findings: &[GameFindingRow],
) -> Result<(), DbError> {
    let mut tx = db.begin().await?;
    sqlx::query!("DELETE FROM game_findings WHERE game_id = ?", game_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query!("DELETE FROM game_metrics WHERE game_id = ?", game_id)
        .execute(&mut *tx)
        .await?;
    insert_game_metrics(&mut tx, metrics).await?;
    insert_game_findings(&mut tx, findings).await?;
    tx.commit().await?;
    Ok(())
}
