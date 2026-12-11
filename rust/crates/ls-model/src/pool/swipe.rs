//! Suggestions de pool à swiper (SPEC-49, `analysis/pool_swipe.py`) : échanges qui améliorent un
//! pool sur un poste.
//!
//! Un échange remplace un champion du pool par un entrant, à sa place. Son gain est la variation
//! de [`pool_score`] : moitié contre-pick, moitié blind (meilleur blind du pool). Calcul sans
//! maîtrise (décision du 2026-11-03). Les valeurs sont nettes du tirage (`draw_shifts`) :
//! [`PoolScorer`] porte ce tirage au-dessus de [`PoolEvaluator`]. Le blind d'un champion est sa
//! force nette, plus le pire duel attendu sur `POOL_BLIND_DRAWS` tirages d'adversaires.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::HashMap;

use ls_domain::config::analysis::{
    POOL_BLIND_DRAWS, POOL_SWIPE_DUELS_SHOWN, POOL_SWIPE_MIN_POPULARITY, POOL_SWIPE_NOISE_PT,
};
use ls_domain::{ChampionId, Role};

use crate::matrix::MatchupMatrix;
use crate::pool::tree::sort_name;
use crate::pool::value::PoolEvaluator;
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

/// Adversaires et écart de valeur du pool face à chacun.
pub type Duels = Vec<(ChampionId, f64)>;

/// Un échange proposé : `incoming` prend la place de `outgoing` dans le pool.
#[derive(Debug, Clone, PartialEq)]
pub struct SwapCard {
    /// Poste du pool.
    pub lane: Option<Role>,
    /// Champion qui entre.
    pub incoming: ChampionId,
    /// Champion qui sort.
    pub outgoing: ChampionId,
    /// `J(pool après) − J(pool)`, en points de winrate.
    pub gain: f64,
    /// Part contre-pick du gain (½ · Δ`counter_value`).
    pub counter_gain: f64,
    /// Part blind du gain (½ · Δ meilleur blind).
    pub blind_gain: f64,
    /// Gain sous `POOL_SWIPE_NOISE_PT` : indiscernable du bruit entre deux scrapes.
    pub below_noise: bool,
    /// Adversaires où le pool gagne le plus (Δ, en points), au plus `POOL_SWIPE_DUELS_SHOWN`.
    pub wins: Duels,
    /// Adversaires où le pool perd le plus (Δ, en points), au plus `POOL_SWIPE_DUELS_SHOWN`.
    pub losses: Duels,
}

/// Valeurs nettes du tirage et blind exposé au counter, sur un [`PoolEvaluator`].
///
/// Valeurs et blinds des adversaires sont calculés à la construction ; les autres champions le
/// sont à la demande.
#[derive(Debug, Clone)]
pub struct PoolScorer<'a> {
    /// Poste du pool.
    pub lane: Option<Role>,
    /// Adversaires, comme `PoolEvaluator::enemies`.
    pub enemies: &'a [ChampionId],
    /// Popularité de chaque adversaire, comme `PoolEvaluator::popularity`.
    pub popularity: &'a [f64],
    evaluator: &'a PoolEvaluator<'a>,
    draws: &'a HashMap<ChampionId, f64>,
    values: HashMap<ChampionId, Vec<f64>>,
    blinds: HashMap<ChampionId, f64>,
}

impl<'a> PoolScorer<'a> {
    /// Scorer sur `evaluator`. `draws` : `draw_shifts[poste]` (`{champion: points}`) ; champion
    /// absent : 0.
    #[must_use]
    pub fn new(evaluator: &'a PoolEvaluator<'a>, draws: &'a HashMap<ChampionId, f64>) -> Self {
        let mut scorer = PoolScorer {
            lane: evaluator.lane,
            enemies: &evaluator.enemies,
            popularity: &evaluator.popularity,
            evaluator,
            draws,
            values: HashMap::new(),
            blinds: HashMap::new(),
        };
        scorer.values = scorer
            .enemies
            .iter()
            .map(|&c| (c, scorer.compute_values(c)))
            .collect();
        scorer.blinds = scorer
            .enemies
            .iter()
            .map(|&c| (c, scorer.compute_blind(c)))
            .collect();
        scorer
    }

