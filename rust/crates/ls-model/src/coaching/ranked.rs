//! Photos de classement (`coaching/ranked.py`, SPEC-19 §8).
//!
//! Ici seulement ce qui ne parle pas au LCU : la lecture de la notification de LP et l'écriture de
//! la photo d'une partie classée. Les appels au client (`current_puuid`, `snapshot_current`,
//! `played_account`) arrivent avec `ls-live` (phase 5). La photo d'un compte inconnu n'existe pas
//! dans la base Rust (`account_id` obligatoire) : l'appelant résout le compte avant l'appel.

use ls_db::Db;
use ls_db::repo::ranks::{NewRankSnapshot, insert_rank_snapshot};
use ls_domain::config::coaching::RANKED_QUEUES;
use serde::Deserialize;
use serde_json::Value;

use crate::ModelError;

/// Notification de LP d'une partie classée (`current-lp-change-notification`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LpNotification {
    /// Partie classée qui vient de finir.
    pub game_id: i64,
    /// File (`RANKED_SOLO_5x5` ou `RANKED_FLEX_SR`).
    pub queue_type: String,
    /// Palier.
    #[serde(default)]
    pub tier: String,
    /// Division.
    #[serde(default)]
    pub division: Option<String>,
    /// Points de ligue.
    #[serde(default)]
    pub league_points: i64,
    /// Victoires de la saison.
    #[serde(default)]
    pub wins: Option<i64>,
    /// Défaites de la saison.
    #[serde(default)]
    pub losses: Option<i64>,
    /// Variation de points de la partie.
    #[serde(default)]
    pub league_points_delta: Option<i64>,
}

/// La notification de LP d'une partie classée, `None` pour `{}`, `null`, une partie sans
/// identifiant, une autre file ou une forme inattendue.
#[must_use]
pub fn valid_notification(note: &Value) -> Option<LpNotification> {
    let note: LpNotification = serde_json::from_value(note.clone()).ok()?;
    (note.game_id != 0 && RANKED_QUEUES.contains(&note.queue_type.as_str())).then_some(note)
}

/// Photo de la partie classée qui vient de finir, une seule fois par partie, au compte
/// `account_id`. Rend la ligne `[DATA]` à afficher si la photo est nouvelle, `None` si la partie
/// en avait déjà une.
///
/// # Errors
///
/// [`ModelError::Db`] sur une erreur de base.
pub async fn snapshot_after_game(
    note: &LpNotification,
    db: &Db,
    account_id: i64,
) -> Result<Option<String>, ModelError> {
    let inserted = insert_rank_snapshot(
        db,
        &NewRankSnapshot {
            account_id,
            queue: &note.queue_type,
            tier: &note.tier,
            division: note.division.as_deref(),
            lp: note.league_points,
            wins: note.wins,
            losses: note.losses,
            lp_delta: note.league_points_delta,
            game_id: Some(note.game_id),
        },
    )
    .await?;
    Ok(inserted.then(|| {
        format!(
            "[DATA] Classement : {:+} LP -> {} {} {} LP",
            note.league_points_delta.unwrap_or(0),
            note.tier,
            note.division.as_deref().unwrap_or(""),
            note.league_points
        )
    }))
}
