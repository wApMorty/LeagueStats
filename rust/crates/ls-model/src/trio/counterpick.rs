//! Recherche classique blind pick + duo de contre-picks (`analysis/trio_counterpick.py`). Scoring
//! de SPEC-18 §4 (`PoolEvaluator`) : blind au winrate de poste rétréci, duo à la valeur de
//! contre-pick du trio. L'analyse tactique du trio retenu est [`super::tactics::analyze`].

use ls_domain::ChampionId;

use super::{TrioError, ValidatePool};
use crate::matrix::MatchupMatrix;
use crate::pool::value::PoolEvaluator;

/// Un duo classé à côté d'un champion déjà choisi.
#[derive(Debug, Clone, PartialEq)]
pub struct DuoRanking {
    /// Les deux compagnons.
    pub duo: [ChampionId; 2],
    /// Gain en contre-pick du trio, en points de winrate.
    pub total_score: f64,
    /// Part des parties couvertes par le trio.
    pub coverage: f64,
}

/// Meilleur duo et classement complet.
#[derive(Debug, Clone, PartialEq)]
pub struct DuoResult {
    /// Meilleur duo.
    pub best: [ChampionId; 2],
    /// Son gain en contre-pick.
    pub total_score: f64,
    /// Tous les duos, meilleur d'abord (le Python n'en affichait que cinq).
    pub rankings: Vec<DuoRanking>,
}

/// Trio retenu, avec les classements qui y ont mené.
#[derive(Debug, Clone, PartialEq)]
pub struct TrioResult {
    /// Blind (ou champion fixé), puis les deux contre-picks.
    pub champions: [ChampionId; 3],
    /// Gain en contre-pick du trio, en points de winrate.
    pub total_score: f64,
    /// Candidats au blind avec leur force, meilleur d'abord (vide pour un champion fixé).
    pub blind_ranking: Vec<(ChampionId, f64)>,
    /// Classement des duos.
    pub duo_rankings: Vec<DuoRanking>,
}

/// Duo qui maximise la valeur de contre-pick du trio avec `blind` (SPEC-18 §4) : gain moyen en
/// points de winrate quand, face à chaque ennemi pondéré par sa popularité, on joue le meilleur
/// du trio (`_find_optimal_counterpick_duo`). Égalité : l'ordre des combinaisons.
///
/// # Errors
///
/// Moins de deux champions dans `remaining_pool`.
pub fn find_optimal_counterpick_duo(
    evaluator: &PoolEvaluator<'_>,
    remaining_pool: &[ChampionId],
    blind: ChampionId,
) -> Result<DuoResult, TrioError> {
    if remaining_pool.len() < 2 {
        return Err(TrioError::DuoPoolTooSmall(remaining_pool.len()));
    }
    let mut rankings = Vec::new();
    for (i, &first) in remaining_pool.iter().enumerate() {
        for &second in &remaining_pool[i + 1..] {
            let trio = [blind, first, second];
            rankings.push(DuoRanking {
                duo: [first, second],
                total_score: evaluator.counter_value(&trio, None),
                coverage: evaluator.coverage(&trio),
            });
        }
    }
    rankings.sort_by(|a, b| {
        b.total_score
            .partial_cmp(&a.total_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let best = &rankings[0];
    Ok(DuoResult {
        best: best.duo,
        total_score: best.total_score,
        rankings,
    })
}

/// Trio optimal d'un pool : blind = meilleur winrate de poste rétréci (SPEC-18), puis le duo de
/// contre-picks parmi les autres champions viables (`optimal_trio_from_pool`). `validate_pool`
/// rend les champions qui ont des données.
///
/// # Errors
///
/// Pool de moins de trois champions, moins de trois viables, ou moins de deux restants.
pub fn optimal_trio_from_pool(
    evaluator: &PoolEvaluator<'_>,
    champion_pool: &[ChampionId],
    validate_pool: ValidatePool<'_>,
) -> Result<TrioResult, TrioError> {
    if champion_pool.len() < 3 {
        return Err(TrioError::PoolTooSmall);
    }
    let viable = validate_pool(champion_pool);
    if viable.len() < 3 {
        return Err(TrioError::TooFewViable(viable.len()));
    }
    let strength = |c: ChampionId| evaluator.strength.get(&c).copied().unwrap_or(0.0);
    // `sorted(reverse=True)` est stable : à force égale, l'ordre du pool.
    let mut blind_ranking: Vec<(ChampionId, f64)> =
        viable.iter().map(|&c| (c, strength(c))).collect();
    blind_ranking.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let best_blind = blind_ranking[0].0;
    let remaining: Vec<ChampionId> = viable
        .iter()
        .copied()
        .filter(|&c| c != best_blind)
        .collect();
    if remaining.len() < 2 {
        return Err(TrioError::TooFewRemaining(remaining.len()));
    }
    let duo = find_optimal_counterpick_duo(evaluator, &remaining, best_blind)?;
    Ok(TrioResult {
        champions: [best_blind, duo.best[0], duo.best[1]],
        total_score: duo.total_score,
        blind_ranking,
        duo_rankings: duo.rankings,
    })
}

/// Meilleur duo à associer à un champion fixé (`optimal_duo_for_champion`). `fixed_has_data` :
/// résultat de la validation du champion fixé ; `validate_pool` valide ses compagnons. Le champion
/// fixé est retiré du pool s'il y figure.
///
/// # Errors
///
/// Champion fixé sans données, moins de deux compagnons, ou moins de deux viables.
pub fn optimal_duo_for_champion(
    matrix: &MatchupMatrix,
    evaluator: &PoolEvaluator<'_>,
    fixed: ChampionId,
    fixed_has_data: bool,
    champion_pool: &[ChampionId],
    validate_pool: ValidatePool<'_>,
) -> Result<TrioResult, TrioError> {
    if !fixed_has_data {
        let name = matrix.name(fixed).unwrap_or_default().to_owned();
        return Err(TrioError::FixedWithoutData(name));
    }
    let available: Vec<ChampionId> = champion_pool
        .iter()
        .copied()
        .filter(|&c| c != fixed)
        .collect();
    if available.len() < 2 {
        return Err(TrioError::CompanionPoolTooSmall);
    }
    let viable = validate_pool(&available);
    if viable.len() < 2 {
        return Err(TrioError::TooFewCompanions(viable.len()));
    }
    let duo = find_optimal_counterpick_duo(evaluator, &viable, fixed)?;
    Ok(TrioResult {
        champions: [fixed, duo.best[0], duo.best[1]],
        total_score: duo.total_score,
        blind_ranking: Vec::new(),
        duo_rankings: duo.rankings,
    })
}
