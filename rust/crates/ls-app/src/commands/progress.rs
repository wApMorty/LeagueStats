//! Écrans Rang, Progression et Calibration (`/rang`, `/progression`, `/calibration` et
//! `/calibration/appliquer` du client Python, `coaching` de `app.py`).
//!
//! Lecture seule, sauf « Appliquer » : il écrit l'artefact `calibration`, que la prochaine draft et le
//! prochain rafraîchissement lisent ; la draft en cours est rechargée. Une base illisible est un refus
//! affiché dans l'écran, jamais un écran blanc.

use ls_db::Db;
use ls_db::repo::coaching::{player_history, player_roles};
use ls_db::repo::predictions::{labelled_rows, labelled_versions};
use ls_db::repo::ranks::{rank_account, rank_snapshots};
use ls_domain::view::{CalibrationView, ProgressionView, RankView, Refusal};
use ls_draft::calibration_notice::{Proposal, apply};
use ls_live::Command;
use ls_model::calibration::{Calibration, Row};
use tauri::State;

use crate::state::AppState;
use crate::views::calibration::{self, Reading, applied_message, chosen_version};
use crate::views::progression::{self, shown_role};
use crate::views::rank;

/// Lignes d'historique lues par l'écran Progression (`player_history`, 1000 par défaut du Python).
const HISTORY_LIMIT: i64 = 1000;

/// Le texte d'un écran Calibration quand l'artefact ne s'écrit pas.
const WRITE_FAILED: &str = "Écriture de la calibration impossible, rien n'est modifié";

/// Une lecture que la base a refusée : détaillée au journal, résumée à l'écran.
fn failed(what: &str, error: &impl std::fmt::Display) -> Refusal {
    tracing::warn!("[ALERTE] {what} : {error}");
    Refusal::new(format!("{what} : {error}"))
}

/// L'écran Rang du compte `account`, à défaut du dernier compte qui a une photo.
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas.
pub async fn rank_of(db: &Db, account: Option<i64>) -> Result<RankView, Refusal> {
    let read = async {
        let id = match account {
            Some(account) => Some(account),
            None => rank_account(db).await?,
        };
        rank_snapshots(db, id).await
    };
    let history = read.await.map_err(|error| failed("Rang non lu", &error))?;
    Ok(rank::rank_view(&history))
}

/// L'écran Progression du poste `role` (à défaut le plus joué) du compte `account`.
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas.
pub async fn progression_of(
    db: &Db,
    account: Option<i64>,
    role: Option<&str>,
) -> Result<ProgressionView, Refusal> {
    let read = async {
        let roles = player_roles(db, account).await?;
        let shown = shown_role(&roles, role);
        let history = player_history(db, account, Some(shown.as_str()), HISTORY_LIMIT).await?;
        Ok::<_, ls_db::DbError>(progression::progression_view(&roles, &history, shown))
    };
    read.await
        .map_err(|error| failed("Progression non lue", &error))
}

/// L'écran Calibration de la version `requested` (à défaut la courante), lu sous le réglage `current`, et
/// la proposition qu'« Appliquer » écrirait.
async fn read_calibration(
    db: &Db,
    account: Option<i64>,
    requested: Option<&str>,
    phase_kind: &str,
    current: &Calibration,
) -> Result<(CalibrationView, Option<Proposal>), Refusal> {
    let read = async {
        let versions = labelled_versions(db, account).await?;
        let chosen = chosen_version(&versions, requested, &current.version);
        let rows: Vec<Row> = match &chosen {
            Some(version) => labelled_rows(db, version, account)
                .await?
                .into_iter()
                .map(|(probability, win)| (probability, i64::from(win)))
                .collect(),
            None => Vec::new(),
        };
        Ok::<_, ls_db::DbError>((versions, chosen, rows))
    };
    let (versions, chosen, rows) = read
        .await
        .map_err(|error| failed("Calibration non lue", &error))?;
    Ok(calibration::calibration_view(&Reading {
        versions: &versions,
        chosen: chosen.as_deref(),
        rows: &rows,
        current,
        phase_kind,
    }))
}

