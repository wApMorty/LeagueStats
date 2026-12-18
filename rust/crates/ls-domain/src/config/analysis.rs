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
pub const DEFAULT_K_MATCHUP: f64 = 0.68;

/// (`analysis_config.K_SYNERGY`) Poids du delta2 des synergies dans le logit de draft.
pub const DEFAULT_K_SYNERGY: f64 = 1.49;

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

/// (`analysis_config.K_INTRINSIC`) Poids de la force intrinsèque d'un champion (SPEC-43) dans le
/// logit de draft.
pub const DEFAULT_K_INTRINSIC: f64 = 0.83;

/// (`analysis_config.BLINDABILITY_MAIN_SHARE`) Part des parties d'un champion sur un poste pour
/// l'y ranger (poste principal).
pub const BLINDABILITY_MAIN_SHARE: f64 = 0.5;

/// (`analysis_config.BLINDABILITY_MIN_GAMES`) Somme des `games` des matchups d'un champion sur un
/// poste en dessous de laquelle le couple (champion, poste) n'entre pas dans les tirages.
pub const BLINDABILITY_MIN_GAMES: i64 = 15_000;

/// (`analysis_config.MASTERY_QUEUE_IDS`) Files de jeu dont les parties comptent pour la maîtrise
/// personnelle (`SoloQ` seule).
pub const MASTERY_QUEUE_IDS: &[i64] = &[420];

/// (`analysis_config.MASTERY_LOGIT_PER_POINT`) Log-odds d'un point d'impact ΔP rétréci ; va avec
/// [`MASTERY_K`].
pub const MASTERY_LOGIT_PER_POINT: f64 = 0.0717;

/// (`analysis_config.MASTERY_K`) Rétrécissement de la population pour la maîtrise personnelle.
pub const MASTERY_K: f64 = 42.4;

/// (`pool_stats_config.POOL_SWIPE_MIN_POPULARITY`) Part minimale des parties d'une lane pour qu'un
/// champion compte parmi ses adversaires.
pub const POOL_SWIPE_MIN_POPULARITY: f64 = 0.01;

/// (`pool_stats_config.POOL_BLIND_DRAWS`) Tirages du blind : le pire duel sur 7 adversaires tirés
/// selon la popularité.
pub const POOL_BLIND_DRAWS: i32 = 7;

/// (`draft_config.STRATEGY_DEFAULT`) Stratégie active quand aucune n'est choisie, et repli d'une
/// stratégie inconnue.
pub const STRATEGY_DEFAULT: &str = "Arbre";

/// (`draft_config.STRATEGY_WEIGHT_MAX`) Poids maximal d'un terme de stratégie.
pub const STRATEGY_WEIGHT_MAX: f64 = 3.0;

/// (`draft_config.STRATEGY_NAME_MAX`) Longueur maximale d'un nom de stratégie, en caractères.
pub const STRATEGY_NAME_MAX: usize = 14;

/// (`draft_config.STRATEGY_WEIGHT_STEP`) Pas des curseurs de poids de l'écran Stratégies.
pub const STRATEGY_WEIGHT_STEP: f64 = 0.25;

/// (`draft_config.STRATEGY_MAX_COUNT`) Nombre maximal de stratégies, système comprises.
pub const STRATEGY_MAX_COUNT: usize = 6;

/// (`pool_stats_config.POOL_SWIPE_NOISE_PT`) Bruit entre deux scrapes sur la valeur d'un trio, en
/// points de winrate : un gain sous ce seuil est signalé comme indiscernable du bruit.
pub const POOL_SWIPE_NOISE_PT: f64 = 0.2;

/// (`pool_stats_config.POOL_SWIPE_DUELS_SHOWN`) Duels affichés par carte de swipe, dans chaque sens
/// (gagnés, perdus).
pub const POOL_SWIPE_DUELS_SHOWN: usize = 3;

/// (`pool_stats_config.POOL_SWIPE_DRAG_PX`) Glisser minimal, en pixels, qui vaut « prendre » ou « passer ».
pub const POOL_SWIPE_DRAG_PX: u32 = 80;

/// (`pool_stats_config.POOL_GEN_DEFAULT_SIZE`) Taille de pool proposée par défaut au générateur.
pub const POOL_GEN_DEFAULT_SIZE: usize = 5;

/// (`pool_stats_config.POOL_GEN_MIN_SIZE`) Plus petite taille de pool que le générateur propose.
pub const POOL_GEN_MIN_SIZE: usize = 3;

/// (`pool_stats_config.POOL_GEN_MAX_SIZE`) Plus grande taille de pool que le générateur propose.
pub const POOL_GEN_MAX_SIZE: usize = 6;

/// (`pool_stats_config.POOL_GEN_CACHE_MAX`) Résultats du générateur gardés en mémoire ; au-delà, le
/// cache est vidé.
pub const POOL_GEN_CACHE_MAX: usize = 32;

/// (`analysis_config.MIN_GAMES_COMPETITIVE`) Parties minimales d'un champion pour être recommandé.
pub const MIN_GAMES_COMPETITIVE: i64 = 4000;

/// (`analysis_config.TIER_THRESHOLDS`) Seuil de score (échelle 0-100) de chaque tier, du plus haut
/// au plus bas.
pub const TIER_THRESHOLDS: [(&str, f64); 4] = [("S", 75.0), ("A", 50.0), ("B", 25.0), ("C", 0.0)];

/// (`analysis_config.BACKTEST_QUEUE_IDS`) Files de la draft classée : `SoloQ` (420) et Flex (440).
/// `winprob::draft` ne donne un a priori de draft qu'à ces files.
pub const BACKTEST_QUEUE_IDS: &[i64] = &[420, 440];

/// (`game_plan_config.LANE_INDEX_SHRINK_K`) Rétrécissement de la mesure des indices par poste
/// (SPEC-58 §1) : effet = somme / (n + K).
pub const LANE_INDEX_SHRINK_K: i64 = 30;

/// (`game_plan_config.LANE_INDEX_MIN_GAIN`) Validé (@pj35, 2026-11-15) : gain de MSE hors
/// échantillon minimal pour afficher un indice.
pub const LANE_INDEX_MIN_GAIN: f64 = 0.01;

/// (`game_plan_config.LANE_INDEX_MIN_FRAMES`) Image 6 requise pour compter les kills avant 6:00
/// (7 images, de 0 à 6).
pub const LANE_INDEX_MIN_FRAMES: usize = 7;

/// (`game_plan_config.LANE_INDEX_LABELS`) Libellés affichés pour chaque indice, par clé de métrique.
pub const LANE_INDEX_LABELS: [(&str, &str); 3] = [
    ("cs_5", "CS à 5 min"),
    ("kills_6", "Kills en lane avant 6 min"),
    ("xp_3", "XP à 3 min"),
];
