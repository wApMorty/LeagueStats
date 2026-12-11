//! Générateur de pool (SPEC-50, `analysis/pool_generator.py`) : le pool de taille `size` qui
//! maximise le score moyen.
//!
//! Le score d'un pool est [`pool_score`] moyenné sur les scrapes donnés. Recherche gloutonne
//! (ajouts successifs du meilleur candidat), puis échanges un pour un jusqu'à stabilité : le
//! résultat est un optimum local, pas une garantie d'optimum global.

use std::collections::{BTreeMap, HashSet};

use ls_domain::config::analysis::POOL_SWIPE_MIN_POPULARITY;
use ls_domain::{ChampionId, Role};

use crate::matrix::MatchupMatrix;
use crate::pool::swipe::{PoolScorer, pool_score};
use crate::pool::tree::{PoolTree, sort_name};
use crate::stats::py_sum;

/// Gain minimal d'un échange pour être appliqué : sous ce seuil, l'échange est considéré nul.
const SWAP_EPSILON: f64 = 1e-12;

/// Pool généré sur un poste, avec son détail par scrape.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedPool {
    /// Poste du pool.
    pub lane: Option<Role>,
    /// Champions, meilleur blind d'abord.
    pub champions: Vec<ChampionId>,
    /// `J` moyen.
    pub score: f64,
    /// `J` de chaque scrape, du plus récent au plus ancien.
    pub per_scrape: Vec<f64>,
    /// Blind de chaque champion (scrape le plus récent).
    pub blind: Vec<(ChampionId, f64)>,
    /// Part de popularité où chaque champion est le meilleur contre-pick.
    pub counter_share: Vec<(ChampionId, f64)>,
    /// Nombre de candidats examinés.
    pub candidates: usize,
    /// Arbre de la règle D, posé par l'appelant : absent ici.
    pub tree: Option<PoolTree>,
}

/// Moyenne des [`pool_score`] du pool sur chaque scrape (`mean_score`). `scorers` non vide.
#[must_use]
pub fn mean_score(scorers: &[PoolScorer<'_>], pool: &[ChampionId]) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let count = scorers.len() as f64;
    py_sum(scorers.iter().map(|scorer| pool_score(scorer, pool))) / count
}

/// Champions présents à `POOL_SWIPE_MIN_POPULARITY` dans chaque scrape, hors exclus, triés par
/// nom sans casse (`_candidates`).
fn candidates(
    matrix: &MatchupMatrix,
    scorers: &[PoolScorer<'_>],
    excluded: &[ChampionId],
) -> Vec<ChampionId> {
    let mut eligible: Option<HashSet<ChampionId>> = None;
    for scorer in scorers {
        let keys: HashSet<ChampionId> = scorer
            .enemies
            .iter()
            .zip(scorer.popularity)
            .filter(|&(_, &popularity)| popularity >= POOL_SWIPE_MIN_POPULARITY)
            .map(|(&champion, _)| champion)
            .collect();
        eligible = Some(match eligible {
            None => keys,
            Some(known) => known.intersection(&keys).copied().collect(),
        });
    }
    let eligible = eligible.unwrap_or_default();
    let mut by_name: BTreeMap<String, ChampionId> = BTreeMap::new();
    for &champion in scorers[0].enemies {
        if eligible.contains(&champion) && !excluded.contains(&champion) {
            by_name.insert(sort_name(matrix, champion), champion);
        }
    }
    by_name.into_values().collect()
}

/// Premier échange (position × candidat hors pool) qui gagne plus de `SWAP_EPSILON`
/// (`_first_improving_swap`).
fn first_improving_swap(
    scorers: &[PoolScorer<'_>],
    pool: &[ChampionId],
    candidates: &[ChampionId],
) -> Option<Vec<ChampionId>> {
    let current = mean_score(scorers, pool);
    for i in 0..pool.len() {
        for &candidate in candidates {
            if pool.contains(&candidate) {
                continue;
            }
            let mut trial = pool.to_vec();
            trial[i] = candidate;
            if mean_score(scorers, &trial) > current + SWAP_EPSILON {
                return Some(trial);
            }
        }
    }
    None
}

/// Meilleur pool de `size` champions pour le score moyen sur `scorers` (`generate_pool`).
///
/// `scorers[0]` est le scrape le plus récent : il donne l'ordre, les blinds, les parts. `matrix`
/// donne les noms qui départagent les égalités. `None` sans scorer, si `size` < 1 ou s'il y a
/// moins de `size` candidats.
#[must_use]
pub fn generate_pool(
    matrix: &MatchupMatrix,
    scorers: &[PoolScorer<'_>],
    size: usize,
    excluded: &[ChampionId],
) -> Option<GeneratedPool> {
    if scorers.is_empty() || size < 1 {
        return None;
    }
    let candidates = candidates(matrix, scorers, excluded);
    if candidates.len() < size {
        return None;
    }

    let mut pool: Vec<ChampionId> = Vec::with_capacity(size);
    for _ in 0..size {
        let mut best: Option<(ChampionId, f64)> = None;
        for &candidate in &candidates {
            if pool.contains(&candidate) {
                continue;
            }
            let mut trial = pool.clone();
            trial.push(candidate);
            let value = mean_score(scorers, &trial);
            if best.is_none_or(|(_, current)| value > current) {
                best = Some((candidate, value));
            }
        }
        pool.push(best?.0);
    }

    while let Some(swapped) = first_improving_swap(scorers, &pool, &candidates) {
        pool = swapped;
    }

    let recent = &scorers[0];
    let mut champions = pool;
    champions.sort_by(|&a, &b| {
        (-recent.blind(a))
            .partial_cmp(&-recent.blind(b))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| sort_name(matrix, a).cmp(&sort_name(matrix, b)))
    });
    let per_scrape: Vec<f64> = scorers
        .iter()
        .map(|scorer| pool_score(scorer, &champions))
        .collect();
    let rows: Vec<_> = champions.iter().map(|&c| recent.values(c)).collect();
    let mut share = vec![0.0_f64; champions.len()];
    for (i, &popularity) in recent.popularity.iter().enumerate() {
        // Égalité : le premier champion de `champions`.
        let mut best = 0;
        for j in 1..champions.len() {
            if rows[j][i] > rows[best][i] {
                best = j;
            }
        }
        share[best] += popularity;
    }
    #[allow(clippy::cast_precision_loss)]
    let score = py_sum(per_scrape.iter().copied()) / per_scrape.len() as f64;
    Some(GeneratedPool {
        lane: recent.lane,
        score,
        per_scrape,
        blind: champions.iter().map(|&c| (c, recent.blind(c))).collect(),
        counter_share: champions.iter().copied().zip(share).collect(),
        champions,
        candidates: candidates.len(),
        tree: None,
    })
}