/// L'écran Calibration de la version `requested` (à défaut la courante).
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas.
pub async fn calibration_of(
    db: &Db,
    account: Option<i64>,
    requested: Option<&str>,
    phase_kind: &str,
) -> Result<CalibrationView, Refusal> {
    let current = Calibration::load(db).await;
    read_calibration(db, account, requested, phase_kind, &current)
        .await
        .map(|(view, _)| view)
}

/// Applique la proposition du diagnostic de la version courante. Rend l'écran à jour et si le réglage a
/// été écrit : refusé (écran inchangé, sans message) si la vue l'interdit, version non courante, draft ou
/// partie en cours, moins d'issues que nécessaire, intervalle qui contient 1 ; si l'artefact ne s'écrit
/// pas, l'écran porte le message et rien n'est modifié. Après l'application, l'ancienne version reste
/// affichée avec ses issues : la nouvelle n'en a pas encore.
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas.
pub async fn apply_calibration(
    db: &Db,
    account: Option<i64>,
    phase_kind: &str,
    now_ms: i64,
) -> Result<(CalibrationView, bool), Refusal> {
    let before = Calibration::load(db).await;
    let (view, proposal) = read_calibration(db, account, None, phase_kind, &before).await?;
    let Some(proposal) = proposal else {
        return Ok((view, false));
    };
    let shown = view.version.clone();
    let written = apply(db, &proposal, now_ms).await;
    let current = Calibration::load(db).await;
    let (mut again, _) =
        read_calibration(db, account, shown.as_deref(), phase_kind, &current).await?;
    match written {
        Ok(_) => {
            again.message = Some(applied_message(&before, &proposal));
            Ok((again, true))
        }
        Err(error) => {
            tracing::warn!("[ALERTE] Calibration non écrite : {error}");
            again.message = Some(WRITE_FAILED.to_owned());
            Ok((again, false))
        }
    }
}

/// L'écran Rang du compte joué.
#[tauri::command]
pub(crate) async fn rank_view(state: State<'_, AppState>) -> Result<RankView, Refusal> {
    let account = ls_live::played_account(&state.shared, &*state.lcu).await;
    rank_of(&state.shared.db, account).await
}

/// L'écran Progression du poste `role` (à défaut le plus joué).
#[tauri::command]
pub(crate) async fn progression_view(
    state: State<'_, AppState>,
    role: Option<String>,
) -> Result<ProgressionView, Refusal> {
    let account = ls_live::played_account(&state.shared, &*state.lcu).await;
    progression_of(&state.shared.db, account, role.as_deref()).await
}

/// L'écran Calibration de la version `version` (à défaut la courante).
#[tauri::command]
pub(crate) async fn calibration_view(
    state: State<'_, AppState>,
    version: Option<String>,
) -> Result<CalibrationView, Refusal> {
    let account = ls_live::played_account(&state.shared, &*state.lcu).await;
    calibration_of(
        &state.shared.db,
        account,
        version.as_deref(),
        &state.client_status().kind,
    )
    .await
}

