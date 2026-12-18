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

// ---------- suivi dans le temps (`coaching/progression.py`, `goals.py`, `report.py`) ----------

/// Ligne de métrique du joueur dans l'historique (`CoachingRepository.player_history`).
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryRow {
    /// Partie.
    pub game_id: i64,
    /// Création de la partie, en ms depuis l'époque Unix (UTC).
    pub created_ms: i64,
    /// Poste du joueur dans la partie.
    pub role: Option<String>,
    /// Champion joué.
    pub champion_id: Option<i64>,
    /// Clé de la métrique.
    pub metric: String,
    /// Valeur mesurée.
    pub value: f64,
    /// Moyenne de la norme du poste.
    pub norm_mean: Option<f64>,
    /// Taille de la norme.
    pub norm_n: Option<i64>,
    /// Z face à la norme.
    pub z_norm: Option<f64>,
    /// Moyenne de l'objectif `OneTricks`.
    pub objective_value: Option<f64>,
    /// Z face à l'objectif.
    pub z_objective: Option<f64>,
}

/// Lignes du joueur sur ses `limit` dernières parties (du `role` donné, du compte `account_id`
/// donné ; `None` : sans filtre), de la plus récente à la plus ancienne partie.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn player_history(
    db: &Db,
    account_id: Option<i64>,
    role: Option<&str>,
    limit: i64,
) -> Result<Vec<HistoryRow>, DbError> {
    let rows = sqlx::query!(
        "SELECT m.game_id, g.created_ms, m.role, m.champion_id, m.metric, m.value, \
                m.norm_mean, m.norm_n, m.z_norm, m.objective_value, m.z_objective \
         FROM game_metrics m JOIN games g ON g.id = m.game_id \
         WHERE m.is_player = 1 AND (? IS NULL OR m.role = ?) \
           AND m.game_id IN ( \
               SELECT g2.id FROM games g2 \
               WHERE EXISTS (SELECT 1 FROM game_metrics m2 \
                             WHERE m2.game_id = g2.id AND m2.is_player = 1 \
                               AND (? IS NULL OR m2.role = ?)) \
                 AND (? IS NULL OR g2.account_id = ?) \
               ORDER BY g2.created_ms DESC, g2.id DESC LIMIT ?) \
         ORDER BY g.created_ms DESC, m.game_id DESC, m.metric",
        role,
        role,
        role,
        role,
        account_id,
        account_id,
        limit
    )
    .fetch_all(db.pool())
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| HistoryRow {
            game_id: r.game_id,
            created_ms: r.created_ms,
            role: r.role,
            champion_id: r.champion_id,
            metric: r.metric,
            value: r.value,
            norm_mean: r.norm_mean,
            norm_n: r.norm_n,
            z_norm: r.z_norm,
            objective_value: r.objective_value,
            z_objective: r.z_objective,
        })
        .collect())
}

/// Nombre de parties analysées par poste du joueur, par poste croissant (`player_roles`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn player_roles(db: &Db, account_id: Option<i64>) -> Result<Vec<(String, i64)>, DbError> {
    let rows = sqlx::query!(
        "SELECT m.role AS \"role!: String\", COUNT(DISTINCT m.game_id) AS \"n!: i64\" \
         FROM game_metrics m JOIN games g ON g.id = m.game_id \
         WHERE m.is_player = 1 AND m.role IS NOT NULL AND (? IS NULL OR g.account_id = ?) \
         GROUP BY m.role ORDER BY m.role",
        account_id,
        account_id
    )
    .fetch_all(db.pool())
    .await?;
    Ok(rows.into_iter().map(|r| (r.role, r.n)).collect())
}

/// Le compte de la partie capturée la plus récente, à défaut celui du dernier relevé de rang
/// (`last_account`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn last_account(db: &Db) -> Result<Option<i64>, DbError> {
    let row =
        sqlx::query!("SELECT account_id FROM games ORDER BY created_ms DESC, id DESC LIMIT 1")
            .fetch_optional(db.pool())
            .await?;
    match row {
        Some(r) => Ok(Some(r.account_id)),
        None => super::ranks::rank_account(db).await,
    }
}

