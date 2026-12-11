//! Recherche de trio globale (`analysis/trio_holistic.py`) : tous les trios du pool évalués comme
//! des unités.
//!
//! Différence avec [`counterpick`](super::counterpick) (options 1 et 2 du Team Builder), qui fixe
//! d'abord le blind puis cherche le duo : ici aucun champion n'est fixé, et le classement liste
//! plusieurs trios pour laisser le choix. Critère de SPEC-18 §4 : la valeur de contre-pick du trio,
//! son blind étant son champion le plus fort.

use ls_domain::ChampionId;

use super::{TrioError, ValidatePool};
use crate::pool::value::PoolEvaluator;

/// Un trio classé : blind en tête, puis les deux contre-picks.
#[derive(Debug, Clone, PartialEq)]
pub struct HolisticTrio {
    /// Blind, puis contre-picks dans l'ordre du pool.
    pub trio: [ChampionId; 3],
    /// Gain en contre-pick, en points de winrate.
    pub total_score: f64,
    /// Part des parties couvertes.
    pub coverage: f64,
    /// Force du blind, en points.
    pub blind_strength: f64,
}

/// Les `num_results` meilleurs trios du pool, meilleur d'abord (`HolisticTrioFinder.find`).
/// Égalité de score : l'ordre des combinaisons du pool (tri stable, comme le Python).
///
/// # Errors
///
/// Pool de moins de trois champions, ou moins de trois viables après `validate_pool`.
pub fn find(
    evaluator: &PoolEvaluator<'_>,
    champion_pool: &[ChampionId],
    num_results: usize,
    validate_pool: Option<ValidatePool<'_>>,
) -> Result<Vec<HolisticTrio>, TrioError> {
    if champion_pool.len() < 3 {
        return Err(TrioError::PoolTooSmall);
    }
    let viable = validate_pool.map_or_else(|| champion_pool.to_vec(), |v| v(champion_pool));
    if viable.len() < 3 {
        return Err(TrioError::TooFewViable(viable.len()));
    }
    let strength = |c: ChampionId| evaluator.strength.get(&c).copied().unwrap_or(0.0);
    let mut results = Vec::new();
    for i in 0..viable.len() {
        for j in i + 1..viable.len() {
            for k in j + 1..viable.len() {
                let trio = [viable[i], viable[j], viable[k]];
                // Premier maximum rencontré ; les deux autres gardent leur ordre.
                let at = (1..3).fold(0, |best, n| {
                    if strength(trio[n]) > strength(trio[best]) {
                        n
                    } else {
                        best
                    }
                });
                let others: Vec<ChampionId> =
                    (0..3).filter(|&n| n != at).map(|n| trio[n]).collect();
                let blind = trio[at];
                results.push(HolisticTrio {
                    trio: [blind, others[0], others[1]],
                    total_score: evaluator.counter_value(&trio, None),
                    coverage: evaluator.coverage(&trio),
                    blind_strength: strength(blind),
                });
            }
        }
    }
    results.sort_by(|a, b| {
        b.total_score
            .partial_cmp(&a.total_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    results.truncate(num_results);
    Ok(results)
}
