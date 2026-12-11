//! Politique unique d'agrégation multi-lane (`analysis/aggregation.py`, SPEC-03 B1).
//!
//! Lolalytics donne une ligne par lane : un même couple (champion, pair) peut exister sur
//! plusieurs postes. `winrate`, `delta1`, `delta2` : moyenne pondérée par `games` (moyenne simple
//! si toutes les lignes sont à 0 partie) ; `games` : somme ; `pickrate` : somme, bornée à
//! [`MAX_PERCENT`].

use std::collections::HashMap;

use ls_domain::ChampionId;
use ls_domain::config::analysis::MAX_PERCENT;

use crate::matrix::RawPair;
use crate::stats::py_sum;

/// Une paire de champions, toutes lanes de la sélection agrégées : `peer` est l'adversaire (table
/// des matchups) ou l'allié (table des synergies), ou le champion qui pick contre (lecture inverse).
#[derive(Debug, Clone, PartialEq)]
pub struct PairStats {
    /// L'autre champion de la paire.
    pub peer: ChampionId,
    /// Taux de victoire pondéré, en %.
    pub winrate: f64,
    /// `delta1` pondéré.
    pub delta1: f64,
    /// `delta2` pondéré, en points de winrate.
    pub delta2: f64,
    /// Somme des taux de pick, bornée à 100.
    pub pickrate: f64,
    /// Somme des parties.
    pub games: i64,
}

/// Moyenne de `value` pondérée par `games` (`_weighted`) ; moyenne simple si aucune partie.
fn weighted(group: &[&RawPair], value: fn(&RawPair) -> f64, total_games: i64) -> f64 {
    if total_games > 0 {
        #[allow(clippy::cast_precision_loss)]
        let total = total_games as f64;
        #[allow(clippy::cast_precision_loss)]
        let sum = py_sum(group.iter().map(|row| value(row) * row.games as f64));
        sum / total
    } else {
        #[allow(clippy::cast_precision_loss)]
        let n = group.len() as f64;
        py_sum(group.iter().map(|row| value(row))) / n
    }
}

/// Moyenne pondérée par `games` de lignes `(delta2, games)` (`weighted_delta2`) ; `None` sans ligne.
#[must_use]
pub fn weighted_delta2(rows: &[(f64, i64)]) -> Option<f64> {
    if rows.is_empty() {
        return None;
    }
    let total: i64 = rows.iter().map(|&(_, games)| games).sum();
    #[allow(clippy::cast_precision_loss)]
    let value = if total > 0 {
        py_sum(rows.iter().map(|&(d, g)| d * g as f64)) / total as f64
    } else {
        py_sum(rows.iter().map(|&(d, _)| d)) / rows.len() as f64
    };
    Some(value)
}

/// Agrège des lignes par pair (`aggregate_full_rows`) : une [`PairStats`] par pair distinct, dans
/// l'ordre de première apparition. `peer` dit quel champion de la ligne est le pair.
pub fn aggregate<'a, I>(rows: I, peer: fn(&RawPair) -> ChampionId) -> Vec<PairStats>
where
    I: IntoIterator<Item = &'a RawPair>,
{
    let mut order: Vec<ChampionId> = Vec::new();
    let mut groups: HashMap<ChampionId, Vec<&RawPair>> = HashMap::new();
    for row in rows {
        let key = peer(row);
        groups
            .entry(key)
            .or_insert_with(|| {
                order.push(key);
                Vec::new()
            })
            .push(row);
    }
    order
        .into_iter()
        .map(|key| {
            let group = &groups[&key];
            let games: i64 = group.iter().map(|row| row.games).sum();
            PairStats {
                peer: key,
                winrate: weighted(group, |r| r.winrate, games),
                delta1: weighted(group, |r| r.delta1, games),
                delta2: weighted(group, |r| r.delta2, games),
                pickrate: MAX_PERCENT.min(py_sum(group.iter().map(|row| row.pickrate))),
                games,
            }
        })
        .collect()
}

/// `(delta2 pondéré, games)` par paire `(champion, pair)` (`aggregate_pairs_with_games`).
pub fn aggregate_pairs_with_games<'a, I>(rows: I) -> HashMap<(ChampionId, ChampionId), (f64, i64)>
where
    I: IntoIterator<Item = &'a RawPair>,
{
    let mut grouped: HashMap<(ChampionId, ChampionId), Vec<(f64, i64)>> = HashMap::new();
    for row in rows {
        grouped
            .entry((row.champion, row.peer))
            .or_default()
            .push((row.delta2, row.games));
    }
    grouped
        .into_iter()
        .filter_map(|(key, group)| {
            let games = group.iter().map(|&(_, g)| g).sum();
            weighted_delta2(&group).map(|delta2| (key, (delta2, games)))
        })
        .collect()
}
