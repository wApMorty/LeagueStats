//! Réglages de la win chance (`winprob_config` du Python, `src/config_winprob.py`) lus par le code
//! porté. Même nom, même valeur ; l'origine est rappelée en tête de chaque commentaire.

/// (`WinProbConfig.BARON_BUFF_S`) Durée du buff de Nashor, en secondes (état de partie, `state.py`).
pub const BARON_BUFF_S: f64 = 180.0;

/// (`WinProbConfig.ELDER_BUFF_S`) Durée du buff du dragon Ancien, en secondes.
pub const ELDER_BUFF_S: f64 = 150.0;

/// (`WinProbConfig.SOUL_DRAGONS`) L'âme se gagne au 4e dragon.
pub const SOUL_DRAGONS: i64 = 4;

/// (`WinProbConfig.RESPAWN_BASE_S`) Temps de réapparition de base par niveau (1 à 18), en
/// secondes (wiki League of Legends, approximation).
pub const RESPAWN_BASE_S: [f64; 18] = [
    10.0, 10.0, 12.0, 12.0, 14.0, 16.0, 20.0, 25.0, 28.0, 32.5, 35.0, 37.5, 40.0, 42.5, 45.0, 47.5,
    50.0, 52.5,
];

/// (`WinProbConfig.WINPROB_PRESENCE_RADIUS`) Impact (§5) : un coéquipier à cette distance (unités
/// de carte, sur 15 000) d'un objectif, à l'image la plus proche (à la minute près), est compté
/// présent.
pub const WINPROB_PRESENCE_RADIUS: f64 = 2500.0;

/// (`WinProbConfig.WINPROB_IMPACT_CONVENTION`) Version de la façon d'attribuer l'impact aux
/// joueurs (SPEC-22), rangée dans `model_version` sous la forme `wp-xxxxxxxx+c3` : une partie
/// rangée sous une autre est recalculée par le rattrapage. 1 : événements seuls ; 2 : objectifs
/// perdus, niveaux et récupération après mort ; 3 : modèle à draft, impacts à draft nulle
/// (SPEC-47).
pub const WINPROB_IMPACT_CONVENTION: i64 = 3;

/// (`WinProbConfig.WINPROB_EVAL_AFTER_MIN`) Critères d'acceptation (SPEC-20 §11.2), mesurés sur les
/// images après N minutes.
pub const WINPROB_EVAL_AFTER_MIN: f64 = 10.0;

/// (`WinProbConfig.WINPROB_BRIER_MAX`) Brier maximal d'un modèle accepté.
pub const WINPROB_BRIER_MAX: f64 = 0.20;

/// (`WinProbConfig.WINPROB_GAP_MAX`) Écart de calibration maximal par décile d'un modèle accepté.
pub const WINPROB_GAP_MAX: f64 = 0.05;

/// (`WinProbConfig.CRAWL_DB_FILENAME`) Nom de la base du crawl dans le dossier de données.
pub const CRAWL_DB_FILENAME: &str = "crawl.db";

/// Parties lues d'un coup dans `crawl.db` (import et parcours) : une partie pèse des dizaines de Ko
/// décompressée, le parcours ne garde qu'un lot en mémoire.
pub const CRAWL_READ_BATCH: i64 = 200;

/// (`WinProbConfig.WINPROB_VALIDATION_FRACTION`) Part des parties les plus récentes mise de côté
/// pour la validation (découpage par partie, jamais par image).
pub const WINPROB_VALIDATION_FRACTION: f64 = 0.2;

/// (`WinProbConfig.WINPROB_MAX_ROWS`) Images tirées au hasard, au plus, pour l'entraînement et la
/// validation.
pub const WINPROB_MAX_ROWS: usize = 300_000;

/// (`WinProbConfig.WINPROB_L2`) Régularisation L2 (par rapport à la perte moyenne), légère, sur
/// les variables centrées-réduites (poids, hors biais).
pub const WINPROB_L2: f64 = 1e-4;

/// (`WinProbConfig.WINPROB_HESSIAN_ROWS`) Images au plus pour la hessienne de Newton (le
/// gradient prend toutes les images).
pub const WINPROB_HESSIAN_ROWS: usize = 20_000;

/// (`WinProbConfig.WINPROB_ITERATIONS`) Itérations de Newton au plus.
pub const WINPROB_ITERATIONS: usize = 15;

