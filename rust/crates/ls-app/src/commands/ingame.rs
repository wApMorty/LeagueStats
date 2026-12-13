//! L'écran « En partie » (`/en-partie` du client Python, `ingame_view` de `app.py`) : la partie en cours,
//! l'analyse de la dernière draft, la forme des joueurs, relus à chaque changement des sujets.

use ls_domain::view::{IngameView, Refusal};
use ls_live::Shared;
use tauri::State;

use crate::assets::Assets;
use crate::state::AppState;
use crate::views::Champions;
use crate::views::ingame::en_partie_view;

/// La vue de l'écran, d'après le dernier état de la boucle. Les objets ne sont lus que si l'analyse a un
/// plan de build, les champions que si elle existe (`ingame_view`).
pub(crate) async fn view(shared: &Shared, assets: &Assets) -> IngameView {
    let game = shared.ingame.borrow().clone();
    let latest = shared.latest();
    let analysis = latest.analysis.as_deref();
    let items = match analysis {
        Some(analysis) if analysis.loadout.as_ref().is_some_and(|l| !l.is_null()) => {
            assets.items().await
        }
        _ => None,
    };
    let champions = match analysis {
        Some(_) => Some(Champions::load(&shared.db, assets).await),
        None => None,
    };
    en_partie_view(
        game.as_ref(),
        analysis,
        items.as_deref(),
        champions.as_ref(),
        latest.scout.as_ref(),
    )
}

/// La partie en cours et l'analyse de la dernière draft.
#[tauri::command]
pub(crate) async fn ingame(state: State<'_, AppState>) -> Result<IngameView, Refusal> {
    Ok(view(&state.shared, &state.assets).await)
}