/// Le compte joué : `connected` (celui du client), à défaut le dernier vu en base
/// (`CoachingRepository.played`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn played_account(db: &Db, connected: Option<i64>) -> Result<Option<i64>, DbError> {
    match connected {
        Some(account) => Ok(Some(account)),
        None => last_account(db).await,
    }
}

/// Impact d'un événement sur la win chance du joueur (`CoachingRepository.player_impact`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerImpactRow {
    /// Partie.
    pub game_id: i64,
    /// Type d'événement.
    pub event_type: String,
    /// Variation de probabilité de victoire.
    pub delta_p: f64,
}

/// Impacts du joueur sur ses `limit` dernières parties avec impact, de la plus récente à la plus
/// ancienne.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn player_impact(
    db: &Db,
    account_id: Option<i64>,
    limit: i64,
) -> Result<Vec<PlayerImpactRow>, DbError> {
    let rows = sqlx::query!(
        "SELECT i.game_id, i.event_type, i.delta_p \
         FROM game_impacts i JOIN games g \
           ON g.id = i.game_id AND i.participant_id = g.participant_id \
         WHERE i.game_id IN ( \
             SELECT g2.id FROM games g2 \
             WHERE EXISTS (SELECT 1 FROM game_impacts i2 WHERE i2.game_id = g2.id) \
               AND (? IS NULL OR g2.account_id = ?) \
             ORDER BY g2.created_ms DESC, g2.id DESC LIMIT ?) \
         ORDER BY g.created_ms DESC, g.id DESC, i.event_ms, i.rowid",
        account_id,
        account_id,
        limit
    )
    .fetch_all(db.pool())
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| PlayerImpactRow {
            game_id: r.game_id,
            event_type: r.event_type,
            delta_p: r.delta_p,
        })
        .collect())
}

// ---------- axes de travail ----------

/// Axes de statut `status` (`None` : tous), par identifiant (`CoachingRepository.goals`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn goals(db: &Db, status: Option<&str>) -> Result<Vec<CoachingGoalRow>, DbError> {
    Ok(sqlx::query_as!(
        CoachingGoalRow,
        "SELECT id, metric, role, target, origin, status, reference, started_ms, acquired_ms \
         FROM coaching_goals WHERE (? IS NULL OR status = ?) ORDER BY id",
        status,
        status
    )
    .fetch_all(db.pool())
    .await?)
}

/// Crée un axe actif, démarré maintenant (`insert_goal`).
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_goal(
    db: &Db,
    metric: &str,
    role: &str,
    target: f64,
    origin: &str,
    reference: &str,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO coaching_goals (metric, role, target, origin, status, started_ms, reference) \
         VALUES (?, ?, ?, ?, 'active', CAST(strftime('%s', 'now') AS INTEGER) * 1000, ?)",
        metric,
        role,
        target,
        origin,
        reference
    )
    .execute(db.pool())
    .await?;
    Ok(())
}

/// Change le statut d'un axe ; `acquired` date l'acquisition de maintenant (`set_goal_status`).
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn set_goal_status(db: &Db, goal_id: i64, status: &str) -> Result<(), DbError> {
    sqlx::query!(
        "UPDATE coaching_goals SET status = ?, \
         acquired_ms = CASE WHEN ? = 'acquired' \
                       THEN CAST(strftime('%s', 'now') AS INTEGER) * 1000 END \
         WHERE id = ?",
        status,
        status,
        goal_id
    )
    .execute(db.pool())
    .await?;
    Ok(())
}

/// Enregistre le verdict d'un axe sur une partie, sans écraser un verdict existant
/// (`insert_verdict`, `INSERT OR IGNORE`).
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_verdict(
    db: &Db,
    goal_id: i64,
    game_id: i64,
    value: f64,
    held: bool,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT OR IGNORE INTO goal_verdicts (goal_id, game_id, value, held) VALUES (?, ?, ?, ?)",
        goal_id,
        game_id,
        value,
        held
    )
    .execute(db.pool())
    .await?;
    Ok(())
}

