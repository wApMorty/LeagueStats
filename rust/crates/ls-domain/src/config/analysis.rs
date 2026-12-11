//! Réglages du modèle (`ls-model`) : `analysis_config` du Python, et les constantes de
//! `role_inference_config`, `pool_stats_config`, `synergy_config` et `draft_config` lues par le code
//! porté. Même nom, même valeur ; l'origine est rappelée en tête de chaque commentaire.
//!
//! `MIN_PICKRATE` (`analysis_config.MIN_PICKRATE`) vit à la racine de [`crate::config`], partagé
//! avec le scrape.

/// (`analysis_config.MIN_MATCHUP_GAMES`) Nombre minimal de parties d'un matchup fiable.
pub const MIN_MATCHUP_GAMES: i64 = 80;

/// (`analysis_config.ALL_LANES_KEY`) Périmètre « toutes lanes » de `champion_scores`, distinct des
/// cinq postes.
pub const ALL_LANES_KEY: &str = "all";

/// (`analysis_config.CONFIDENCE_K`) Demi-poids de `confidence(games)` : un matchup à `CONFIDENCE_K`
/// parties pèse la moitié d'un matchup infiniment observé. Depuis SPEC-13, repli seulement : le K
/// réel est mesuré à chaque scrape (`shrink`) et stocké dans `derived_values`.
pub const CONFIDENCE_K: f64 = 500.0;

/// (`analysis_config.LOGIT_PER_WINRATE_POINT`) Pente du logit autour de p = 0,5 : un point de
/// winrate vaut ~0,04 en log-odds (d(logit)/dp = 4 à p = 0,5).
pub const LOGIT_PER_WINRATE_POINT: f64 = 0.04;

/// (`aggregation.MAX_PERCENT`) Borne des pourcentages agrégés : la somme des pickrates par lane
/// reste loin dessous (46,7 au plus mesuré), on borne par sécurité.
pub const MAX_PERCENT: f64 = 100.0;

/// (`synergy_config.MIN_SYNERGY_PICKRATE`) Taux de pick minimal (en %) d'une synergie retenue.
pub const MIN_SYNERGY_PICKRATE: f64 = 0.5;

/// (`synergy_config.MIN_SYNERGY_GAMES`) Nombre minimal de parties d'une synergie fiable.
pub const MIN_SYNERGY_GAMES: i64 = 200;

/// (`analysis_config.SHRINK_K_MIN`) Borne basse du K de shrink mesuré : un scrape dégénéré ne rend
/// pas le modèle crédule.
pub const SHRINK_K_MIN: f64 = 100.0;

/// (`analysis_config.SHRINK_K_MAX`) Borne haute du K de shrink mesuré : un scrape dégénéré ne
/// annule pas le modèle.
pub const SHRINK_K_MAX: f64 = 50_000.0;

/// (`analysis_config.SHRINK_MAX_SIGNAL_VARIANCE`) Borne haute de la bissection du MLE de la variance
/// du signal, en points de winrate².
pub const SHRINK_MAX_SIGNAL_VARIANCE: f64 = 100.0;

/// (`analysis_config.K_MATCHUP`) Poids du delta2 des matchups dans le logit de draft (en points de
/// victoire par point de winrate).
pub const K_MATCHUP: f64 = 0.68;

/// (`analysis_config.K_SYNERGY`) Poids du delta2 des synergies dans le logit de draft.
pub const K_SYNERGY: f64 = 1.49;

/// (`analysis_config.DECENT_MATCHUP_THRESHOLD`) Seuil de delta2 d'un matchup « correct ».
pub const DECENT_MATCHUP_THRESHOLD: f64 = 0.0;

/// (`analysis_config.GOOD_MATCHUP_THRESHOLD`) Seuil de delta2 d'un bon matchup.
pub const GOOD_MATCHUP_THRESHOLD: f64 = 1.0;

/// (`analysis_config.EXCELLENT_MATCHUP_THRESHOLD`) Seuil de delta2 d'un matchup excellent.
pub const EXCELLENT_MATCHUP_THRESHOLD: f64 = 2.5;

/// (`analysis_config.LOOKAHEAD_TOP_K`) Nombre des pires delta2 plausibles moyennés par le terme de
/// risque.
pub const LOOKAHEAD_TOP_K: usize = 3;

/// (`analysis_config.LOOKAHEAD_WEIGHT`) Poids du terme de risque dans la moyenne pondérée.
pub const LOOKAHEAD_WEIGHT: f64 = 1.0;

/// (`analysis_config.MIN_ROWS_FOR_CALIBRATION`) Nombre de prédictions labellisées à partir duquel le
/// garde-fou de `lane_restante` s'ouvre.
pub const MIN_ROWS_FOR_CALIBRATION: i64 = 30;

/// (`role_inference_config.EPSILON`) Plancher de plausibilité d'un poste jamais joué.
pub const EPSILON: f64 = 0.5;

/// (`role_inference_config.SAME_LANE_WEIGHT`) Poids de l'ennemi qui partage notre lane.
pub const SAME_LANE_WEIGHT: f64 = 2.0;

/// (`role_inference_config.OTHER_LANE_WEIGHT`) Poids des autres ennemis.
pub const OTHER_LANE_WEIGHT: f64 = 1.0;

/// (`synergy_config.SYNERGIES_ENABLED`) Interrupteur global des synergies.
pub const SYNERGIES_ENABLED: bool = true;

/// (`synergy_config.USE_WEIGHTED_AVERAGE`) Moyenne des synergies pondérée par le pickrate et la
/// confiance (sinon moyenne simple).
pub const USE_WEIGHTED_AVERAGE: bool = true;
