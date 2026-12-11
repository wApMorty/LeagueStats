//! Recherche de trios d'un pool (SPEC-18 §4, `analysis/trio_*.py`) : tous les trios évalués comme
//! des unités ([`holistic`]), blind pick et duo de contre-picks ([`counterpick`]), et analyse
//! tactique du trio retenu ([`tactics`]).
//!
//! Les fonctions Python qui imprimaient rendent ici des structs (décision 6 du plan) ; la
//! validation des champions du pool (`validate_pool`) reste à l'appelant, qui la passe en
//! fermeture comme dans le Python.

pub mod counterpick;
pub mod holistic;
pub mod tactics;

/// Erreur de recherche de trio : les `ValueError` du Python, même message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TrioError {
    /// Pool de moins de trois champions.
    #[error("Champion pool must contain at least 3 champions")]
    PoolTooSmall,
    /// Moins de trois champions avec des données.
    #[error("Insufficient data: only {0}/3 champions viable")]
    TooFewViable(usize),
    /// Moins de deux champions pour former un duo.
    #[error("Need at least 2 champions in pool, got {0}")]
    DuoPoolTooSmall(usize),
    /// Moins de deux champions restants après le blind.
    #[error("Insufficient remaining champions for duo: only {0} available")]
    TooFewRemaining(usize),
    /// Champion fixé sans données.
    #[error("Fixed champion '{0}' has insufficient data in database")]
    FixedWithoutData(String),
    /// Moins de deux compagnons possibles à côté du champion fixé.
    #[error("Champion pool must contain at least 2 champions besides the fixed one")]
    CompanionPoolTooSmall,
    /// Moins de deux compagnons avec des données.
    #[error("Insufficient companion data: only {0}/2 champions viable")]
    TooFewCompanions(usize),
}

/// Validation du pool : rend les champions viables (`validate_pool`, rapport non porté).
pub type ValidatePool<'a> = &'a dyn Fn(&[ls_domain::ChampionId]) -> Vec<ls_domain::ChampionId>;
