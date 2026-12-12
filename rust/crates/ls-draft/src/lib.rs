//! Moteur de draft : état, lecture de session, rôles, pool, scoring, recherche, recommandation,
//! conseil de ban, fin de draft, conseils de place et d'échange, duel, instantané et loadout.

pub mod bans;
pub mod blind_pick;
pub mod calibration_notice;
pub mod duel;
pub mod error;
pub mod final_analysis;
pub mod loadout;
pub mod outcome;
pub mod parse;
pub mod phases;
pub mod pick_advice;
pub mod pool;
pub mod reality;
pub mod recommend;
pub mod roles;
pub mod scoring;
pub mod search;
pub mod snapshot;
pub mod state;
pub mod swap_advice;

pub use error::DraftError;
