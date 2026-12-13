//! Constantes de réglage du workspace : toute valeur réglable vit ici, jamais en dur ailleurs.

pub mod analysis;
pub mod client;
pub mod coaching;
pub mod draft;
pub mod lcu;
pub mod winprob;

/// Nom du dossier de données de l'application dans le dossier de l'OS (`directories`).
pub const APP_NAME: &str = "LeagueStatsCoach";

/// Nom du fichier de la base `SQLite` dans le dossier de données.
pub const DB_FILENAME: &str = "leaguestats.db";

/// Variable d'environnement qui remplace le dossier de données (tests, Linux sans session).
pub const DATA_DIR_ENV: &str = "LSC_DATA_DIR";

/// Niveau de compression zstd des bruts JSON des parties (niveau par défaut de zstd).
pub const RAW_ZSTD_LEVEL: i32 = 3;

/// Fenêtre de patch Lolalytics en jours (`config.CURRENT_PATCH`, paramètre `patch=`).
pub const LOLALYTICS_WINDOW: &str = "14";

/// Tier de scrape par défaut (`config.LOLALYTICS_TIER`) ; `settings.scrape_tier` le remplace s'il existe.
pub const DEFAULT_SCRAPE_TIER: &str = "master_plus";

/// User-Agent de navigateur envoyé à Lolalytics (Chrome 131, preuve 2 de `SPIKE_LOLALYTICS.md`).
pub const SCRAPE_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

/// Nombre de pages scrapées en parallèle.
pub const SCRAPE_CONCURRENCY: usize = 4;

/// (`data_quality_config.BACKUP_RETENTION`) Référentiels remplacés gardés en archive, pour la
/// moyenne du générateur de pool.
pub const SCRAPE_ARCHIVES_KEPT: i64 = 3;

/// Pause en millisecondes avant chaque requête de scrape.
pub const SCRAPE_REQUEST_DELAY_MS: u64 = 250;

/// Délai maximal d'une requête de scrape, en secondes (`LANE_DISCOVERY_TIMEOUT`).
pub const SCRAPE_TIMEOUT_S: u64 = 20;

/// Nombre total d'essais par requête de scrape (`stop_after_attempt(3)`).
pub const SCRAPE_ATTEMPTS: u32 = 3;

/// Attente minimale entre deux essais, en secondes (`wait_exponential(min=2)`).
pub const SCRAPE_BACKOFF_MIN_S: u64 = 2;

/// Attente maximale entre deux essais, en secondes (`wait_exponential(max=10)`).
pub const SCRAPE_BACKOFF_MAX_S: u64 = 10;

/// Part minimale (en %) d'un poste dans les parties d'un champion pour qu'il soit scrapé
/// (`LANE_PICKRATE_THRESHOLD`, SPEC-09 E2).
pub const LANE_SHARE_THRESHOLD: f64 = 5.0;

/// Taux de pick minimal (en %) d'un matchup retenu (`analysis_config.MIN_PICKRATE`).
pub const MIN_PICKRATE: f64 = 0.5;

/// Nombre minimal de matchups pour que la base soit jugée complète (`data_quality_config`).
pub const MIN_TOTAL_MATCHUPS: usize = 20_000;

/// Nombre minimal de synergies pour que la base soit jugée complète (`data_quality_config`).
pub const MIN_TOTAL_SYNERGIES: usize = 15_000;

/// Nombre minimal de matchups par champion (`data_quality_config`).
pub const MIN_MATCHUPS_PER_CHAMPION: usize = 75;

/// Nombre minimal de synergies par champion (`data_quality_config`).
pub const MIN_SYNERGIES_PER_CHAMPION: usize = 50;

/// Part maximale (ratio) de champions incomplets tolérée (`data_quality_config`).
pub const MAX_INCOMPLETE_CHAMPIONS_RATIO: f64 = 0.05;

/// URL de base de `DDragon` (versions et données des champions).
pub const DDRAGON_BASE_URL: &str = "https://ddragon.leagueoflegends.com";

/// URL de base de Lolalytics (pages de build).
pub const LOLALYTICS_BASE_URL: &str = "https://lolalytics.com";

/// URL de l'API `mega` de Lolalytics (`ep=build-team`, coéquipiers par poste allié).
pub const LOLALYTICS_API_URL: &str = "https://a1.lolalytics.com/mega/";

/// Page d'un champion chez `OneTricks` (`ONETRICKS_BUILD_URL`) ; `{}` reçoit le nom normalisé par
/// `champion_name::normalize_for_onetricks`.
pub const ONETRICKS_BUILD_URL: &str = "https://www.onetricks.gg/champions/builds/{}";
