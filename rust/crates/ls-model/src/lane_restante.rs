//! SPEC-11 (étage a) : pondération par lane restante (`analysis/lane_restante.py`).
//!
//! Les slots ennemis encore inconnus (blind picks) sont estimés par une moyenne conditionnée sur la
//! plausibilité de chaque candidat pour notre lane, et l'un d'eux devient l'adversaire direct. Le
//! garde-fou (`is_enabled`, `MIN_ROWS_FOR_CALIBRATION` prédictions labellisées) est lu par l'appelant
//! et passé au scorer ; fermé, le calcul reste celui d'avant SPEC-11.

use std::collections::BTreeSet;

use ls_db::Db;
use ls_db::repo::predictions::count_labelled;
use ls_domain::Role;
use ls_domain::config::analysis::{
    EPSILON, LOOKAHEAD_TOP_K, MIN_ROWS_FOR_CALIBRATION, OTHER_LANE_WEIGHT, SAME_LANE_WEIGHT,
};

use crate::ModelError;
use crate::aggregate::PairStats;
use crate::lookahead::worst_case_term;
use crate::scoring::{ChampionScorer, filter_valid_matchups};
use crate::stats::{confidence, py_sum};

/// Garde-fou : vrai quand les prédictions labellisées de `model_version` atteignent
/// `MIN_ROWS_FOR_CALIBRATION` (`lane_restante.is_enabled`).
///
/// # Errors
///
/// Erreur de lecture de la base.
pub async fn is_enabled(db: &Db, model_version: &str) -> Result<bool, ModelError> {
    Ok(count_labelled(db, Some(model_version)).await? >= MIN_ROWS_FOR_CALIBRATION)
}

/// Contribution des `blind_picks` slots inconnus (`_blind_slots_contribution`, gate ouvert ou
/// fermé). Gate fermé : moyenne neutre, poids 1 par slot. Gate ouvert : étage a plus le terme de
/// risque de l'étage b. Renvoie `(delta2 total, poids total)`.
#[must_use]
pub(crate) fn blind_slots_contribution(
    scorer: &ChampionScorer<'_>,
    available: &[PairStats],
    blind_picks: usize,
    player_lane: Option<Role>,
    enemy_lanes_filled: &BTreeSet<Role>,
) -> (f64, f64) {
    #[allow(clippy::cast_precision_loss)]
    let blind = blind_picks as f64;
    if !scorer.lane_restante_enabled() {
        let avg = scorer.avg_delta2(available);
        return (blind * avg, blind);
    }
    let (total_delta2, total_weight) = blind_pick_contribution(
        scorer,
        available,
        blind_picks,
        player_lane,
        enemy_lanes_filled,
    );
    let (worst_delta2, worst_weight) = worst_case_term(available, LOOKAHEAD_TOP_K);
    (
        total_delta2 + worst_delta2 * worst_weight,
        total_weight + worst_weight,
    )
}

/// `(delta2 total, poids total)` des `blind_picks` slots inconnus (`blind_pick_contribution`).
/// Sans lane connue, lane déjà occupée par un ennemi, ou sans slot : moyenne neutre, poids 1 par
/// slot. Sinon un slot devient l'adversaire de notre lane (poids `SAME_LANE_WEIGHT`, moyenne
/// conditionnée par la plausibilité).
#[must_use]
pub fn blind_pick_contribution(
    scorer: &ChampionScorer<'_>,
    available: &[PairStats],
    blind_picks: usize,
    player_lane: Option<Role>,
    enemy_lanes_filled: &BTreeSet<Role>,
) -> (f64, f64) {
    #[allow(clippy::cast_precision_loss)]
    let blind = blind_picks as f64;
    match player_lane {
        Some(lane) if blind_picks > 0 && !enemy_lanes_filled.contains(&lane) => {
            let same_avg = lane_conditioned_avg_delta2(scorer, available, lane);
            let other_avg = scorer.avg_delta2(available);
            #[allow(clippy::cast_precision_loss)]
            let other_blind = (blind_picks - 1) as f64;
            let total_delta2 =
                SAME_LANE_WEIGHT * same_avg + other_blind * OTHER_LANE_WEIGHT * other_avg;
            let total_weight = SAME_LANE_WEIGHT + other_blind * OTHER_LANE_WEIGHT;
            (total_delta2, total_weight)
        }
        _ => {
            let avg = scorer.avg_delta2(available);
            (blind * avg, blind)
        }
    }
}

/// Moyenne de delta2 pondérée par `pickrate · confidence · plausibilité sur la lane`, la
/// plausibilité étant la part de poste de l'adversaire, plancher `EPSILON` (`_lane_conditioned_avg_delta2`).
/// Les parts viennent du scorer, chargées seulement gate ouvert ; sans part, le plancher s'applique.
#[must_use]
fn lane_conditioned_avg_delta2(
    scorer: &ChampionScorer<'_>,
    matchups: &[PairStats],
    lane: Role,
) -> f64 {
    let valid = filter_valid_matchups(matchups);
    if valid.is_empty() {
        return 0.0;
    }
    let weights: Vec<f64> = valid
        .iter()
        .map(|m| {
            let share = scorer
                .lane_shares()
                .get(&m.peer)
                .and_then(|lanes| lanes.get(&lane))
                .copied()
                .unwrap_or(0.0);
            m.pickrate * confidence(m.games, None) * share.max(EPSILON)
        })
        .collect();
    let total_weight = py_sum(weights.iter().copied());
    if total_weight == 0.0 {
        return 0.0;
    }
    py_sum(valid.iter().zip(&weights).map(|(m, w)| m.delta2 * w)) / total_weight
}