    /// Tirage du champion (0 s'il n'en a pas).
    fn shift(&self, champion: ChampionId) -> f64 {
        self.draws.get(&champion).copied().unwrap_or(0.0)
    }

    fn compute_values(&self, champion: ChampionId) -> Vec<f64> {
        let shift = self.shift(champion);
        self.evaluator
            .values(champion)
            .iter()
            .map(|value| value - shift)
            .collect()
    }

    fn compute_blind(&self, champion: ChampionId) -> f64 {
        let force = self
            .evaluator
            .strength
            .get(&champion)
            .copied()
            .unwrap_or(0.0);
        // Duel = valeur brute − force ; le champion ne se bat pas contre lui-même.
        let duels: Vec<(f64, f64)> = self
            .enemies
            .iter()
            .zip(self.evaluator.values(champion).iter())
            .zip(self.popularity)
            .filter(|((enemy, _), _)| **enemy != champion)
            .map(|((_, value), &weight)| (value - force, weight))
            .collect();
        force - self.shift(champion) + expected_min(&duels, POOL_BLIND_DRAWS)
    }

    /// `value(champion, e)` net du tirage, pour chaque ennemi de `self.enemies` (`values`).
    #[must_use]
    pub fn values(&self, champion: ChampionId) -> Cow<'_, [f64]> {
        match self.values.get(&champion) {
            Some(known) => Cow::Borrowed(known),
            None => Cow::Owned(self.compute_values(champion)),
        }
    }

    /// Force − tirage + E[min des duels du champion sur `POOL_BLIND_DRAWS` tirages] (`blind`).
    #[must_use]
    pub fn blind(&self, champion: ChampionId) -> f64 {
        self.blinds
            .get(&champion)
            .copied()
            .unwrap_or_else(|| self.compute_blind(champion))
    }

    /// Meilleure valeur nette du pool face à chaque adversaire (`_best_per_enemy`).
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

    /// Σ popularité · meilleure valeur nette du pool, face à chaque ennemi (`counter_value`).
    /// Pool vide : 0.
    #[must_use]
    pub fn counter_value(&self, pool: &[ChampionId]) -> f64 {
        if pool.is_empty() {
            return 0.0;
        }
        py_sum(
            self.popularity
                .iter()
                .zip(self.best_per_enemy(pool))
                .map(|(&weight, best)| weight * best),
        )
    }
}

/// Blind du pool : le meilleur blind de ses champions (`_blind`). Pool non vide.
fn pool_blind(scorer: &PoolScorer<'_>, pool: &[ChampionId]) -> f64 {
    pool.iter()
        .map(|&c| scorer.blind(c))
        .fold(f64::NEG_INFINITY, f64::max)
}

/// Valeur d'un pool : ½ contre-pick + ½ blind, en points de winrate. Pool vide : 0 (`pool_score`).
#[must_use]
pub fn pool_score(scorer: &PoolScorer<'_>, pool: &[ChampionId]) -> f64 {
    if pool.is_empty() {
        return 0.0;
    }
    0.5 * scorer.counter_value(pool) + 0.5 * pool_blind(scorer, pool)
}