/// (`model.fit`, codé en dur dans `model.py:143`) Pas de Newton sous lequel l'ajustement s'arrête
/// (écart absolu maximal d'un poids).
pub const WINPROB_NEWTON_STEP_TOLERANCE: f64 = 1e-4;

/// (`train.cross_validate`, codé en dur dans `train.py:95`) Blocs contigus de la validation croisée.
pub const WINPROB_CV_FOLDS: usize = 5;

/// (`train.games`, codé en dur dans `train.py:62`) Images par partie, pour estimer la part
/// d'images gardée sous `WINPROB_MAX_ROWS`.
pub const WINPROB_FRAMES_PER_GAME: usize = 28;

/// (`train.games`, codé en dur dans `train.py:68`) Durée minimale d'une partie entraînée, en
/// secondes : en deçà, c'est un remake.
pub const WINPROB_MIN_GAME_DURATION_S: f64 = 300.0;

/// (`train.games`, paramètre `seed` de `train.py:50`) Graine du tirage des images.
pub const WINPROB_TRAIN_SEED: u64 = 0;

/// (`WinProbConfig.CRAWL_REQUEST_INTERVAL_S`) Pause entre deux requêtes de la collecte (~2 par seconde).
pub const CRAWL_REQUEST_INTERVAL_S: f64 = 0.5;

/// (`WinProbConfig.CRAWL_COVER_MAX_AGE_DAYS`) Les joueurs d'une partie lue ne sont visités pour leur
/// historique que si elle est plus récente : au-delà, ils en ont rejoué plus de 20 (2026-10-15).
pub const CRAWL_COVER_MAX_AGE_DAYS: f64 = 2.0;

/// (`WinProbConfig.CRAWL_BACKOFF_S`) Pause de la collecte après un 429.
pub const CRAWL_BACKOFF_S: f64 = 900.0;

/// (`WinProbConfig.CRAWL_MAX_DEPTH`) 1 : joueurs de mes parties ; 2 : leurs adversaires. Au-delà, on
/// s'éloigne de mon niveau.
pub const CRAWL_MAX_DEPTH: i64 = 2;

/// (`WinProbConfig.CRAWL_SEED_GAMES`) Dernières parties capturées dont les joueurs alimentent la file.
pub const CRAWL_SEED_GAMES: i64 = 20;

/// (`WinProbConfig.CRAWL_MAX_AGE_DAYS`) Âge maximal d'une partie collectée.
pub const CRAWL_MAX_AGE_DAYS: i64 = 42;

/// (`WinProbConfig.WINPROB_PATCH_WINDOW`) Patchs conservés à la purge, complétés par les précédents
/// tant qu'ils comptent moins de [`WINPROB_MIN_PATCH_GAMES`] parties.
pub const WINPROB_PATCH_WINDOW: usize = 1;

/// (`WinProbConfig.WINPROB_MIN_PATCH_GAMES`) Parties à garder avant d'abandonner un patch ancien.
pub const WINPROB_MIN_PATCH_GAMES: i64 = 5000;

/// (`WinProbConfig.CRAWL_MAX_GAMES`) Plafond de parties lues (~16 Ko chacune).
pub const CRAWL_MAX_GAMES: i64 = 100_000;

/// (`WinProbConfig.CRAWL_PURGE_EVERY`) Parties lues entre deux purges.
pub const CRAWL_PURGE_EVERY: u32 = 500;

/// (`WinProbConfig.SCOUT_WORKERS`) Requêtes simultanées de l'éclaireur pendant le chargement.
pub const SCOUT_WORKERS: usize = 4;

/// (`WinProbConfig.SCOUT_IN_GAME_WORKERS`) Requêtes simultanées de l'éclaireur une fois en jeu.
pub const SCOUT_IN_GAME_WORKERS: usize = 2;

/// (`WinProbConfig.SCOUT_HISTORY_WORKERS`) Historiques lus à la fois : le client les sert un par un.
pub const SCOUT_HISTORY_WORKERS: usize = 1;

/// (`WinProbConfig.SCOUT_LIVE_POLL_S`) Lecture de la Live Client API, jusqu'à la fin du chargement.
pub const SCOUT_LIVE_POLL_S: f64 = 1.0;

/// (`WinProbConfig.SCOUT_WINDOWS`) Fenêtres de la forme ; la plus grande borne les parties lues.
pub const SCOUT_WINDOWS: [usize; 3] = [5, 10, 20];

/// (`WinProbConfig.OVERLAY_TREND_S`) Fenêtre de la variation de win chance affichée.
pub const OVERLAY_TREND_S: f64 = 60.0;
