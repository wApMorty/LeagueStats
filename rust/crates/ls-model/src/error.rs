//! Erreurs du modèle.

use ls_db::DbError;

/// Erreur de chargement du modèle.
#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    /// Lecture de la base.
    #[error("base : {0}")]
    Db(#[from] DbError),
    /// Ligne de la base hors du domaine attendu (identifiant négatif, poste inconnu).
    #[error("ligne invalide : {0}")]
    InvalidRow(String),
}
