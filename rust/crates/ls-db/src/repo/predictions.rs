//! Dépôt des prédictions (`0002_personal.sql`) : `predictions` et leurs choix `prediction_picks`.
//!
//! Les `insert_*` écrivent dans une connexion fournie ; les `list_*` relisent, triés par clé.

use std::collections::BTreeSet;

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

/// Prédiction de fin de draft, à insérer par [`insert_prediction`].
#[derive(Debug, Clone, PartialEq)]
pub struct NewPrediction<'a> {
    /// Compte connecté pendant la draft.
    pub account_id: Option<i64>,
    /// Création, en ms depuis l'époque Unix (UTC).
    pub created_ms: i64,
    /// Stratégie active ; elle ne change pas la probabilité.
    pub strategy: Option<&'a str>,
    /// Version du modèle.
    pub model_version: &'a str,
    /// Probabilité de victoire prédite, entre 0 et 1.
    pub probability: f64,
    /// Conseil n° 1 du dernier classement avant le lock.
    pub recommended_champion_id: Option<i64>,
    /// Champion du joueur.
    pub picked_champion_id: Option<i64>,
    /// Écart entre le n° 1 et le pick du joueur, en points.
    pub adherence_gap_pts: Option<f64>,
    /// Champions alliés et leur poste, dans l'ordre de la draft.
    pub allies: &'a [(i64, Option<&'a str>)],
    /// Champions ennemis et leur poste, dans l'ordre de la draft.
    pub enemies: &'a [(i64, Option<&'a str>)],
}

/// Écrit une prédiction sans issue et ses choix de draft, en une transaction ; rend son
/// identifiant.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion) : rien n'est écrit.
pub async fn insert_prediction(db: &Db, new: &NewPrediction<'_>) -> Result<i64, DbError> {
    let mut tx = db.begin().await?;
    let id = sqlx::query!(
        "INSERT INTO predictions \
         (account_id, created_ms, strategy, model_version, probability, recommended_champion_id, \
          picked_champion_id, adherence_gap_pts) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        new.account_id,
        new.created_ms,
        new.strategy,
        new.model_version,
        new.probability,
        new.recommended_champion_id,
        new.picked_champion_id,
        new.adherence_gap_pts,
    )
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    let side = |name: &str, picks: &[(i64, Option<&str>)]| -> Vec<PredictionPickRow> {
        (0..)
            .zip(picks)
            .map(|(slot, (champion_id, role))| PredictionPickRow {
                prediction_id: id,
                side: name.to_owned(),
                slot,
                champion_id: *champion_id,
                role: role.map(str::to_owned),
            })
            .collect()
    };
    insert_prediction_picks(&mut tx, &side("ally", new.allies)).await?;
    insert_prediction_picks(&mut tx, &side("enemy", new.enemies)).await?;
    tx.commit().await?;
    Ok(id)
}

/// Prédiction sans issue, à rapprocher d'une partie.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingPredictionRow {
    /// Identifiant de la prédiction.
    pub id: i64,
    /// Création, `YYYY-MM-DD HH:MM:SS` en UTC, comme le `created_utc` du Python.
    pub created_utc: String,
    /// Probabilité de victoire prédite.
    pub probability: f64,
    /// Champions alliés, par emplacement.
    pub allies: Vec<i64>,
    /// Champions ennemis, par emplacement.
    pub enemies: Vec<i64>,
}

/// Au plus `limit` prédictions sans issue, la plus récente d'abord (`get_pending_predictions`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn pending_predictions(
    db: &Db,
    limit: i64,
) -> Result<Vec<PendingPredictionRow>, DbError> {
    let rows = sqlx::query!(
        "SELECT id, probability, \
                strftime('%Y-%m-%d %H:%M:%S', created_ms / 1000, 'unixepoch') AS \"created!: String\" \
         FROM predictions WHERE outcome IS NULL ORDER BY id DESC LIMIT ?",
        limit
    )
    .fetch_all(db.pool())
    .await?;
    let mut pending = Vec::with_capacity(rows.len());
    for row in rows {
        let picks = sqlx::query!(
            "SELECT side, champion_id FROM prediction_picks WHERE prediction_id = ? ORDER BY side, slot",
            row.id
        )
        .fetch_all(db.pool())
        .await?;
        let of = |side: &str| {
            picks
                .iter()
                .filter(|p| p.side == side)
                .map(|p| p.champion_id)
                .collect()
        };
        pending.push(PendingPredictionRow {
            id: row.id,
            created_utc: row.created,
            probability: row.probability,
            allies: of("ally"),
            enemies: of("enemy"),
        });
    }
    Ok(pending)
}

/// Parties déjà rattachées à une prédiction (`get_labelled_game_ids`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn labelled_game_ids(db: &Db) -> Result<BTreeSet<i64>, DbError> {
    Ok(sqlx::query_scalar!(
        "SELECT game_id AS \"game_id!: i64\" FROM predictions WHERE game_id IS NOT NULL"
    )
    .fetch_all(db.pool())
    .await?
    .into_iter()
    .collect())
}

/// Pose l'issue d'une prédiction et sa partie (`update_prediction_outcome`). `false` si la
/// prédiction n'existe pas, ou si la partie est déjà rattachée à une autre (index unique) : rien
/// n'est alors écrit.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, écriture).
pub async fn set_outcome(db: &Db, id: i64, win: bool, game_id: i64) -> Result<bool, DbError> {
    let done = sqlx::query!(
        "UPDATE OR IGNORE predictions SET outcome = ?, game_id = ? WHERE id = ?",
        win,
        game_id,
        id
    )
    .execute(db.pool())
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Couples (probabilité prédite, victoire) des prédictions labellisées sous `model_version`, du
/// compte `account_id` (`None` : tous), par identifiant (`fetch_labeled_predictions`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn labelled_rows(
    db: &Db,
    model_version: &str,
    account_id: Option<i64>,
) -> Result<Vec<(f64, bool)>, DbError> {
    let rows = sqlx::query!(
        "SELECT probability, outcome AS \"outcome!: bool\" FROM predictions \
         WHERE outcome IS NOT NULL AND model_version = ? AND (? IS NULL OR account_id = ?) \
         ORDER BY id",
        model_version,
        account_id,
        account_id
    )
    .fetch_all(db.pool())
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.probability, r.outcome))
        .collect())
}

/// Les versions du modèle qui ont des prédictions labellisées, du compte `account_id` (`None` : tous), avec
/// leur nombre, de la plus fournie à la moins fournie (`CoachingRepository.labelled_versions`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn labelled_versions(
    db: &Db,
    account_id: Option<i64>,
) -> Result<Vec<(String, i64)>, DbError> {
    let rows = sqlx::query!(
        "SELECT model_version, COUNT(*) AS \"n!: i64\" FROM predictions \
         WHERE outcome IS NOT NULL AND (? IS NULL OR account_id = ?) \
         GROUP BY model_version ORDER BY COUNT(*) DESC, model_version",
        account_id,
        account_id
    )
    .fetch_all(db.pool())
    .await?;
    Ok(rows.into_iter().map(|r| (r.model_version, r.n)).collect())
}

/// La prédiction de draft rattachée à la partie : probabilité et version du modèle
/// (`CoachingRepository.prediction`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn game_prediction(db: &Db, game_id: i64) -> Result<Option<(f64, String)>, DbError> {
    let row = sqlx::query!(
        "SELECT probability, model_version FROM predictions WHERE game_id = ?",
        game_id
    )
    .fetch_optional(db.pool())
    .await?;
    Ok(row.map(|r| (r.probability, r.model_version)))
}
