//! Mélange matchup/synergie d'un candidat (`draft/scoring.py`, `DraftScorer`).
//!
//! Le Live Coach n'en dépend plus depuis SPEC-12 (il évalue par `GameEvaluator` et la recherche) :
//! seuls le Team Builder et `ls_model::recommend::RecommendationEngine` s'en servent, par la
//! fermeture [`ls_model::recommend::FinalScore`].

use ls_domain::ChampionId;
use ls_domain::config::draft::DEFAULT_SYNERGY_WEIGHT;
use ls_model::matrix::PairTable;

/// Mélange le score de matchup et le score de synergie d'un candidat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DraftScorer {
    synergy_weight: f64,
}

impl Default for DraftScorer {
    fn default() -> Self {
        Self::new(DEFAULT_SYNERGY_WEIGHT)
    }
}

impl DraftScorer {
    /// Scorer de poids de synergie `synergy_weight` (0 : matchups seuls, 1 : synergies seules).
    #[must_use]
    pub fn new(synergy_weight: f64) -> Self {
        Self { synergy_weight }
    }

    /// Somme des `delta2` de synergie entre `champion` et ses alliés (`calculate_synergy_score_by_names`).
    ///
    /// `synergies` est la table des synergies du poste (`MatchupMatrix::synergy_pair_table`), à
    /// construire une fois par l'appelant. Une paire sans mesure ne compte pas ; sans allié, 0.
    #[must_use]
    pub fn synergy_score(
        &self,
        synergies: &PairTable,
        champion: ChampionId,
        allies: &[ChampionId],
    ) -> f64 {
        // Boucle `+=` du Python, pas `sum()` : pas de sommation compensée.
        allies
            .iter()
            .filter_map(|&ally| synergies.get(&(champion, ally)).map(|&(delta2, _)| delta2))
            .fold(0.0, |total, delta2| total + delta2)
    }

    /// Score final : `matchup · min(1, 2(1 − w)) + synergie · min(1, 2w)` (`final_score`). Le
    /// plafond à 1 garde exacts les trois cas figés : à `w = 0,5` les deux coefficients valent 1
    /// (somme), à 0 la synergie est ignorée, à 1 les matchups le sont.
    #[must_use]
    pub fn final_score(&self, matchup_score: f64, synergy_score: f64) -> f64 {
        let matchup_weight = (2.0 * (1.0 - self.synergy_weight)).min(1.0);
        let synergy_weight = (2.0 * self.synergy_weight).min(1.0);
        matchup_score * matchup_weight + synergy_score * synergy_weight
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn les_trois_cas_figes() {
        assert!((DraftScorer::default().final_score(3.0, 2.0) - 5.0).abs() < 1e-12);
        assert!((DraftScorer::new(0.0).final_score(3.0, 2.0) - 3.0).abs() < 1e-12);
        assert!((DraftScorer::new(1.0).final_score(3.0, 2.0) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn synergie_somme_les_paires_mesurees() {
        let table: PairTable = HashMap::from([
            ((ChampionId(1), ChampionId(2)), (1.5, 100)),
            ((ChampionId(1), ChampionId(3)), (-0.5, 100)),
        ]);
        let scorer = DraftScorer::default();
        let allies = [ChampionId(2), ChampionId(3), ChampionId(9)];
        assert!((scorer.synergy_score(&table, ChampionId(1), &allies) - 1.0).abs() < 1e-12);
        assert!(scorer.synergy_score(&table, ChampionId(1), &[]).abs() < 1e-12);
    }
}
