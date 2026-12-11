//! Moteur de draft : état, lecture de session, rôles, pool ; recommandations et loadout à venir.

pub mod error;
pub mod parse;
pub mod phases;
pub mod pool;
pub mod roles;
pub mod state;

pub use error::DraftError;