/// Verdicts de l'axe sur les parties du compte `account_id` (`None` : tous), du plus récent au plus
/// ancien, `limit` au plus (`verdicts`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn verdicts(
    db: &Db,
    account_id: Option<i64>,
    goal_id: i64,
    limit: i64,
) -> Result<Vec<bool>, DbError> {
    let rows = sqlx::query!(
        "SELECT v.held AS \"held: bool\" FROM goal_verdicts v JOIN games g ON g.id = v.game_id \
         WHERE v.goal_id = ? AND (? IS NULL OR g.account_id = ?) \
         ORDER BY g.created_ms DESC, g.id DESC LIMIT ?",
        goal_id,
        account_id,
        account_id,
        limit
    )
    .fetch_all(db.pool())
    .await?;
    Ok(rows.into_iter().map(|r| r.held).collect())
}

// ---------- écran Résultats ----------

/// Partie de l'écran Résultats (`CoachingRepository.result_games`).
#[derive(Debug, Clone, PartialEq)]
pub struct ResultGame {
    /// Partie.
    pub game_id: i64,
    /// Création de la partie, en ms depuis l'époque Unix (UTC).
    pub created_ms: i64,
    /// Durée en secondes, si connue.
    pub duration_s: Option<i64>,
    /// Victoire du joueur.
    pub win: bool,
    /// Écart d'or à 15 min, si la métrique existe.
    pub gold_diff_15: Option<f64>,
    /// Champion joué.
    pub champion_id: i64,
    /// Champion recommandé par la prédiction liée, si elle existe.
    pub recommended_champion_id: Option<i64>,
    /// Champion choisi, d'après la prédiction liée.
    pub picked_champion_id: Option<i64>,
}

/// Issue et champion du joueur, lus dans le brut ; `None` si le brut est illisible ou incomplet.
fn win_and_champion(raw: &str, participant_id: Option<i64>) -> Option<(bool, i64)> {
    let participant_id = participant_id?;
    let game: serde_json::Value = serde_json::from_str(raw).ok()?;
    let me = game.get("participants")?.as_array()?.iter().find(|p| {
        p.get("participantId").and_then(serde_json::Value::as_i64) == Some(participant_id)
    })?;
    let win = me.get("stats")?.get("win")?.as_bool()?;
    Some((win, me.get("championId")?.as_i64()?))
}

/// Parties du compte des files `queue_ids`, de la plus ancienne à la plus récente. L'issue et le
/// champion se lisent dans le brut ; une partie au brut illisible est ignorée.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture), zstd ou UTF-8 invalide à la décompression d'un brut.
pub async fn result_games(
    db: &Db,
    account_id: Option<i64>,
    queue_ids: &[i64],
) -> Result<Vec<ResultGame>, DbError> {
    let rows = sqlx::query!(
        "SELECT g.id, g.queue_id, g.created_ms, g.duration_s, g.participant_id, g.raw_game, \
                m.value AS \"gold: f64\", p.recommended_champion_id, p.picked_champion_id \
         FROM games g \
         LEFT JOIN game_metrics m \
           ON m.game_id = g.id AND m.is_player = 1 AND m.metric = ? \
         LEFT JOIN predictions p ON p.game_id = g.id \
         WHERE (? IS NULL OR g.account_id = ?) \
         ORDER BY g.created_ms, g.id",
        "gold_diff_15",
        account_id,
        account_id
    )
    .fetch_all(db.pool())
    .await?;
    let mut games = Vec::new();
    for row in rows {
        if !queue_ids.contains(&row.queue_id) {
            continue;
        }
        let Some((win, champion_id)) =
            win_and_champion(&decompress(&row.raw_game)?, row.participant_id)
        else {
            continue;
        };
        games.push(ResultGame {
            game_id: row.id,
            created_ms: row.created_ms,
            duration_s: row.duration_s,
            win,
            gold_diff_15: row.gold,
            champion_id,
            recommended_champion_id: row.recommended_champion_id,
            picked_champion_id: row.picked_champion_id,
        });
    }
    Ok(games)
}

