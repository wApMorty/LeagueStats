//! Client `LCU` : API locale du client League of Legends, certificat épinglé, boucle du Live Coach.
//!
//! - [`Lcu`] : le trait des lectures et écritures, implémenté par [`LcuClient`] (le vrai client, racine
//!   Riot seule acceptée), [`ReplayLcu`] (un enregistrement) et [`Yielding`] (rend la main pendant la
//!   draft) ;
//! - [`credentials`] : `lockfile`, puis processus `LeagueClientUx` (Windows) ;
//! - [`events`] : flux des événements `WebSocket` du client (reconnexion comprise) ;
//! - [`history`] : décodage des réponses d'historique.

mod discover;
mod error;
pub mod history;
mod http;
mod lcu;
mod live;
mod replay;
mod reply;
mod tls;
mod ws;
mod yielding;

pub use discover::{Credentials, credentials, parse_command_line, parse_lockfile};
pub use error::LcuError;
pub use http::LcuClient;
pub use lcu::Lcu;
pub use replay::{ReplayLcu, Write};
pub use reply::{Method, Reply};
pub use tls::{RIOT_ROOT_PEM, riot_root};
pub use ws::{LcuEvent, WsConfig, events};
pub use yielding::Yielding;
