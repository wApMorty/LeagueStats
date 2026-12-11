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