// ---------- page d'une partie ----------

/// Poste de chaque participant de la partie analysée, vide si elle ne l'est pas
/// (`CoachingRepository.game_roles`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn game_roles(db: &Db, game_id: i64) -> Result<Vec<(i64, String)>, DbError> {
    let rows = sqlx::query!(
        "SELECT DISTINCT participant_id, role AS \"role!: String\" FROM game_metrics \
         WHERE game_id = ? AND role IS NOT NULL",
        game_id
    )
    .fetch_all(db.pool())
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.participant_id, r.role))
        .collect())
}

/// Impacts d'une partie, dans l'ordre des événements (`CoachingRepository.impact_rows`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn impact_rows(db: &Db, game_id: i64) -> Result<Vec<GameImpactRow>, DbError> {
    Ok(sqlx::query_as!(
        GameImpactRow,
        "SELECT game_id, participant_id, event_ms, event_type, delta_p, model_version \
         FROM game_impacts WHERE game_id = ? ORDER BY event_ms, participant_id",
        game_id
    )
    .fetch_all(db.pool())
    .await?)
}

/// Verdict d'un axe jugé sur une partie (`CoachingRepository.game_verdicts`).
#[derive(Debug, Clone, PartialEq)]
pub struct GameVerdict {
    /// Métrique de l'axe.
    pub metric: String,
    /// Valeur du joueur sur la partie.
    pub value: f64,
    /// Cible de l'axe.
    pub target: f64,
    /// L'axe est tenu.
    pub held: bool,
    /// Référence de la cible : `norm`, `objective` ou `fixed`.
    pub reference: String,
}

/// Verdict de chaque axe jugé sur la partie, par identifiant d'axe.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn game_verdicts(db: &Db, game_id: i64) -> Result<Vec<GameVerdict>, DbError> {
    let rows = sqlx::query!(
        "SELECT g.metric, g.target, v.value, v.held AS \"held: bool\", g.reference \
         FROM goal_verdicts v JOIN coaching_goals g ON g.id = v.goal_id \
         WHERE v.game_id = ? ORDER BY g.id",
        game_id
    )
    .fetch_all(db.pool())
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| GameVerdict {
            metric: r.metric,
            value: r.value,
            target: r.target,
            held: r.held,
            reference: r.reference,
        })
        .collect())
}

/// Constat d'une partie avec la valeur du joueur et ses références (`CoachingRepository.game_findings`).
#[derive(Debug, Clone, PartialEq)]
pub struct GameFinding {
    /// Métrique.
    pub metric: String,
    /// Écart réduit du constat.
    pub z: f64,
    /// Valeur du joueur.
    pub value: f64,
    /// Moyenne de la norme du poste.
    pub norm_mean: Option<f64>,
    /// Taille de l'échantillon de la norme.
    pub norm_n: Option<i64>,
    /// Valeur de l'objectif `OneTricks`.
    pub objective_value: Option<f64>,
}

/// Constats de la partie, négatifs d'abord, par rang.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn game_findings(db: &Db, game_id: i64) -> Result<Vec<GameFinding>, DbError> {
    let rows = sqlx::query!(
        "SELECT f.metric, f.z, m.value, m.norm_mean, m.norm_n, m.objective_value \
         FROM game_findings f \
         JOIN game_metrics m ON m.game_id = f.game_id AND m.metric = f.metric AND m.is_player = 1 \
         WHERE f.game_id = ? \
         ORDER BY CASE f.polarity WHEN 'negative' THEN 0 ELSE 1 END, f.rank",
        game_id
    )
    .fetch_all(db.pool())
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| GameFinding {
            metric: r.metric,
            z: r.z,
            value: r.value,
            norm_mean: r.norm_mean,
            norm_n: r.norm_n,
            objective_value: r.objective_value,
        })
        .collect())
}
