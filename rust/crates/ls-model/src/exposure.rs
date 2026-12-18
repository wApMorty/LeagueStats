//! Règle D (SPEC-55, `analysis/exposure.py`) : score d'un champion dans la draft, et arbre du pool
//! qui en découle.
//!
//! `D = connu + exposition`, en logit, la même pour tous les postes :
//!
//! - `known` : contribution calibrée du champion aux paires déjà posées, moins son tirage complet
//!   (ADR-004). Sans maîtrise : les matrices seules.
//! - `exposure` : pour chaque poste ennemi sans champion posé, `E[min]` sur `POOL_BLIND_DRAWS`
//!   tirages du `matchup_logit` contre les adversaires de ce poste, pondérés par leur part des
//!   parties ([`lane_popularity`]).
//!
//! Aucune I/O : [`lane_popularity`] lit la matrice déjà chargée.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};

use ls_domain::config::analysis::{POOL_BLIND_DRAWS, POOL_SWIPE_MIN_POPULARITY};
use ls_domain::{ChampionId, Role};

use crate::game_eval::{GameEvaluator, Placed};
use crate::mastery::to_win_points;
use crate::matrix::MatchupMatrix;
use crate::pool::swipe::expected_min;
use crate::pool::tree::{PoolTree, TreeChoice, ranked, sort_name};
use crate::stats::winrate_points_to_logit;

/// Poste vers `[(champion, part des parties du poste)]`, parts au moins égales à
/// `POOL_SWIPE_MIN_POPULARITY`.
pub type Popularity = BTreeMap<Role, Vec<(ChampionId, f64)>>;

/// Score D d'un candidat : `known` et `exposure` en logit, `total` leur somme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DScore {
    /// Candidat.
    pub champion: ChampionId,
    /// Contribution calibrée moins le tirage complet.
    pub known: f64,
    /// Somme des `E[min]` des postes ennemis sans champion posé (≤ 0 en général).
    pub exposure: f64,
}

impl DScore {
    /// Score D : connu + exposition, en logit.
    #[must_use]
    pub fn total(&self) -> f64 {
        self.known + self.exposure
    }
}

/// État de draft d'un calcul de score D.
#[derive(Debug, Clone, Copy, Default)]
pub struct DraftState<'a> {
    /// Alliés posés.
    pub allies: &'a [Placed],
    /// Ennemis posés.
    pub enemies: &'a [Placed],
    /// Champions pris et bannis, en plus des posés.
    pub unavailable: &'a [ChampionId],
}

/// Champions joués à `POOL_SWIPE_MIN_POPULARITY` au moins, sur chacun des cinq postes. Parts =
/// `games` / total du poste, lues dans `lane_winrates`. Triées par part décroissante puis nom sans
/// casse ; poste sans parties : liste vide (`lane_popularity`).
#[must_use]
pub fn lane_popularity(matrix: &MatchupMatrix) -> Popularity {
    Role::ALL
        .into_iter()
        .map(|role| {
            let raw = matrix.lane_winrates(Some(role));
            let total: i64 = raw.iter().map(|&(_, _, games)| games).sum();
            let mut kept: Vec<(ChampionId, f64)> = if total == 0 {
                Vec::new()
            } else {
                #[allow(clippy::cast_precision_loss)]
                raw.iter()
                    .map(|&(id, _, games)| (id, games as f64 / total as f64))
                    .filter(|&(_, share)| share >= POOL_SWIPE_MIN_POPULARITY)
                    .collect()
            };
            kept.sort_by(|a, b| {
                (-a.1)
                    .partial_cmp(&-b.1)
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| sort_name(matrix, a.0).cmp(&sort_name(matrix, b.0)))
            });
            (role, kept)
        })
        .collect()
}

