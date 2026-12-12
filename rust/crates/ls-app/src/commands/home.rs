//! Accueil : la vue, et les deux écritures sur les axes de travail (`/`, `/accueil/axe` et
//! `/accueil/axe/{id}/clore` du client Python, mêmes validations et mêmes messages de refus).

use ls_db::Db;
use ls_db::repo::coaching::{goals, set_goal_status};
use ls_db::repo::reference::list_champions;
use ls_domain::Role;
use ls_domain::config::client::{GOAL_ORIGINS, GOAL_REFERENCES};
use ls_domain::view::{AxesView, HomeView, Refusal};
use ls_model::coaching::goals::set_goal;
use ls_model::coaching::grid::grid_weights;
use tauri::State;

use crate::state::AppState;
use crate::views::Champions;
use crate::views::home::{axes_view, home_view};

/// Une lecture ou une écriture que la base a refusée : détaillée au journal, résumée à l'écran.
fn failed(what: &str, error: &impl std::fmt::Display) -> Refusal {
    tracing::warn!("[ALERTE] {what} : {error}");
    Refusal::new(format!("{what} : {error}"))
}

/// Les champions de la base. Leur nom est l'identifiant de Data Dragon : le nom français de Data Dragon
/// vient avec l'écran de draft (`views::champions`).
async fn champions_of(db: &Db) -> Result<Champions, Refusal> {
    let rows = list_champions(db)
        .await
        .map_err(|error| failed("Champions non lus", &error))?;
    Ok(Champions::new(
        rows.into_iter().map(|row| (row.id, row.slug, row.name)),
    ))
}

/// Fixe un axe de travail ; `origin` et `reference` valent `player` et `norm` s'ils manquent.
async fn set_axis(
    db: &Db,
    account: Option<i64>,
    metric: &str,
    role: &str,
    origin: Option<&str>,
    reference: Option<&str>,
) -> Result<AxesView, Refusal> {
    let (origin, reference) = (origin.unwrap_or("player"), reference.unwrap_or("norm"));
    let invalid = || Refusal::new("axe invalide");
    let role: Role = role.parse().map_err(|_| invalid())?;
    if !grid_weights(role).iter().any(|(name, _)| *name == metric)
        || !GOAL_ORIGINS.contains(&origin)
        || !GOAL_REFERENCES.contains(&reference)
    {
        return Err(invalid());
    }
    let message = set_goal(db, account, metric, role, origin, reference)
        .await
        .map_err(|error| failed("Axe non fixé", &error))?;
    let notice = message.strip_prefix("[AXE] ").unwrap_or(&message);
    axes_view(db, account, Some(notice))
        .await
        .map_err(|error| failed("Axes non lus", &error))
}

/// Clôt un axe actif (statut `dropped`, comme quand le Live Coach en déplace un).
async fn drop_axis(db: &Db, account: Option<i64>, goal_id: i64) -> Result<AxesView, Refusal> {
    let active = goals(db, Some("active"))
        .await
        .map_err(|error| failed("Axes non lus", &error))?;
    if !active.iter().any(|goal| goal.id == goal_id) {
        return Err(Refusal::new("axe inconnu ou déjà clos"));
    }
    set_goal_status(db, goal_id, "dropped")
        .await
        .map_err(|error| failed("Axe non clos", &error))?;
    axes_view(db, account, Some("Axe clos"))
        .await
        .map_err(|error| failed("Axes non lus", &error))
}

/// L'accueil du coaching du compte joué : celui du client, à défaut le dernier vu en base.
#[tauri::command]
pub(crate) async fn home(state: State<'_, AppState>) -> Result<HomeView, Refusal> {
    let db = &state.shared.db;
    let account = ls_live::played_account(&state.shared, &*state.lcu).await;
    let champions = champions_of(db).await?;
    home_view(db, account, &champions, state.shared.clock.now_ms(), None)
        .await
        .map_err(|error| failed("Accueil non lu", &error))
}

/// Fixe un axe de travail ; rend les places d'axe à jour, avec le message de l'écriture.
#[tauri::command]
pub(crate) async fn goal_set(
    state: State<'_, AppState>,
    metric: String,
    role: String,
    origin: Option<String>,
    reference: Option<String>,
) -> Result<AxesView, Refusal> {
    let account = ls_live::played_account(&state.shared, &*state.lcu).await;
    set_axis(
        &state.shared.db,
        account,
        &metric,
        &role,
        origin.as_deref(),
        reference.as_deref(),
    )
    .await
}

/// Clôt un axe actif ; rend les places d'axe à jour.
#[tauri::command]
pub(crate) async fn goal_drop(
    state: State<'_, AppState>,
    goal_id: i64,
) -> Result<AxesView, Refusal> {
    let account = ls_live::played_account(&state.shared, &*state.lcu).await;
    drop_axis(&state.shared.db, account, goal_id).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_db::repo::coaching::list_coaching_goals;
    use ls_domain::view::GoalSlot;

    use super::*;

    #[tokio::test]
    async fn un_axe_invalide_est_refuse_sans_rien_ecrire() {
        let db = Db::open_in_memory().await.unwrap();
        for (metric, role, origin, reference) in [
            ("untraded_deaths_14", "nulle part", None, None),
            ("cs_per_min", "top", None, None), // hors de la grille du poste
            ("untraded_deaths_14", "top", Some("moi"), None),
            ("untraded_deaths_14", "top", None, Some("fixe")),
        ] {
            let refused = set_axis(&db, None, metric, role, origin, reference)
                .await
                .unwrap_err();
            assert_eq!(refused.message, "axe invalide", "{metric} {role}");
        }
        assert!(list_coaching_goals(&db).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn un_axe_fixe_s_affiche_avec_le_message_de_l_ecriture() {
        let db = Db::open_in_memory().await.unwrap();
        let axes = set_axis(&db, None, "untraded_deaths_14", "top", None, None)
            .await
            .unwrap();
        assert!(
            axes.notice
                .as_deref()
                .is_some_and(|notice| notice.starts_with("Nouvel axe de travail"))
        );
        assert!(matches!(axes.cards.first(), Some(GoalSlot::Goal(_))));
        assert_eq!(axes.note, "1 axe actif sur 2");
        let stored = list_coaching_goals(&db).await.unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(
            (stored[0].origin.as_str(), stored[0].reference.as_str()),
            ("player", "fixed")
        );
    }

    #[tokio::test]
    async fn on_ne_clot_qu_un_axe_actif() {
        let db = Db::open_in_memory().await.unwrap();
        set_axis(&db, None, "untraded_deaths_14", "top", None, None)
            .await
            .unwrap();
        let id = list_coaching_goals(&db).await.unwrap()[0].id;
        let refused = drop_axis(&db, None, id + 1).await.unwrap_err();
        assert_eq!(refused.message, "axe inconnu ou déjà clos");
        let axes = drop_axis(&db, None, id).await.unwrap();
        assert_eq!(axes.notice.as_deref(), Some("Axe clos"));
        assert_eq!(axes.note, "0 axe actif sur 2");
        assert_eq!(list_coaching_goals(&db).await.unwrap()[0].status, "dropped");
        let refused = drop_axis(&db, None, id).await.unwrap_err();
        assert_eq!(refused.message, "axe inconnu ou déjà clos");
    }
}
