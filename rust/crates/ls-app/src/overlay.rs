//! Fenêtre de l'overlay de win chance (`src/winprob/overlay.py`) : transparente, sans cadre ni ombre, au
//! premier plan, hors barre des tâches, sans focus et traversée par les clics. Elle charge la page
//! `/overlay` de `ls-ui`, qui se nourrit de la vue « En partie » : aucune seconde lecture du jeu.

use ls_domain::config::client::{OVERLAY_POSITION, OVERLAY_SIZE};
use ls_domain::view::Refusal;
use tauri::{AppHandle, Manager as _, WebviewUrl, WebviewWindowBuilder};

/// Nom interne de la fenêtre de l'overlay.
pub(crate) const LABEL: &str = "overlay";

/// Un échec de la fenêtre, dit à l'écran.
fn refused(error: &tauri::Error) -> Refusal {
    Refusal::new(format!("Overlay : {error}"))
}

/// Ouvre l'overlay. Si les clics ne peuvent pas le traverser, il est refermé et le refus remonte : une
/// fenêtre qui prend les clics en pleine partie est pire que pas d'overlay.
pub(crate) fn open(app: &AppHandle) -> Result<(), Refusal> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("overlay".into()))
        .title("LeagueStats : overlay")
        .position(OVERLAY_POSITION.0, OVERLAY_POSITION.1)
        .inner_size(OVERLAY_SIZE.0, OVERLAY_SIZE.1)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        .focusable(false)
        .build()
        .map_err(|e| refused(&e))?;
    if let Err(error) = window.set_ignore_cursor_events(true) {
        if let Err(close) = window.destroy() {
            tracing::warn!("[ALERTE] Overlay non refermé : {close}");
        }
        return Err(refused(&error));
    }
    Ok(())
}

/// Ferme l'overlay s'il est ouvert.
pub(crate) fn close(app: &AppHandle) -> Result<(), Refusal> {
    app.get_webview_window(LABEL)
        .map_or(Ok(()), |window| window.close().map_err(|e| refused(&e)))
}