/// Score D de chaque candidat, trié par total décroissant puis nom sans casse (SPEC-55 §1.2).
///
/// `state.unavailable` : pris et bannis. Un candidat déjà dans la draft, ou en double, est écarté.
/// Un poste ennemi posé n'entre pas dans l'exposition ; un allié non posé n'en fait pas partie.
#[must_use]
pub fn d_scores(
    matrix: &MatchupMatrix,
    evaluator: &GameEvaluator,
    lane: Role,
    candidates: &[ChampionId],
    state: &DraftState<'_>,
    popularity: &Popularity,
) -> Vec<DScore> {
    let posed: HashSet<Role> = state.enemies.iter().filter_map(|&(_, role)| role).collect();
    let taken: HashSet<ChampionId> = state
        .unavailable
        .iter()
        .copied()
        .chain(state.allies.iter().map(|&(id, _)| id))
        .chain(state.enemies.iter().map(|&(id, _)| id))
        .collect();
    let mut scores = Vec::new();
    let mut seen = HashSet::new();
    for &champion in candidates {
        if taken.contains(&champion) || !seen.insert(champion) {
            continue;
        }
        let me: Placed = (champion, Some(lane));
        let known = evaluator.contribution(me, state.allies, state.enemies)
            - winrate_points_to_logit(
                evaluator.draw_points(me) * evaluator.calibration().k_intrinsic,
            );
        let mut exposure = 0.0;
        for (&enemy_lane, enemy_pool) in popularity {
            if posed.contains(&enemy_lane) {
                continue;
            }
            let duels: Vec<(f64, f64)> = enemy_pool
                .iter()
                .filter(|&&(enemy, _)| !taken.contains(&enemy) && enemy != champion)
                .map(|&(enemy, share)| {
                    (
                        evaluator.matchup_logit(me, (enemy, Some(enemy_lane))),
                        share,
                    )
                })
                .collect();
            exposure += expected_min(&duels, POOL_BLIND_DRAWS);
        }
        scores.push(DScore {
            champion,
            known,
            exposure,
        });
    }
    scores.sort_by(|a, b| {
        (-a.total())
            .partial_cmp(&-b.total())
            .unwrap_or(Ordering::Equal)
            .then_with(|| sort_name(matrix, a.champion).cmp(&sort_name(matrix, b.champion)))
    });
    scores
}

/// Scores D lus en points de victoire, pour les tables de [`PoolTree`] (`_choices`).
fn choices(scores: &[DScore]) -> Vec<TreeChoice> {
    scores
        .iter()
        .map(|s| TreeChoice {
            champion: s.champion,
            value: to_win_points(s.total()),
        })
        .collect()
}

/// L'arbre lu dans D, en points de victoire. `blind` : `d_scores` avec une draft vide. Une table
/// par adversaire de `popularity[lane]`, `d_scores` avec ce seul ennemi, qui n'est pas proposé
/// dans sa propre table (`exposure_tree`).
#[must_use]
pub fn exposure_tree(
    matrix: &MatchupMatrix,
    evaluator: &GameEvaluator,
    lane: Role,
    pool: &[ChampionId],
    popularity: &Popularity,
) -> PoolTree {
    if pool.is_empty() {
        return PoolTree {
            lane: Some(lane),
            blind: Vec::new(),
            counters: Vec::new(),
        };
    }
    let empty = DraftState::default();
    let blind = ranked(
        matrix,
        &choices(&d_scores(matrix, evaluator, lane, pool, &empty, popularity)),
    );
    let mut counters = Vec::new();
    for &(enemy, share) in popularity.get(&lane).map_or(&[][..], Vec::as_slice) {
        let enemies = [(enemy, Some(lane))];
        let state = DraftState {
            allies: &[],
            enemies: &enemies,
            unavailable: &[enemy],
        };
        let table = d_scores(matrix, evaluator, lane, pool, &state, popularity);
        counters.push((enemy, share, ranked(matrix, &choices(&table))));
    }
    counters.sort_by(|a, b| {
        (-a.1)
            .partial_cmp(&-b.1)
            .unwrap_or(Ordering::Equal)
            .then_with(|| sort_name(matrix, a.0).cmp(&sort_name(matrix, b.0)))
    });
    PoolTree {
        lane: Some(lane),
        blind,
        counters,
    }
}