/// Applique la calibration proposée ; la draft en cours repart des nouveaux K.
#[tauri::command]
pub(crate) async fn calibration_apply(
    state: State<'_, AppState>,
) -> Result<CalibrationView, Refusal> {
    let account = ls_live::played_account(&state.shared, &*state.lcu).await;
    let (view, applied) = apply_calibration(
        &state.shared.db,
        account,
        &state.client_status().kind,
        state.shared.clock.now_ms(),
    )
    .await?;
    if applied {
        state.shared.command(Command::Reload);
    }
    Ok(view)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_db::repo::artifacts::latest_artifact;
    use ls_db::repo::games::upsert_account;
    use ls_db::repo::predictions::{PredictionRow, insert_predictions};

    use super::*;

    /// 120 prédictions de la version `version`, très en deçà de ce qui s'est passé : un facteur net.
    async fn seeded(version: &str) -> (Db, i64) {
        let db = Db::open_in_memory().await.unwrap();
        let account = upsert_account(&db, "p0001").await.unwrap();
        let rows: Vec<PredictionRow> = (0..120)
            .map(|i| PredictionRow {
                id: i + 1,
                account_id: Some(account),
                created_ms: 1_000 + i,
                game_id: None,
                strategy: None,
                model_version: version.to_owned(),
                probability: if i % 2 == 0 { 0.6 } else { 0.4 },
                outcome: Some(if i % 2 == 0 { i % 10 != 0 } else { i % 10 == 1 }),
                recommended_champion_id: None,
                picked_champion_id: None,
                adherence_gap_pts: None,
            })
            .collect();
        let mut tx = db.begin().await.unwrap();
        insert_predictions(&mut tx, &rows).await.unwrap();
        tx.commit().await.unwrap();
        (db, account)
    }

    #[tokio::test]
    async fn les_trois_ecrans_se_lisent_sur_une_base_vide() {
        let db = Db::open_in_memory().await.unwrap();
        let rank = rank_of(&db, None).await.unwrap();
        assert!(rank.empty && rank.cards.len() == 2);
        let progression = progression_of(&db, None, Some("jungle")).await.unwrap();
        assert!(progression.empty);
        assert_eq!(progression.role, "jungle");
        let calibration = calibration_of(&db, None, None, "closed").await.unwrap();
        assert!(calibration.empty && calibration.versions.is_empty());
    }

    #[tokio::test]
    async fn l_application_est_refusee_sans_rien_ecrire_quand_la_vue_l_interdit() {
        let current = Calibration::default().version;
        let (db, account) = seeded(&current).await;
        // Pendant une partie, puis sans issues du tout : l'écran revient tel qu'il est.
        let (view, applied) = apply_calibration(&db, Some(account), "game", 5_000)
            .await
            .unwrap();
        assert!(!applied && view.message.is_none() && !view.can_apply);
        assert_eq!(view.apply_reason.as_deref(), Some("Partie en cours"));
        assert!(latest_artifact(&db, "calibration").await.unwrap().is_none());
        let empty = Db::open_in_memory().await.unwrap();
        let (view, applied) = apply_calibration(&empty, None, "closed", 5_000)
            .await
            .unwrap();
        assert!(!applied && view.empty);
        assert!(
            latest_artifact(&empty, "calibration")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn apres_l_application_l_ancienne_version_garde_ses_issues() {
        let current = Calibration::default();
        let (db, account) = seeded(&current.version).await;
        let (view, applied) = apply_calibration(&db, Some(account), "closed", 5_000)
            .await
            .unwrap();
        assert!(applied, "{:?}", view.apply_reason);
        let message = view.message.unwrap();
        assert!(
            message.starts_with("Réglage appliqué : K_MATCHUP 0,68 → "),
            "{message}"
        );
        assert!(message.ends_with("version spec43-v1+cal1."), "{message}");
        // L'ancienne version reste affichée, avec ses 120 issues ; la nouvelle n'en a pas encore.
        assert_eq!(view.version.as_deref(), Some(current.version.as_str()));
        assert_eq!(view.n, 120);
        assert_eq!(view.current, "spec43-v1+cal1");
        assert!(!view.can_apply);
        assert_eq!(
            view.apply_reason.as_deref(),
            Some("Seule la version courante spec43-v1+cal1 se règle")
        );
        let stored = latest_artifact(&db, "calibration").await.unwrap().unwrap();
        assert_eq!(stored.version, "spec43-v1+cal1");
        assert!(Calibration::load(&db).await.k_matchup > current.k_matchup);
        // Une seconde application n'a plus de proposition : la version courante n'a pas d'issue.
        let (_, again) = apply_calibration(&db, Some(account), "closed", 6_000)
            .await
            .unwrap();
        assert!(!again);
    }
}
