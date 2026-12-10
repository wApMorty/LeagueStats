//! Erreurs du scrape.

/// Erreur d'une requête de scrape ou de son décodage.
#[derive(Debug, thiserror::Error)]
pub enum ScrapeError {
    /// Échec réseau ou délai dépassé sur `url`.
    #[error("requête HTTP échouée sur {url} : {source}")]
    Http {
        /// URL de la requête.
        url: String,
        /// Erreur `reqwest` sous-jacente.
        #[source]
        source: reqwest::Error,
    },
    /// Statut HTTP non 2xx sur `url`.
    #[error("statut HTTP {status} sur {url}")]
    Status {
        /// URL de la requête.
        url: String,
        /// Code de statut reçu.
        status: u16,
    },
    /// Réponse reçue mais non décodable (JSON invalide, champ absent, valeur inattendue).
    #[error("décodage impossible : {0}")]
    Decode(String),
    /// Arrêt demandé par le drapeau `stop` : rien n'est écrit au référentiel.
    #[error("arrêt demandé")]
    Stopped,
    /// Erreur de la base (écriture du référentiel ou de `scrape_runs`).
    #[error(transparent)]
    Db(#[from] ls_db::DbError),
}
