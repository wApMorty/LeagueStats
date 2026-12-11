//! Moteur de draft : état, lecture de session, rôles, pool, scoring, recherche, recommandation,
//! conseil de ban et fin de draft ; loadout à venir.

pub mod bans;
pub mod calibration_notice;
pub mod error;
pub mod final_analysis;
pub mod outcome;
pub mod parse;
pub mod phases;
pub mod pool;
pub mod reality;
pub mod recommend;
pub mod roles;
pub mod scoring;
pub mod search;
pub mod state;

pub use error::DraftError;