/// Duels gagnés et perdus, par adversaire, quand `pool` devient `new` (`_duels`). L'entrant n'est
/// pas un adversaire de lui-même : sa propre entrée (valeur = sa force) est écartée des duels, pas
/// du calcul du gain.
fn duels(
    scorer: &PoolScorer<'_>,
    pool: &[ChampionId],
    new: &[ChampionId],
    incoming: ChampionId,
) -> (Duels, Duels) {
    let before = scorer.best_per_enemy(pool);
    let after = scorer.best_per_enemy(new);
    // (adversaire, popularité · écart, écart)
    let mut moves: Vec<(ChampionId, f64, f64)> = Vec::new();
    for (i, (&enemy, &popularity)) in scorer.enemies.iter().zip(scorer.popularity).enumerate() {
        let (b, a) = (before[i], after[i]);
        #[allow(clippy::float_cmp)]
        if a != b && enemy != incoming {
            moves.push((enemy, popularity * (a - b), a - b));
        }
    }
    let by_weight_desc = |x: &(ChampionId, f64, f64), y: &(ChampionId, f64, f64)| {
        y.1.partial_cmp(&x.1).unwrap_or(Ordering::Equal)
    };
    let mut wins: Vec<_> = moves.iter().copied().filter(|m| m.2 > 0.0).collect();
    wins.sort_by(by_weight_desc);
    let mut losses: Vec<_> = moves.iter().copied().filter(|m| m.2 < 0.0).collect();
    losses.sort_by(|x, y| x.1.partial_cmp(&y.1).unwrap_or(Ordering::Equal));
    let shown = |list: Vec<(ChampionId, f64, f64)>| {
        list.into_iter()
            .take(POOL_SWIPE_DUELS_SHOWN)
            .map(|(enemy, _, delta)| (enemy, delta))
            .collect()
    };
    (shown(wins), shown(losses))
}

/// Une carte par entrant candidat : le sortant qui maximise le gain, gain > 0 (`swap_cards`).
///
/// Candidats : adversaires joués dans au moins `POOL_SWIPE_MIN_POPULARITY` des parties du poste,
/// hors pool, hors `passed` et hors `excluded`. Égalité de gain : le premier du pool. Triées par
/// gain décroissant, puis par nom sans casse (`matrix` donne les noms).
#[must_use]
pub fn swap_cards(
    matrix: &MatchupMatrix,
    scorer: &PoolScorer<'_>,
    pool: &[ChampionId],
    passed: &[ChampionId],
    excluded: &[ChampionId],
) -> Vec<SwapCard> {
    if pool.is_empty() || scorer.enemies.is_empty() {
        return Vec::new();
    }
    let base_counter = scorer.counter_value(pool);
    let base_blind = pool_blind(scorer, pool);
    let mut cards: Vec<SwapCard> = Vec::new();
    for (&name, &popularity) in scorer.enemies.iter().zip(scorer.popularity) {
        if popularity < POOL_SWIPE_MIN_POPULARITY
            || pool.contains(&name)
            || passed.contains(&name)
            || excluded.contains(&name)
        {
            continue;
        }
        // (gain, gain contre-pick, gain blind, sortant, pool après)
        let mut best: Option<(f64, f64, f64, ChampionId, Vec<ChampionId>)> = None;
        for (i, &outgoing) in pool.iter().enumerate() {
            let mut new = pool.to_vec();
            new[i] = name;
            let counter_gain = 0.5 * (scorer.counter_value(&new) - base_counter);
            let blind_gain = 0.5 * (pool_blind(scorer, &new) - base_blind);
            let gain = counter_gain + blind_gain;
            if best.as_ref().is_none_or(|b| gain > b.0) {
                best = Some((gain, counter_gain, blind_gain, outgoing, new));
            }
        }
        let Some((gain, counter_gain, blind_gain, outgoing, new)) = best else {
            continue;
        };
        if gain <= 0.0 {
            continue;
        }
        let (wins, losses) = duels(scorer, pool, &new, name);
        cards.push(SwapCard {
            lane: scorer.lane,
            incoming: name,
            outgoing,
            gain,
            counter_gain,
            blind_gain,
            below_noise: gain < POOL_SWIPE_NOISE_PT,
            wins,
            losses,
        });
    }
    cards.sort_by(|a, b| {
        b.gain
            .partial_cmp(&a.gain)
            .unwrap_or(Ordering::Equal)
            .then_with(|| sort_name(matrix, a.incoming).cmp(&sort_name(matrix, b.incoming)))
    });
    cards
}
