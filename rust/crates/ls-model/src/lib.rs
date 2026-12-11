//! Modèle : analysis, winprob, coaching (SPEC-64). Calcul pur sur [`MatchupMatrix`] et des valeurs ;
//! la base n'est lue que par les dépôts de `ls-db`, dans les fonctions `load`/`read`.

pub mod aggregate;
pub mod calibration;
pub mod champion_scores;
mod error;
pub mod lane_restante;
pub mod lookahead;
pub mod matrix;
pub mod scoring;
pub mod shrink;
pub mod stats;

pub use error::ModelError;
pub use matrix::MatchupMatrix;
