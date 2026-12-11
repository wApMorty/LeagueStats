//! Erreurs du moteur de draft.

use ls_db::DbError;
use ls_model::ModelError;

/// Erreur de lecture de la base par `ls-draft`.
#[derive(Debug, thiserror::Error)]
pub enum DraftError {
    /// Lecture d'un dépôt de `ls-db`.
    #[error("base : {0}")]
    Db(#[from] DbError),
    /// Chargement du modèle (matrice, K de shrink).
    #[error("modèle : {0}")]
    Model(#[from] ModelError),
}
