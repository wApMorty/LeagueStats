//! Erreurs du moteur de draft.

use ls_db::DbError;

/// Erreur de lecture de la base par `ls-draft`.
#[derive(Debug, thiserror::Error)]
pub enum DraftError {
    /// Lecture d'un dépôt de `ls-db`.
    #[error("base : {0}")]
    Db(#[from] DbError),
}
