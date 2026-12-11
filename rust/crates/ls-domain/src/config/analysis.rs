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
