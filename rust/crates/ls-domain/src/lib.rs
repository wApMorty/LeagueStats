//! Types du domaine et constantes de réglage (`ls-domain::config`). Ne dépend d'aucun crate interne.

pub mod champion_name;
pub mod config;
pub mod ddragon;
pub mod lolalytics;
pub mod onetricks;
pub mod role;
pub mod view;

pub use role::{ChampionId, Role, UnknownRole};
