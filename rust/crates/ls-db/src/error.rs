//! Erreurs de la base.

/// Erreur d'ouverture, de migration ou d'accès à la base.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// Erreur `sqlx` (connexion, requête).
    #[error("base : {0}")]
    Sqlx(#[from] sqlx::Error),
    /// Échec d'une migration.
    #[error("migration : {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    /// Erreur d'entrée-sortie (création du dossier de données).
    #[error("entrée-sortie : {0}")]
    Io(#[from] std::io::Error),
    /// Aucun dossier de données trouvé pour l'utilisateur courant.
    #[error("dossier de données introuvable (poser {var})", var = ls_domain::config::DATA_DIR_ENV)]
    NoDataDir,
    /// JSON stocké illisible (valeur dérivée).
    #[error("json : {0}")]
    Json(#[from] serde_json::Error),
    /// `crawl.db` au format du Python : à importer par `import-legacy --crawl`.
    #[error("{} est un crawl.db du Python : l'importer d'abord (import-legacy --crawl)", .0.display())]
    PythonCrawl(std::path::PathBuf),
    /// Échec de compression ou de décompression zstd d'un brut.
    #[error("zstd : {0}")]
    Zstd(#[source] std::io::Error),
}
