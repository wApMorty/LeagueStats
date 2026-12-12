//! Fenêtre principale, sans cadre du système : la page dessine la barre de titre.

use ls_domain::config::client::{WINDOW_BACKGROUND, WINDOW_MIN_SIZE, WINDOW_SIZE, WINDOW_TITLE};
use tauri::window::Color;
use tauri::{App, WebviewUrl, WebviewWindowBuilder};

/// Nom interne de la fenêtre principale.
pub(crate) const MAIN: &str = "main";

/// Ouvre la fenêtre principale.
pub(crate) fn open_main(app: &App) -> tauri::Result<()> {
    let (red, green, blue) = WINDOW_BACKGROUND;
    WebviewWindowBuilder::new(app, MAIN, WebviewUrl::default())
        .title(WINDOW_TITLE)
        .inner_size(WINDOW_SIZE.0, WINDOW_SIZE.1)
        .min_inner_size(WINDOW_MIN_SIZE.0, WINDOW_MIN_SIZE.1)
        .decorations(false)
        .background_color(Color(red, green, blue, 0xff))
        .build()?;
    Ok(())
}
