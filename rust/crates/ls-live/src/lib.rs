//! Boucle du Live Coach (SPEC-66) : phase du client, draft, après-partie, collecte, éclaireur et
//! partie en cours, sur le trait [`ls_lcu::Lcu`].
//!
//! [`Monitor::run`] lance une tâche par travail ; chacune est une [`Step`], rejouée par [`serve`] qui
//! survit à ses `panic` et garde son état. Les tâches partagent [`Shared`] : base, horloge, canaux.
//! L'interface s'abonne à [`Shared::events`], relit le dernier état par [`Shared::latest`] et dépose ses
//! [`Command`]. Best-effort : aucune erreur n'arrête la boucle.

mod account;
mod builds;
mod clock;
mod command;
mod crawl;
mod draft;
mod event;
mod hover;
mod ingame;
mod lifecycle;
mod loadout;
mod monitor;
mod outcome;
mod phase;
mod post_game;
mod reality;
mod scout;
mod shared;
mod supervise;
mod ticks;

pub use account::{connected_account, played_account};
pub use builds::{Ask, Builds, Loaded, Pages};
pub use clock::Clock;
pub use command::Command;
pub use crawl::Crawler;
pub use event::Event;
pub use ingame::{InGame, LiveGame, LiveState, Objective};
pub use loadout::write_page;
pub use monitor::Monitor;
pub use outcome::resolve_pending;
pub use phase::{PhaseInfo, PhaseKind, PhaseTracker};
pub use post_game::{PostGame, PostGameEvent};
pub use scout::{Player, PlayerForm, Scout, ScoutReport};
pub use shared::{Latest, Shared};
pub use supervise::{Step, serve};
pub use ticks::{Journal, TickTimer, draft_displayed};
