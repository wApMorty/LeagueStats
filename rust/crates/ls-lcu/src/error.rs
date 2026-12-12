//! Erreurs de construction du client et de lecture d'un enregistrement.
//!
//! Les requêtes elles-mêmes n'échouent jamais : elles rendent une [`Reply`](crate::Reply).
//! Aucun message ne porte le mot de passe du client.

/// Erreur de `ls-lcu`.
#[derive(Debug, thiserror::Error)]
pub enum LcuError {
    /// La racine Riot embarquée n'est pas lisible.
    #[error("racine Riot illisible : {0}")]
    Root(#[source] reqwest::Error),
    /// Le client HTTP n'a pas pu être construit.
    #[error("client HTTP non construit : {0}")]
    Build(#[source] reqwest::Error),
    /// La configuration TLS du `WebSocket` n'a pas pu être construite (racine Riot refusée par rustls).
    #[error("configuration TLS non construite : {0}")]
    Tls(String),
    /// L'enregistrement n'est pas lisible.
    #[error("enregistrement {path} illisible : {reason}")]
    Replay {
        /// Fichier de l'enregistrement (ou `(texte)` pour un texte donné en mémoire).
        path: String,
        /// Ce qui ne va pas, avec le numéro de ligne s'il y en a un.
        reason: String,
    },
}
