//! Modèle : analysis, winprob, coaching (SPEC-64). Calcul pur sur [`MatchupMatrix`] et des valeurs ;
//! la base n'est lue que par les dépôts de `ls-db`, dans les fonctions `load`/`read`.

pub mod aggregate;
pub mod bans;
pub mod blindability;
pub mod calibration;
pub mod champion_scores;
mod error;
pub mod exposure;
pub mod game_eval;
pub mod lane_restante;
pub mod lookahead;
pub mod mastery;
pub mod matrix;
pub mod pick_order;
pub mod pool;
pub mod recommend;
pub mod scoring;
pub mod shrink;
pub mod stats;
pub mod strategy;
pub mod team;
pub mod tier_list;
pub mod trio;

pub use error::ModelError;
pub use matrix::MatchupMatrix;

/// Pliage de casse pour départager les classements (`str.casefold` du Python). Les noms de
/// champions et de stratégies sont courts et presque ASCII : `to_lowercase` suffit, `ß` mis à part.
pub(crate) fn casefold(text: &str) -> String {
    text.to_lowercase().replace('ß', "ss")
}
