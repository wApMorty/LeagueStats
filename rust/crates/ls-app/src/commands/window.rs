//! Gestes de la barre de titre (`WindowApi` de `src/client/window.py`) : la page dessine le cadre, ces
//! commandes agissent sur la fenêtre qui les appelle. Le déplacement et le redimensionnement sont ceux
//! du système, que voient Komorebi et l'ancrage, sans correction à la main des bords gauche et haut.

use ls_domain::view::Refusal;
use tauri::{PhysicalPosition, PhysicalSize, State, WebviewWindow, Window};

use crate::window::{Placement, Rect, direction_name, toggle};

type Reply = Result<(), Refusal>;

/// Un échec de la fenêtre, dit à l'écran.
fn refused(error: &tauri::Error) -> Refusal {
    Refusal::new(format!("Fenêtre : {error}"))
}

/// Réduit la fenêtre.
#[tauri::command]
pub(crate) fn minimize(window: WebviewWindow) -> Reply {
    window.minimize().map_err(|e| refused(&e))
}

/// Ferme la fenêtre ; fermer la principale arrête l'application.
#[tauri::command]
pub(crate) fn close(window: WebviewWindow) -> Reply {
    window.close().map_err(|e| refused(&e))
}

/// Déplacement natif, appelé à l'appui dans la barre de titre.
#[tauri::command]
pub(crate) fn start_dragging(window: WebviewWindow) -> Reply {
    window.start_dragging().map_err(|e| refused(&e))
}

/// Redimensionnement natif depuis un bord (`n`, `s`, `e`, `w`) ou un coin (`ne`, `nw`, `se`, `sw`).
#[tauri::command]
pub(crate) fn start_resize_dragging(window: Window, edge: String) -> Reply {
    let name =
        direction_name(&edge).ok_or_else(|| Refusal::new(format!("Bord inconnu : {edge}")))?;
    let direction = serde_json::from_value(serde_json::Value::from(name))
        .map_err(|e| Refusal::new(format!("Bord inconnu : {e}")))?;
    window
        .start_resize_dragging(direction)
        .map_err(|e| refused(&e))
}

/// « Agrandir » : la zone utile de l'écran de la fenêtre ; rappelé, la taille d'avant.
#[tauri::command]
pub(crate) fn toggle_maximize(window: WebviewWindow, placement: State<'_, Placement>) -> Reply {
    let Some(monitor) = window.current_monitor().map_err(|e| refused(&e))? else {
        // Aucun écran connu : l'agrandissement natif.
        let maximized = window.is_maximized().map_err(|e| refused(&e))?;
        let done = if maximized {
            window.unmaximize()
        } else {
            window.maximize()
        };
        return done.map_err(|e| refused(&e));
    };
    let position = window.outer_position().map_err(|e| refused(&e))?;
    let size = window.inner_size().map_err(|e| refused(&e))?;
    let current = Rect {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
    };
    let work = monitor.work_area();
    let work = Rect {
        x: work.position.x,
        y: work.position.y,
        width: work.size.width,
        height: work.size.height,
    };
    let mut saved = placement
        .0
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (next, target) = toggle(*saved, current, work);
    window
        .set_size(PhysicalSize::new(target.width, target.height))
        .map_err(|e| refused(&e))?;
    window
        .set_position(PhysicalPosition::new(target.x, target.y))
        .map_err(|e| refused(&e))?;
    *saved = next;
    Ok(())
}
