//! Application `Tauri` v2 : la fenêtre du Client `LeagueStats`, branchée sur la boucle du Live Coach
//! (`ls-live`). Les écrans sont ceux de `ls-ui`, embarqués depuis son `dist/`.

mod commands;
mod log;
mod state;
mod window;

use anyhow::Context as _;
use tauri::{Manager as _, RunEvent};

pub use state::{AppState, Cli};

/// Ouvre la base, la fenêtre et la boucle du Live Coach ; rend la main à la fermeture.
///
/// # Errors
///
/// Base illisible, client `HTTP` non construit, ou fenêtre impossible à ouvrir.
pub fn run(cli: Cli) -> anyhow::Result<()> {
    let state = tauri::async_runtime::block_on(AppState::open(cli))?;
    let app = tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![commands::client_status])
        .setup(|app| {
            window::open_main(app)?;
            app.state::<AppState>().start_live_coach();
            Ok(())
        })
        .build(tauri::generate_context!())
        .context("ouverture de la fenêtre")?;
    app.run(|app, event| {
        if matches!(event, RunEvent::Exit) {
            app.state::<AppState>().stop_live_coach();
        }
    });
    Ok(())
}
