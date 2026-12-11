//! Réglages du moteur de draft (`draft_config` du Python, `src/config_constants.py`) lus par le code
//! porté. Même nom, même valeur ; l'origine est rappelée en tête de chaque commentaire.
//!
//! Les constantes de `role_inference_config` (`EPSILON`…) restent dans [`super::analysis`].

/// (`phases.py`, `is_draft_complete`) Picks verrouillés qui terminent la draft : 5 par équipe.
pub const DRAFT_PICKS_TOTAL: usize = 10;

/// (`phases.py`, `is_ban_phase`) Bans de la draft standard, 5 par équipe : au-delà, la phase de bans
/// est finie.
pub const DRAFT_BANS_TOTAL: usize = 10;
