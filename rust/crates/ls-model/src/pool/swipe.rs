//! Suggestions de pool à swiper (SPEC-49, `analysis/pool_swipe.py`) : la tâche 333 n'en porte que
//! [`expected_min`], lu par la règle D ; `PoolScorer`, `pool_score` et `swap_cards` arrivent avec
//! la tâche 334.

use std::cmp::Ordering;

use crate::stats::py_sum;

/// `E[min]` de `draws` tirages avec remise, sur des duels `(valeur, poids)` (`_expected_min`).
///
/// Les poids sont renormalisés ; sans poids, 0. Sur les duels triés, `P(min = v_i) = S_i^k −
/// S_(i+1)^k`, `S_i` étant la part de poids des duels à partir de `i` (`P(≥ v_i)`).
#[must_use]
pub fn expected_min(duels: &[(f64, f64)], draws: i32) -> f64 {
    let mut ordered = duels.to_vec();
    ordered.sort_by(|a, b| {
        a.0.partial_cmp(&b.0)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal))
    });
    let total = py_sum(ordered.iter().map(|&(_, weight)| weight));
    if total <= 0.0 {
        return 0.0;
    }
    let mut tails = vec![0.0_f64; ordered.len() + 1];
    for i in (0..ordered.len()).rev() {
        tails[i] = tails[i + 1] + ordered[i].1 / total;
    }
    let exponent = f64::from(draws);
    py_sum(
        ordered.iter().enumerate().map(|(i, &(value, _))| {
            value * (tails[i].powf(exponent) - tails[i + 1].powf(exponent))
        }),
    )
}
