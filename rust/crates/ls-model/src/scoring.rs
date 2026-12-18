//! Scoring des matchups et des compositions (`analysis/scoring.py`) : avantage bidirectionnel
//! contre une équipe, bonus de synergie, probabilité d'équipe par somme de log-odds.
//!
//! Les `print` verbeux ne sont pas portés (aucune sortie console dans `ls-model`). Les noms de
//! champions sont résolus en [`ChampionId`] par l'appelant (décision 1 du plan).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ls_domain::config::MIN_PICKRATE;
use ls_domain::config::analysis::{
    MIN_MATCHUP_GAMES, MIN_SYNERGY_GAMES, MIN_SYNERGY_PICKRATE, OTHER_LANE_WEIGHT,
    SAME_LANE_WEIGHT, SYNERGIES_ENABLED, USE_WEIGHTED_AVERAGE,
};
use ls_domain::{ChampionId, Role};

use crate::aggregate::PairStats;
use crate::calibration::Calibration;
use crate::lane_restante;
use crate::matrix::MatchupMatrix;
use crate::stats::{confidence, py_sum, sigmoid, winrate_points_to_logit};

/// Probabilité d'équipe à partir des winrates individuels, par somme de log-odds
/// (`estimate_win_probability`). Liste vide : `0.5`.
#[must_use]
pub fn estimate_win_probability(individual_winrates: &[f64]) -> f64 {
    if individual_winrates.is_empty() {
        return 0.5;
    }
    let logit_sum = py_sum(
        individual_winrates
            .iter()
            .map(|wr| winrate_points_to_logit(wr - 50.0)),
    );
    sigmoid(logit_sum)
}

/// Winrate d'équipe en pourcentage (`calculate_team_winrate`) : `50.0` sans winrate.
#[must_use]
pub fn calculate_team_winrate(individual_winrates: &[f64]) -> f64 {
    if individual_winrates.is_empty() {
        return 50.0;
    }
    estimate_win_probability(individual_winrates) * 100.0
}

/// Les matchups retenus : pickrate et parties au-dessus des seuils (`filter_valid_matchups`).
#[must_use]
pub fn filter_valid_matchups(matchups: &[PairStats]) -> Vec<PairStats> {
    matchups
        .iter()
        .filter(|m| m.pickrate >= MIN_PICKRATE && m.games >= MIN_MATCHUP_GAMES)
        .cloned()
        .collect()
}

/// Convertit un delta2 en contribution log-odds (`delta2_to_win_advantage`) : `delta2 · k_matchup`
/// points de winrate, convertis par `winrate_points_to_logit`.
#[must_use]
pub fn delta2_to_win_advantage(delta2: f64, k_matchup: f64) -> f64 {
    winrate_points_to_logit(delta2 * k_matchup)
}

/// Contexte d'un appel à [`ChampionScorer::score_against_team`] (arguments nommés du Python).
#[derive(Debug, Clone, Copy, Default)]
pub struct ScoreContext<'a> {
    /// Champion évalué ; `None` (nom absent) rend `0.0`, comme le Python.
    pub champion: Option<ChampionId>,
    /// Équipe ennemie, possiblement partielle.
    pub team: &'a [ChampionId],
    /// Champions bannis, exclus du pool des slots inconnus.
    pub banned: &'a [ChampionId],
    /// Poste de la requête inverse `get_matchup_delta2`.
    pub lane: Option<Role>,
    /// Poste inféré de chaque ennemi connu.
    pub enemy_lanes: Option<&'a HashMap<ChampionId, Role>>,
    /// Notre poste.
    pub player_lane: Option<Role>,
}

/// Scorer lié à une matrice (`ChampionScorer`). `lane_restante_enabled` est le garde-fou de
/// `lane_restante`, calculé par l'appelant ; fermé, le scoring reste celui d'avant SPEC-11.
#[derive(Debug, Clone)]
pub struct ChampionScorer<'a> {
    matrix: &'a MatchupMatrix,
    lane_restante_enabled: bool,
    lane_shares: BTreeMap<ChampionId, BTreeMap<Role, f64>>,
    calibration: Calibration,
}

