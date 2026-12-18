//! Application `Tauri` v2 : la fenêtre du Client `LeagueStats`, branchée sur la boucle du Live Coach
//! (`ls-live`). Les écrans sont ceux de `ls-ui`, embarqués depuis son `dist/`.

mod assets;
mod bridge;
mod commands;
mod log;
mod overlay;
mod state;
mod window;

pub mod update;
pub mod views;

use std::sync::Arc;

use anyhow::Context as _;
use tauri::{Emitter as _, Manager as _, RunEvent};

pub use commands::client::{
    collection_screen, game_screen, history_screen, profile_screen, social_screen,
};
pub use commands::games::{read_list, read_page};
pub use commands::lobby::{create_lobby, leave_lobby, lobby_screen, set_lobby_positions};
pub use commands::meta::{
    Ask, Env, Taken, create_of as meta_create_panel, exclude_of as meta_exclude_panel,
    generate_of as meta_generate_panel, pass_of as meta_pass_panel, take_of as meta_take_panel,
    view_of as meta_screen,
};
pub use commands::plans::{
    delete_of as plan_delete_of, save_of as plan_save_of, view_of as plans_screen,
};
pub use commands::pool::{Edited, edit as edit_pool};
pub use commands::strategies::{
    Edited as StrategyEdited, edit as edit_strategy, view_of as strategies_screen,
};
pub use state::{AppState, Cli, check};

/// `--check` : [`check`] sur la base `db`, résultat sur la console.
///
/// # Errors
///
/// Celles de [`check`].
pub fn check_and_report(db: Option<std::path::PathBuf>) -> anyhow::Result<()> {
    let path = tauri::async_runtime::block_on(check(db))?;
    println!("[OK] base et migrations à jour : {}", path.display());
    Ok(())
}

/// Ouvre la base, la fenêtre et la boucle du Live Coach ; rend la main à la fermeture.
///
/// # Errors
///
/// Base illisible, client `HTTP` non construit, ou fenêtre impossible à ouvrir.
pub fn run(cli: Cli) -> anyhow::Result<()> {
    let state = tauri::async_runtime::block_on(AppState::open(cli))?;
    let app = tauri::Builder::default()
        .manage(state)
        .manage(window::Placement::default())
        .register_asynchronous_uri_scheme_protocol("ddragon", serve_image)
        .invoke_handler(tauri::generate_handler![
            commands::client_status,
            commands::draft::draft_view,
            commands::draft::draft_grimoire,
            commands::draft::draft_action,
            commands::loadout::draft_runes,
            commands::loadout::draft_loadout,
            commands::loadout::draft_loadout_pages,
            commands::loadout::draft_plan,
            commands::loadout::draft_loadout_manual,
            commands::loadout::draft_loadout_send,
            commands::skins::draft_skin,
            commands::swaps::draft_swap,
            commands::found::found,
            commands::found::found_answer,
            commands::ingame::ingame,
            commands::queue::queue,
            commands::queue::queue_start,
            commands::queue::queue_cancel,
            commands::client::profile,
            commands::client::history,
            commands::client::history_game,
            commands::client::collection,
            commands::client::social,
            commands::lobby::lobby,
            commands::lobby::lobby_create,
            commands::lobby::lobby_leave,
            commands::lobby::lobby_positions,
            commands::data::data_status,
            commands::data::data_refresh,
            commands::data::data_stop,
            commands::data::data_elo,
            commands::home::home,
            commands::home::goal_set,
            commands::home::goal_drop,
            commands::meta::meta_view,
            commands::meta::meta_generate,
            commands::meta::meta_create,
            commands::meta::meta_exclude,
            commands::meta::meta_take,
            commands::meta::meta_pass,
            commands::games::games_view,
            commands::games::game_page,
            commands::games::postgame,
            commands::games::game_lp,
            commands::progress::rank_view,
            commands::progress::progression_view,
            commands::progress::calibration_view,
            commands::progress::calibration_apply,
            commands::plans::plans_view,
            commands::plans::plan_save,
            commands::plans::plan_delete,
            commands::strategies::strategies_view,
            commands::strategies::strategy_edit,
            commands::pool::pool_view,
            commands::pool::pool_edit,
            commands::pool::pool_tree,
            commands::live::set_role,
            commands::live::set_strategy,
            commands::live::rendered,
            commands::prefs::get_motion,
            commands::prefs::set_motion,
            commands::window::minimize,
            commands::window::toggle_maximize,
            commands::window::close,
            commands::window::start_dragging,
            commands::window::start_resize_dragging,
            commands::overlay::overlay_available,
            commands::overlay::overlay_toggle,
        ])
        .on_window_event(|window, event| {
            // Traversé par les clics, l'overlay ne peut pas se fermer seul : il part avec la principale,
            // sinon l'application ne s'arrêterait jamais.
            if window.label() == window::MAIN
                && matches!(event, tauri::WindowEvent::Destroyed)
                && let Err(refusal) = overlay::close(window.app_handle())
            {
                tracing::warn!("[ALERTE] {}", refusal.message);
            }
        })
        .setup(|app| {
            window::open_main(app)?;
            start_bridge(app.handle());
            app.state::<AppState>().start_live_coach();
            Ok(())
        })
        .build(tauri::generate_context!())
        .context("ouverture de la fenêtre")?;
    app.run(|app, event| {
        if matches!(event, RunEvent::Exit) {
            let state = app.state::<AppState>();
            // Sans l'attendre : le run s'arrête à sa prochaine requête, le référentiel reste intact.
            state.update.stop();
            state.stop_live_coach();
        }
    });
    Ok(())
}

/// Relaie la boucle et le client `LoL` vers les écrans ; à lancer avant la boucle.
fn start_bridge(app: &tauri::AppHandle) {
    let emitter = || {
        let app = app.clone();
        move |topic: &'static str, payload: serde_json::Value| {
            if let Err(error) = app.emit(topic, payload) {
                tracing::warn!("[ALERTE] Événement « {topic} » non émis : {error}");
            }
        }
    };
    let state = app.state::<AppState>();
    let shared = Arc::clone(&state.shared);
    let assets = Arc::clone(&state.assets);
    let client = (Arc::clone(&state.lcu), Arc::clone(&state.skins));
    let events = shared.events();
    tauri::async_runtime::spawn(bridge::relay(shared, assets, client, events, emitter()));
    tauri::async_runtime::spawn(bridge::relay_lcu(emitter()));
}

/// Protocole `ddragon:` : `/<sorte>/<nom>`, rien d'autre. Le chemin est validé par
/// [`ls_domain::ddragon::parse_asset_path`] avant tout accès au cache.
#[allow(
    clippy::needless_pass_by_value,
    reason = "signature imposée par `register_asynchronous_uri_scheme_protocol`"
)]
fn serve_image(
    context: tauri::UriSchemeContext<'_, tauri::Wry>,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    let assets = Arc::clone(&context.app_handle().state::<AppState>().assets);
    let path = request.uri().path().to_owned();
    tauri::async_runtime::spawn(async move {
        let served = assets.serve(&path).await;
        let response = tauri::http::Response::builder()
            .status(served.status)
            .header("Content-Type", served.media_type)
            .header("Cache-Control", served.cache_control)
            .body(served.body);
        match response {
            Ok(response) => responder.respond(response),
            Err(error) => {
                tracing::warn!("[ALERTE] Réponse d'image non construite : {error}");
                responder.respond(tauri::http::Response::new(Vec::new()));
            }
        }
    });
}
