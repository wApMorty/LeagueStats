//! Ordres à la boucle du Live Coach : poste corrigé, stratégie, accusé d'affichage de la draft.

use ls_db::Db;
use ls_db::repo::settings::{list_strategies, set_active_strategy};
use ls_domain::view::Refusal;
use ls_domain::{ChampionId, Role};
use ls_live::Command;
use ls_model::strategy::all_strategies;
use tauri::State;

use crate::state::AppState;

/// Corrige le poste d'un champion, au prochain tour de la boucle (`/draft/role`).
#[tauri::command]
pub(crate) fn set_role(
    state: State<'_, AppState>,
    champion_id: u32,
    lane: String,
) -> Result<(), Refusal> {
    let lane: Role = lane
        .parse()
        .map_err(|_| Refusal::new(format!("Rôle inconnu : {lane}")))?;
    let champion = ChampionId(champion_id);
    state.shared.command(Command::Role { champion, lane });
    Ok(())
}

/// Mémorise la stratégie `name`, casse ignorée ; inconnue, rien n'est écrit.
async fn save_strategy(db: &Db, name: &str) -> Result<(), Refusal> {
    let unsaved = |error| {
        tracing::warn!("[ALERTE] Stratégie non enregistrée : {error}");
        Refusal::new("Préférences non enregistrées")
    };
    let customs = list_strategies(db).await.map_err(unsaved)?;
    let system = all_strategies(&[]).into_iter().map(|row| row.name);
    let wanted = name.to_lowercase();
    let known = system
        .chain(customs.into_iter().map(|row| row.name))
        .find(|known| known.to_lowercase() == wanted)
        .ok_or_else(|| Refusal::new(format!("Stratégie inconnue : {name}")))?;
    set_active_strategy(db, &known).await.map_err(unsaved)
}

/// Choisit la stratégie active : mémorisée, et appliquée à la draft en cours (`/strategies/active`).
#[tauri::command]
pub(crate) async fn set_strategy(state: State<'_, AppState>, name: String) -> Result<(), Refusal> {
    save_strategy(&state.shared.db, &name).await?;
    state.shared.command(Command::Reload);
    Ok(())
}

/// L'écran vient de dessiner la draft : écrit le délai au journal, une fois par draft.
#[tauri::command]
pub(crate) fn rendered(state: State<'_, AppState>) {
    state.draft_rendered();
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_db::repo::settings::list_settings;

    use super::*;

    #[tokio::test]
    async fn strategie_connue_memorisee_sous_son_nom_inconnue_refusee_sans_ecriture() {
        let db = Db::open_in_memory().await.unwrap();
        let refused = save_strategy(&db, "Hasard").await.unwrap_err();
        assert_eq!(refused.message, "Stratégie inconnue : Hasard");
        assert_eq!(list_settings(&db).await.unwrap(), None);
        save_strategy(&db, "simple").await.unwrap();
        let row = list_settings(&db).await.unwrap().unwrap();
        assert_eq!(row.active_strategy.as_deref(), Some("Simple"));
    }
}
