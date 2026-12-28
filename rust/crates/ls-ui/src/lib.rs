//! Écrans du Client `LeagueStats` en `Leptos`, rendus côté client (`WASM`) dans la fenêtre Tauri.
//!
//! Les écrans n'appellent que [`api`], qui passe par le [`Backend`] choisi à la compilation :
//! l'application ([`TauriBackend`]), ou les données de `demo/` (feature `demo`).
#![allow(
    clippy::must_use_candidate,
    reason = "un composant Leptos est toujours rendu par `view!`"
)]

pub mod api;
mod app;
mod backend;
mod ban_logic;
mod coaching_motion;
mod motion;
mod nav;
mod rune_logic;
mod screens;
mod shell;
mod slot_logic;
mod swipe_logic;
mod theme_logic;
mod transition;

pub use app::App;
#[cfg(feature = "demo")]
pub use backend::DemoBackend;
#[cfg(not(feature = "demo"))]
pub use backend::TauriBackend;
pub use backend::{Backend, Current};
