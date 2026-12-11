//! Réglages du moteur de draft (`draft_config` du Python, `src/config_constants.py`) lus par le code
//! porté. Même nom, même valeur ; l'origine est rappelée en tête de chaque commentaire.
//!
//! Les constantes de `role_inference_config` (`EPSILON`…) restent dans [`super::analysis`].

/// (`phases.py`, `is_draft_complete`) Picks verrouillés qui terminent la draft : 5 par équipe.
pub const DRAFT_PICKS_TOTAL: usize = 10;

/// (`phases.py`, `is_ban_phase`) Bans de la draft standard, 5 par équipe : au-delà, la phase de bans
/// est finie.
pub const DRAFT_BANS_TOTAL: usize = 10;

/// (`draft_config.MIN_CHAMPION_GAMES`) Sous ce total de parties (tous les matchups d'un candidat),
/// l'échantillon est trop mince pour classer : le champion est écarté et affiché à part.
pub const MIN_CHAMPION_GAMES: i64 = 200;

/// (`draft_config.SEARCH_TOP_N`) Candidats de la réponse du vis-à-vis non vu : les N champions les
/// plus joués de la lane (SPEC-48 §1.3).
pub const SEARCH_TOP_N: usize = 8;

/// (`draft_config.DEFAULT_SYNERGY_WEIGHT`) Mélange matchup/synergie du `DraftScorer` : 0 = matchups
/// seuls, 1 = synergies seules.
pub const DEFAULT_SYNERGY_WEIGHT: f64 = 0.5;

/// (SPEC-65 §2, critère 5) Plafond du 90e centile de `recommend`, en ms, sur le corpus de la sonde
/// `draft_recommend` : le bench `ls-draft/tests/bench.rs` échoue au-delà.
pub const DRAFT_RECOMMEND_P90_MS: f64 = 200.0;

/// (`ban_advice._PRECALCULATED_LIMIT`) Bans lus dans le cache `pool_bans` avant filtrage des
/// indisponibles : assez pour qu'il en reste 3 même après les bans alliés et ennemis.
pub const PRECALCULATED_BANS_LIMIT: usize = 15;

/// (`draft_config.GRIMOIRE_BAN_ROWS`) Menaces lues pour annoter le grimoire : un gain par champion
/// menaçant, au-delà des bans affichés.
pub const GRIMOIRE_BAN_ROWS: usize = 250;