impl<'a> ChampionScorer<'a> {
    /// Scorer sur `matrix` ; les parts de postes ne sont chargées que gate ouvert.
    #[must_use]
    pub fn new(matrix: &'a MatchupMatrix, lane_restante_enabled: bool) -> Self {
        let lane_shares = if lane_restante_enabled {
            matrix.lane_distributions()
        } else {
            BTreeMap::new()
        };
        Self {
            matrix,
            lane_restante_enabled,
            lane_shares,
            calibration: Calibration::default(),
        }
    }

    /// Remplace les K du code par ceux de `calibration`.
    #[must_use]
    pub fn with_calibration(mut self, calibration: Calibration) -> Self {
        self.calibration = calibration;
        self
    }

    /// Garde-fou `lane_restante` de ce scorer.
    #[must_use]
    pub fn lane_restante_enabled(&self) -> bool {
        self.lane_restante_enabled
    }

    /// Parts de postes par champion (vides gate fermé).
    #[must_use]
    pub(crate) fn lane_shares(&self) -> &BTreeMap<ChampionId, BTreeMap<Role, f64>> {
        &self.lane_shares
    }

    /// Moyenne pondérée de `value` par `pickrate · confidence`, sur les matchups valides
    /// (`avg_delta2` et `avg_winrate`, communs). `0.0` sans poids.
    fn weighted_mean(matchups: &[PairStats], value: fn(&PairStats) -> f64) -> f64 {
        let valid = filter_valid_matchups(matchups);
        if valid.is_empty() {
            return 0.0;
        }
        let total_weight = py_sum(valid.iter().map(|m| m.pickrate * confidence(m.games, None)));
        if total_weight == 0.0 {
            return 0.0;
        }
        py_sum(
            valid
                .iter()
                .map(|m| value(m) * m.pickrate * confidence(m.games, None)),
        ) / total_weight
    }

    /// Delta2 moyen pondéré par pickrate et confiance (`avg_delta2`).
    #[must_use]
    pub fn avg_delta2(&self, matchups: &[PairStats]) -> f64 {
        Self::weighted_mean(matchups, |m| m.delta2)
    }

    /// Winrate moyen pondéré par pickrate et confiance (`avg_winrate`).
    #[must_use]
    pub fn avg_winrate(&self, matchups: &[PairStats]) -> f64 {
        Self::weighted_mean(matchups, |m| m.winrate)
    }

    /// Avantage bidirectionnel contre `ctx.team`, en points de winrate (`score_against_team`) :
    /// notre avantage (slots inconnus compris) moins l'avantage ennemi contre nous, puis
    /// saturation par sigmoïde.
    #[must_use]
    pub fn score_against_team(&self, matchups: &[PairStats], ctx: &ScoreContext<'_>) -> f64 {
        let Some(champion) = ctx.champion else {
            return 0.0;
        };
        if ctx.team.is_empty() {
            let available = without_banned(matchups, ctx.banned);
            let avg = self.avg_delta2(&available);
            return (sigmoid(delta2_to_win_advantage(avg, self.calibration.k_matchup)) - 0.5)
                * 100.0;
        }

        // Étape 1 : notre avantage. Chaque ennemi connu consomme sa ligne, pondéré par la lane.
        let mut remaining: Vec<PairStats> = matchups.to_vec();
        let mut total_delta2 = 0.0_f64;
        let mut matchup_count = 0.0_f64;
        for &enemy in ctx.team {
            if let Some(pos) = remaining.iter().position(|m| m.peer == enemy) {
                let matchup = remaining.remove(pos);
                let weight = lane_weight(enemy, ctx.enemy_lanes, ctx.player_lane);
                total_delta2 += matchup.delta2 * weight;
                matchup_count += weight;
            }
        }
        let blind_picks = 5_usize.saturating_sub(ctx.team.len());
        if blind_picks > 0 {
            let available = without_banned(&remaining, ctx.banned);
            let filled: BTreeSet<Role> = ctx
                .enemy_lanes
                .map(|lanes| lanes.values().copied().collect())
                .unwrap_or_default();
            let (delta2, weight) = lane_restante::blind_slots_contribution(
                self,
                &available,
                blind_picks,
                ctx.player_lane,
                &filled,
            );
            total_delta2 += delta2;
            matchup_count += weight;
        }
        if matchup_count == 0.0 {
            return 0.0;
        }
        let our_advantage =
            delta2_to_win_advantage(total_delta2 / matchup_count, self.calibration.k_matchup);

        // Étape 2 : l'avantage ennemi contre nous, lu dans leurs propres matchups.
        let mut perspective: Vec<(f64, f64)> = Vec::new();
        for &enemy in ctx.team {
            if let Some(delta2) = self.matrix.delta2(enemy, champion, ctx.lane) {
                perspective.push((delta2, lane_weight(enemy, ctx.enemy_lanes, ctx.player_lane)));
            }
        }
        let enemy_advantage = if perspective.is_empty() {
            0.0
        } else {
            let total_weight = py_sum(perspective.iter().map(|&(_, w)| w));
            let avg = py_sum(perspective.iter().map(|&(d, w)| d * w)) / total_weight;
            delta2_to_win_advantage(avg, self.calibration.k_matchup)
        };

        // Étape 3 : notre avantage moins le leur, saturé une seule fois à la fin.
        (sigmoid(our_advantage - enemy_advantage) - 0.5) * 100.0
    }

