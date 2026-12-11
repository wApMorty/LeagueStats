//! SPEC-11 (étage b, « 1 ply glouton ») : terme de risque face à la meilleure réponse ennemie
//! plausible (`analysis/one_ply_lookahead.py`).
//!
//! Terme additionnel, jamais une resimulation : la moyenne des `top_k` pires delta2 plausibles ne
//! peut qu'abaisser ou laisser inchangée la contribution des slots inconnus.

use std::cmp::Ordering;

use ls_domain::config::analysis::LOOKAHEAD_WEIGHT;

use crate::aggregate::PairStats;
use crate::scoring::filter_valid_matchups;
use crate::stats::py_sum;

/// `(delta2, poids)` du terme de risque à ajouter à la contribution des slots inconnus
/// (`worst_case_term`). Moyenne des `top_k` pires delta2 parmi les matchups plausibles, poids fixe
/// `LOOKAHEAD_WEIGHT`. `(0.0, 0.0)` si aucun candidat plausible (ou `top_k` nul) : rien à ajouter.
#[must_use]
pub fn worst_case_term(available: &[PairStats], top_k: usize) -> (f64, f64) {
    let mut valid = filter_valid_matchups(available);
    if valid.is_empty() {
        return (0.0, 0.0);
    }
    // Tri stable par delta2 croissant : à égalité, l'ordre d'entrée est conservé (`sorted`).
    valid.sort_by(|a, b| a.delta2.partial_cmp(&b.delta2).unwrap_or(Ordering::Equal));
    let worst = &valid[..top_k.min(valid.len())];
    if worst.is_empty() {
        return (0.0, 0.0);
    }
    #[allow(clippy::cast_precision_loss)]
    let worst_avg = py_sum(worst.iter().map(|m| m.delta2)) / worst.len() as f64;
    (worst_avg, LOOKAHEAD_WEIGHT)
}
