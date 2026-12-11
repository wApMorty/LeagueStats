//! Arbre de décision du pool (SPEC-54, `analysis/pool_tree.py`), lu dans la règle D depuis
//! SPEC-55.
//!
//! Types de l'arbre et classement d'une table : [`TreeChoice`] (un champion et sa valeur en points
//! de winrate), [`PoolTree`] (table blind et une table par adversaire) et [`ranked`]. Les tables
//! sont remplies par `exposure::exposure_tree`. Aucune I/O, aucun calcul de score ici.

use std::cmp::Ordering;

use ls_domain::{ChampionId, Role};

use crate::casefold;
use crate::matrix::MatchupMatrix;

/// Un champion du pool et sa valeur : score D du champion, en points de winrate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeChoice {
    /// Champion du pool.
    pub champion: ChampionId,
    /// Valeur en points de winrate.
    pub value: f64,
}

/// Une table par adversaire : `(adversaire, popularité, pool trié par valeur décroissante)`.
pub type Counter = (ChampionId, f64, Vec<TreeChoice>);

/// Tables du pool sur un poste : blind, et une table par adversaire.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolTree {
    /// Poste de l'arbre.
    pub lane: Option<Role>,
    /// Tout le pool, blind décroissant.
    pub blind: Vec<TreeChoice>,
    /// Une table par adversaire, par popularité décroissante.
    pub counters: Vec<Counter>,
}

/// Valeur décroissante, égalité : nom sans casse (`_ranked`).
#[must_use]
pub fn ranked(matrix: &MatchupMatrix, choices: &[TreeChoice]) -> Vec<TreeChoice> {
    let mut out = choices.to_vec();
    out.sort_by(|a, b| {
        (-a.value)
            .partial_cmp(&-b.value)
            .unwrap_or(Ordering::Equal)
            .then_with(|| sort_name(matrix, a.champion).cmp(&sort_name(matrix, b.champion)))
    });
    out
}

/// Nom sans casse d'un champion, clé de départage des classements.
pub(crate) fn sort_name(matrix: &MatchupMatrix, champion: ChampionId) -> String {
    casefold(matrix.name(champion).unwrap_or_default())
}
