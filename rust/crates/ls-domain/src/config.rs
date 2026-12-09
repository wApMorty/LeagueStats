//! Constantes de réglage du workspace : toute valeur réglable vit ici, jamais en dur ailleurs.

/// Nom du dossier de données de l'application dans le dossier de l'OS (`directories`).
pub const APP_NAME: &str = "LeagueStatsCoach";

/// Nom du fichier de la base `SQLite` dans le dossier de données.
pub const DB_FILENAME: &str = "leaguestats.db";

/// Variable d'environnement qui remplace le dossier de données (tests, Linux sans session).
pub const DATA_DIR_ENV: &str = "LSC_DATA_DIR";

/// Niveau de compression zstd des bruts JSON des parties (niveau par défaut de zstd).
pub const RAW_ZSTD_LEVEL: i32 = 3;