    /// Bonus de synergie d'un champion avec ses alliés (`calculate_synergy_bonus`) : moyenne des
    /// delta2 des synergies retenues, pondérée par pickrate et confiance si
    /// `USE_WEIGHTED_AVERAGE`. `0.0` si les synergies sont désactivées ou sans donnée.
    #[must_use]
    pub fn calculate_synergy_bonus(
        &self,
        champion: ChampionId,
        allies: &[ChampionId],
        lane: Option<Role>,
    ) -> f64 {
        if !SYNERGIES_ENABLED || allies.is_empty() {
            return 0.0;
        }
        let valid: Vec<PairStats> = self
            .matrix
            .synergies_of(champion, lane)
            .into_iter()
            .filter(|s| {
                allies.contains(&s.peer)
                    && s.pickrate >= MIN_SYNERGY_PICKRATE
                    && s.games >= MIN_SYNERGY_GAMES
            })
            .collect();
        if valid.is_empty() {
            return 0.0;
        }
        if USE_WEIGHTED_AVERAGE {
            let total_weight = py_sum(valid.iter().map(|s| s.pickrate * confidence(s.games, None)));
            if total_weight == 0.0 {
                return 0.0;
            }
            py_sum(
                valid
                    .iter()
                    .map(|s| s.delta2 * s.pickrate * confidence(s.games, None)),
            ) / total_weight
        } else {
            #[allow(clippy::cast_precision_loss)]
            let count = valid.len() as f64;
            py_sum(valid.iter().map(|s| s.delta2)) / count
        }
    }

    /// Score du pick avec son bonus de synergie (`calculate_final_score_with_synergies`) :
    /// `matchup + bonus · k_synergy`, poste non filtré comme dans le Python.
    #[must_use]
    pub fn calculate_final_score_with_synergies(
        &self,
        matchup_score: f64,
        champion: ChampionId,
        allies: &[ChampionId],
    ) -> f64 {
        if !SYNERGIES_ENABLED {
            return matchup_score;
        }
        matchup_score
            + self.calculate_synergy_bonus(champion, allies, None) * self.calibration.k_synergy
    }
}

/// Poids d'une ligne ennemie : `SAME_LANE_WEIGHT` si l'ennemi partage notre poste, sinon
/// `OTHER_LANE_WEIGHT` (`_lane_weight`, aussi sans info de poste).
fn lane_weight(
    enemy: ChampionId,
    enemy_lanes: Option<&HashMap<ChampionId, Role>>,
    player_lane: Option<Role>,
) -> f64 {
    match (enemy_lanes, player_lane) {
        (Some(lanes), Some(player)) if lanes.get(&enemy) == Some(&player) => SAME_LANE_WEIGHT,
        _ => OTHER_LANE_WEIGHT,
    }
}

/// Matchups sans les champions bannis (liste vide : inchangée).
fn without_banned(matchups: &[PairStats], banned: &[ChampionId]) -> Vec<PairStats> {
    matchups
        .iter()
        .filter(|m| !banned.contains(&m.peer))
        .cloned()
        .collect()
}
