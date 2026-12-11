//! Recommandations de bans contre un pool (`analysis/ban_recommendations.py`). La menace se lit sur
//! la valeur de pool (SPEC-18 §4, [`PoolEvaluator`]), et non sur le meilleur `delta2` brut du pool.
//!
//! `precalculate_pool_bans` et le cache `pool_bans` restent en phase 4 (SPEC-64 §7).

use std::cmp::Ordering;

use ls_domain::ChampionId;

use crate::matrix::MatchupMatrix;
use crate::pool::tree::sort_name;
use crate::pool::value::PoolEvaluator;
use crate::stats::py_sum;

/// Une menace contre le pool.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Threat {
    /// Ennemi à bannir.
    pub enemy: ChampionId,
    /// Points de winrate gagnés sur 100 parties en bannissant l'ennemi ; négatif quand le pool
    /// le domine.
    pub threat: f64,
    /// Valeur de la meilleure réponse du pool, en points au-dessus de la moyenne du poste.
    pub best_response_value: f64,
    /// Meilleure réponse du pool (la première en cas d'égalité).
    pub best_response_champion: ChampionId,
    /// Nombre de champions du pool qui ont des données face à l'ennemi.
    pub matchups_count: usize,
}

/// Toutes les menaces du poste contre `champion_pool`, la pire d'abord (`_rank_threats`).
///
/// En soloQ, le ban se fait à l'aveugle et l'adversaire de poste pick souvent après nous : le cas à
/// couvrir est celui où l'on a déjà pické un champion du pool et où `e` arrive en face. Le retard
/// moyen est `force(e) − moyenne_c value(c, e)` en points de winrate ; bannir `e` l'évite dans une
/// partie sur `popularité(e)`. Menace = popularité × retard × 100. Pas la meilleure réponse du pool
/// (`max_c`) : quand on contre-pick, on a déjà une réponse, et le ban ne sert à rien.
///
/// `exclude_champions` : déjà indisponibles (bannis ou pickés) ; le pool l'est aussi. Égalité
/// exacte de menace : nom sans casse (décision 5 du plan ; le Python gardait l'ordre de la base).
#[must_use]
pub fn rank_threats(
    matrix: &MatchupMatrix,
    evaluator: &PoolEvaluator<'_>,
    champion_pool: &[ChampionId],
    exclude_champions: &[ChampionId],
) -> Vec<Threat> {
    if champion_pool.is_empty() {
        return Vec::new();
    }
    let rows: Vec<_> = champion_pool.iter().map(|&c| evaluator.values(c)).collect();
    #[allow(clippy::cast_precision_loss)]
    let pool_size = champion_pool.len() as f64;
    let mut threats = Vec::new();
    for (i, (&enemy, &weight)) in evaluator
        .enemies
        .iter()
        .zip(&evaluator.popularity)
        .enumerate()
    {
        if exclude_champions.contains(&enemy) || champion_pool.contains(&enemy) {
            continue;
        }
        let measured = champion_pool
            .iter()
            .filter(|&&c| evaluator.measured(c, enemy))
            .count();
        if measured == 0 {
            continue;
        }
        // Premier maximum du pool.
        let mut best = 0;
        for j in 1..champion_pool.len() {
            if rows[j][i] > rows[best][i] {
                best = j;
            }
        }
        let average = py_sum(rows.iter().map(|row| row[i])) / pool_size;
        let margin = evaluator.strength.get(&enemy).copied().unwrap_or(0.0) - average;
        threats.push(Threat {
            enemy,
            threat: 100.0 * weight * margin,
            best_response_value: rows[best][i],
            best_response_champion: champion_pool[best],
            matchups_count: measured,
        });
    }
    threats.sort_by(|a, b| {
        b.threat
            .partial_cmp(&a.threat)
            .unwrap_or(Ordering::Equal)
            .then_with(|| sort_name(matrix, a.enemy).cmp(&sort_name(matrix, b.enemy)))
    });
    threats
}

/// Les `num_bans` premières menaces contre `champion_pool` (`get_ban_recommendations`), menace
/// décroissante.
#[must_use]
pub fn get_ban_recommendations(
    matrix: &MatchupMatrix,
    evaluator: &PoolEvaluator<'_>,
    champion_pool: &[ChampionId],
    num_bans: usize,
    exclude_champions: &[ChampionId],
) -> Vec<Threat> {
    let mut threats = rank_threats(matrix, evaluator, champion_pool, exclude_champions);
    threats.truncate(num_bans);
    threats
}
