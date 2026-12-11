//! Modèle : analysis, winprob, coaching (SPEC-64). Calcul pur sur [`MatchupMatrix`] et des valeurs ;
//! la base n'est lue que par les dépôts de `ls-db`, dans les fonctions `load`/`read`.

pub mod aggregate;
mod error;
pub mod matrix;
pub mod stats;

pub use error::ModelError;
pub use matrix::MatchupMatrix;
