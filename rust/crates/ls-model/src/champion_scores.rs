//! Scores globaux par (champion, poste) (`analysis/champion_scores.py`, `GlobalScoreCalculator`) :
//! les six métriques brutes que le Python écrit dans `champion_scores`. Calcul seul, sans écriture
//! (l'écriture revient à la tâche 340).

use ls_domain::config::analysis::{
    ALL_LANES_KEY, DECENT_MATCHUP_THRESHOLD, EXCELLENT_MATCHUP_THRESHOLD, GOOD_MATCHUP_THRESHOLD,
};
use ls_domain::{ChampionId, Role};

use crate::calibration::Calibration;
use crate::matrix::MatchupMatrix;
use crate::scoring::{ChampionScorer, filter_valid_matchups};
use crate::stats::{self, confidence, py_sum};

/// Une ligne de `champion_scores` : un champion, un poste ou l'agrégat toutes lanes.
#[derive(Debug, Clone, PartialEq)]
pub struct ChampionScoreRow {
    /// Champion scoré.
    pub champion: ChampionId,
    /// Poste du périmètre ; `None` pour l'agrégat toutes lanes (`ALL_LANES_KEY`).
    pub lane: Option<Role>,
    /// Delta2 moyen pondéré (`avg_delta2`).
    pub avg_delta2: f64,
    /// Variance des delta2 valides (`statistics.variance`), `0.0` sous deux matchups.
    pub variance: f64,
    /// Part du poids des matchups au-dessus de `DECENT_MATCHUP_THRESHOLD`.
    pub coverage: f64,
    /// Impact des matchups excellents, plus la moitié des bons.
    pub peak_impact: f64,
    /// Volatilité : même valeur que `variance`.
    pub volatility: f64,
    /// Part du poids des matchups au-dessus de `GOOD_MATCHUP_THRESHOLD`.
    pub target_ratio: f64,
}

impl ChampionScoreRow {
    /// Clé de périmètre stockée en base : le poste, ou `ALL_LANES_KEY`.
    #[must_use]
    pub fn lane_key(&self) -> &'static str {
        self.lane.map_or(ALL_LANES_KEY, Role::as_str)
    }
}

/// Scores d'un champion pour un poste (`None` : toutes lanes), `None` sans matchup valide
/// (`_score_champion`).
#[must_use]
pub fn score_champion(
    matrix: &MatchupMatrix,
    champion: ChampionId,
    lane: Option<Role>,
    calibration: &Calibration,
) -> Option<ChampionScoreRow> {
    let scorer = ChampionScorer::new(matrix, false).with_calibration(calibration.clone());
    let matchups = matrix.matchups_of(champion, lane);
    if matchups.is_empty() {
        return None;
    }
    let valid = filter_valid_matchups(&matchups);
    if valid.is_empty() {
        return None;
    }
    let avg_delta2 = scorer.avg_delta2(&matchups);
    let delta2_values: Vec<f64> = valid.iter().map(|m| m.delta2).collect();
    let variance = stats::variance(&delta2_values).unwrap_or(0.0);

    let weight = |m: &crate::aggregate::PairStats| m.pickrate * confidence(m.games, None);
    let total_weight = py_sum(matchups.iter().map(weight));
    let decent = py_sum(
        matchups
            .iter()
            .filter(|m| m.delta2 > DECENT_MATCHUP_THRESHOLD)
            .map(weight),
    );
    let coverage = if total_weight > 0.0 {
        decent / total_weight
    } else {
        0.0
    };

    let excellent = py_sum(
        matchups
            .iter()
            .filter(|m| m.delta2 > EXCELLENT_MATCHUP_THRESHOLD)
            .map(|m| m.delta2 * m.pickrate * confidence(m.games, None)),
    );
    let good = py_sum(
        matchups
            .iter()
            .filter(|m| {
                GOOD_MATCHUP_THRESHOLD < m.delta2 && m.delta2 <= EXCELLENT_MATCHUP_THRESHOLD
            })
            .map(|m| m.delta2 * m.pickrate * confidence(m.games, None)),
    );
    let peak_impact = excellent + good * 0.5;

    let viable = py_sum(
        matchups
            .iter()
            .filter(|m| m.delta2 > GOOD_MATCHUP_THRESHOLD)
            .map(weight),
    );
    let target_ratio = if total_weight > 0.0 {
        viable / total_weight
    } else {
        0.0
    };

    Some(ChampionScoreRow {
        champion,
        lane,
        avg_delta2,
        variance,
        coverage,
        peak_impact,
        volatility: variance,
        target_ratio,
    })
}

/// Toutes les lignes : par identifiant croissant, l'agrégat toutes lanes puis chaque poste de
/// `Role::ALL` (`calculate_all`, sans l'écriture), sous les K de `calibration`.
#[must_use]
pub fn compute_all(matrix: &MatchupMatrix, calibration: &Calibration) -> Vec<ChampionScoreRow> {
    let mut rows = Vec::new();
    for (champion, _) in matrix.champions() {
        rows.extend(score_champion(matrix, champion, None, calibration));
        for role in Role::ALL {
            rows.extend(score_champion(matrix, champion, Some(role), calibration));
        }
    }
    rows
}
