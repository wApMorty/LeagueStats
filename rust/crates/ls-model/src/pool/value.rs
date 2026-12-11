//! Valeur d'un pool pour un poste : un blind pick et des contre-picks (SPEC-18 §4,
//! `analysis/pool_value.py`).
//!
//! La valeur d'un champion `c` face à un ennemi `e` est, en points de winrate au-dessus de la
//! moyenne du poste, `value(c, e) = force(c) + duel(c, e)` : `force` est le winrate de poste rétréci
//! moins la moyenne du poste, `duel` le delta2 antisymétrique rétréci. La force de l'ennemi est la
//! même pour tous nos champions : elle ne change pas lequel on choisit contre lui, on l'omet.
//!
//! Un pool se juge au contre-pick : face à chaque ennemi, on joue le meilleur de nos champions. D'où
//! `counter_value(pool) = Σ_e popularité(e) · max_c value(c, e)`, la popularité étant la part des
//! parties de l'ennemi sur le poste.

use std::borrow::Cow;
use std::collections::HashMap;

use ls_domain::{ChampionId, Role};

use crate::game_eval::GameEvaluator;
use crate::matrix::MatchupMatrix;
use crate::shrink::lane_strength;
use crate::stats::py_sum;

/// Valeurs de contre-pick sur un poste, calculées une fois par champion de l'ensemble des
/// adversaires (les autres champions sont calculés à la demande).
#[derive(Debug, Clone)]
pub struct PoolEvaluator<'a> {
    /// Poste évalué (`None` : toutes lanes).
    pub lane: Option<Role>,
    /// Force de chaque champion sur le poste : winrate rétréci moins la moyenne du poste.
    pub strength: HashMap<ChampionId, f64>,
    /// Adversaires : les champions joués sur le poste, par identifiant croissant. Pas les ennemis
    /// des lignes de matchups, où Lolalytics range les cinq adversaires de la partie.
    pub enemies: Vec<ChampionId>,
    /// Part des parties du poste de chaque adversaire, dans l'ordre de `enemies`.
    pub popularity: Vec<f64>,
    evaluator: &'a GameEvaluator,
    values: HashMap<ChampionId, Vec<f64>>,
}

impl<'a> PoolEvaluator<'a> {
    /// Évaluateur du poste `lane` de `matrix`, sur `evaluator` (qui porte les K de shrink).
    #[must_use]
    pub fn new(matrix: &MatchupMatrix, evaluator: &'a GameEvaluator, lane: Option<Role>) -> Self {
        let raw = matrix.lane_winrates(lane);
        let total: i64 = raw.iter().map(|&(_, _, games)| games).sum();
        let enemies: Vec<ChampionId> = raw.iter().map(|&(id, _, _)| id).collect();
        #[allow(clippy::cast_precision_loss)]
        let popularity = if total == 0 {
            Vec::new()
        } else {
            raw.iter()
                .map(|&(_, _, games)| games as f64 / total as f64)
                .collect()
        };
        let mut this = PoolEvaluator {
            lane,
            strength: lane_strength(matrix, lane).into_iter().collect(),
            enemies,
            popularity,
            evaluator,
            values: HashMap::new(),
        };
        this.values = this
            .enemies
            .iter()
            .map(|&champion| (champion, this.compute(champion)))
            .collect();
        this
    }

    /// `value(champion, e)` pour chaque ennemi de `self.enemies`, sans mémo.
    fn compute(&self, champion: ChampionId) -> Vec<f64> {
        let force = self.strength.get(&champion).copied().unwrap_or(0.0);
        self.enemies
            .iter()
            .map(|&enemy| {
                force
                    + if enemy == champion {
                        0.0
                    } else {
                        self.evaluator
                            .duel_points((champion, self.lane), (enemy, self.lane))
                    }
            })
            .collect()
    }

    /// `value(champion, e)` pour chaque ennemi de `self.enemies` (`values`).
    #[must_use]
    pub fn values(&self, champion: ChampionId) -> Cow<'_, [f64]> {
        match self.values.get(&champion) {
            Some(known) => Cow::Borrowed(known),
            None => Cow::Owned(self.compute(champion)),
        }
    }

    /// Vrai si le duel `champion` / `enemy` a des données sur le poste (`measured`).
    #[must_use]
    pub fn measured(&self, champion: ChampionId, enemy: ChampionId) -> bool {
        self.evaluator
            .has_matchup_data((champion, self.lane), (enemy, self.lane))
    }

    /// Meilleure valeur du pool face à chaque ennemi, dans l'ordre de `self.enemies`.
    fn best_per_enemy(&self, pool: &[ChampionId]) -> Vec<f64> {
        let rows: Vec<Cow<'_, [f64]>> = pool.iter().map(|&c| self.values(c)).collect();
        (0..self.enemies.len())
            .map(|i| {
                rows.iter()
                    .map(|row| row[i])
                    .fold(f64::NEG_INFINITY, f64::max)
            })
            .collect()
    }

    /// Gain moyen en points de winrate quand on contre-pick avec `pool` (`counter_value`).
    ///
    /// `floor` : valeur d'un repli hors pool (0 = un champion moyen du poste). Sert à noter un
    /// champion seul en contre-pick : on ne le joue que là où il bat la moyenne. Pool vide : 0.
    #[must_use]
    pub fn counter_value(&self, pool: &[ChampionId], floor: Option<f64>) -> f64 {
        if pool.is_empty() {
            return 0.0;
        }
        let mut total = 0.0;
        for (&weight, best) in self.popularity.iter().zip(self.best_per_enemy(pool)) {
            total += weight * floor.map_or(best, |floor| best.max(floor));
        }
        total
    }

    /// Part des parties du poste où le pool a un contre-pick au-dessus de la moyenne (`coverage`).
    #[must_use]
    pub fn coverage(&self, pool: &[ChampionId]) -> f64 {
        if pool.is_empty() {
            return 0.0;
        }
        py_sum(
            self.popularity
                .iter()
                .zip(self.best_per_enemy(pool))
                .filter(|&(_, best)| best > 0.0)
                .map(|(&weight, _)| weight),
        )
    }
}

/// Poste où les champions d'un pool sont le plus joués, somme des parts (`dominant_lane`). Pour un
/// pool sans rôle déclaré : sans poste, les bans et les valeurs agrégeraient tous les postes, et un
/// pool de tanks top se verrait conseiller de bannir des ADC. Égalité exacte : le premier poste
/// de [`Role::ALL`].
#[must_use]
pub fn dominant_lane(matrix: &MatchupMatrix, champions: &[ChampionId]) -> Option<Role> {
    let distributions = matrix.lane_distributions();
    let mut totals: Vec<(Role, f64)> = Vec::new();
    for champion in champions {
        for (&role, &share) in distributions.get(champion).into_iter().flatten() {
            match totals.iter_mut().find(|(r, _)| *r == role) {
                Some((_, total)) => *total += share,
                None => totals.push((role, share)),
            }
        }
    }
    let mut best: Option<(Role, f64)> = None;
    for role in Role::ALL {
        if let Some(&(_, total)) = totals.iter().find(|(r, _)| *r == role)
            && best.is_none_or(|(_, current)| total > current)
        {
            best = Some((role, total));
        }
    }
    best.map(|(role, _)| role)
}
