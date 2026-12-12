//! Commandes appelées par les écrans : une par route utile du client Python, un refus
//! ([`ls_domain::view::Refusal`]) pour un 409.
#![allow(
    clippy::needless_pass_by_value,
    reason = "Tauri passe l'état et les paramètres par valeur"
)]

pub(crate) mod draft;
pub(crate) mod home;
pub(crate) mod live;
pub(crate) mod prefs;
pub(crate) mod window;

use ls_domain::view::ClientStatus;
use tauri::State;

use crate::state::AppState;

/// Phase de jeu et état du client `LoL`.
#[tauri::command]
pub(crate) fn client_status(state: State<'_, AppState>) -> ClientStatus {
    state.client_status()
}
