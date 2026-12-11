//! Tier list d'un pool (`analysis/tier_list.py`) : un seul critère mesuré par type d'analyse
//! (SPEC-18), normalisé sur tous les champions du poste pour que les scores soient comparables d'un
//! pool à l'autre.
//!
//! - blind : le winrate de poste rétréci ;
//! - contre-pick : le gain moyen quand on ne joue le champion que contre les ennemis où il bat la
//!   moyenne, pondérés par leur popularité (`counter_value` avec plancher à 0).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::str::FromStr;

use ls_db::Db;
use ls_db::repo::reference::list_champion_scores;
use ls_domain::config::analysis::{ALL_LANES_KEY, TIER_THRESHOLDS};
use ls_domain::{ChampionId, Role};

use crate::ModelError;
use crate::game_eval::GameEvaluator;
use crate::matrix::MatchupMatrix;
use crate::pool::value::PoolEvaluator;
use crate::shrink::shrunk_lane_winrates;

/// Écart ajouté de part et d'autre quand tous les champions ont la même valeur.
const FLAT_MARGIN: f64 = 0.05;

/// Type d'analyse d'une tier list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisType {
    /// `"blind_pick"` : winrate de poste rétréci.
    BlindPick,
    /// `"counter_pick"` : gain moyen en contre-pick.
    CounterPick,
}

/// Type d'analyse inconnu.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Unknown analysis type: {0}")]
pub struct UnknownAnalysisType(pub String);

impl FromStr for AnalysisType {
    type Err = UnknownAnalysisType;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "blind_pick" => Ok(AnalysisType::BlindPick),
            "counter_pick" => Ok(AnalysisType::CounterPick),
            other => Err(UnknownAnalysisType(other.to_owned())),
        }
    }
}

impl AnalysisType {
    /// Nom de la mesure dans les métriques d'une entrée (`lane_winrate` ou `counter_gain`).
    #[must_use]
    pub fn metric(self) -> &'static str {
        match self {
            AnalysisType::BlindPick => "lane_winrate",
            AnalysisType::CounterPick => "counter_gain",
        }
    }
}

/// Une ligne de tier list.
#[derive(Debug, Clone, PartialEq)]
pub struct TierEntry {
    /// Champion du pool.
    pub champion: ChampionId,
    /// `"S"`, `"A"`, `"B"` ou `"C"`.
    pub tier: &'static str,
    /// Score de 0 à 100 (`final_score`).
    pub score: f64,
    /// Valeur normalisée, entre 0 et 1 (`avg_performance_norm`).
    pub normalized: f64,
    /// Valeur brute de la mesure ([`AnalysisType::metric`]).
    pub value: f64,
}

/// Champions qui ont des scores sur `lane` dans `champion_scores` (`get_all_champion_scores`) :
/// ceux sur lesquels la tier list se normalise. `None` : le périmètre toutes lanes.
///
/// # Errors
///
/// Erreur de lecture de la base, ou identifiant hors domaine.
pub async fn scored_champions(db: &Db, lane: Option<Role>) -> Result<Vec<ChampionId>, ModelError> {
    let scope = lane.map_or(ALL_LANES_KEY, Role::as_str);
    list_champion_scores(db)
        .await?
        .into_iter()
        .filter(|row| row.scope == scope)
        .map(|row| {
            u32::try_from(row.champion_id)
                .map(ChampionId)
                .map_err(|_| ModelError::InvalidRow(format!("champion {}", row.champion_id)))
        })
        .collect()
}

/// Tier list de `champion_pool` sur `lane`, score décroissant (`generate_tier_list`).
/// `lane_champions` : les champions du poste ([`scored_champions`]), qui bornent la normalisation.
/// Un champion du pool sans valeur est ignoré ; vide sans champion de poste ni mesure. Égalité de
/// score : l'ordre du pool (tri stable, comme le Python).
#[must_use]
pub fn generate_tier_list(
    matrix: &MatchupMatrix,
    evaluator: &GameEvaluator,
    lane_champions: &[ChampionId],
    champion_pool: &[ChampionId],
    analysis: AnalysisType,
    lane: Option<Role>,
) -> Vec<TierEntry> {
    let raw: HashMap<ChampionId, f64> = match analysis {
        AnalysisType::BlindPick => {
            let winrates: HashMap<ChampionId, f64> =
                shrunk_lane_winrates(matrix, lane).into_iter().collect();
            lane_champions
                .iter()
                .filter_map(|c| winrates.get(c).map(|&w| (*c, w)))
                .collect()
        }
        AnalysisType::CounterPick => {
            let pool_evaluator = PoolEvaluator::new(matrix, evaluator, lane);
            lane_champions
                .iter()
                .map(|&c| (c, pool_evaluator.counter_value(&[c], Some(0.0))))
                .collect()
        }
    };
    if lane_champions.is_empty() || raw.is_empty() {
        return Vec::new();
    }
    let mut low = raw.values().copied().fold(f64::INFINITY, f64::min);
    let mut high = raw.values().copied().fold(f64::NEG_INFINITY, f64::max);
    #[allow(clippy::float_cmp)]
    if high == low {
        (low, high) = (low - FLAT_MARGIN, high + FLAT_MARGIN);
    }
    let mut results: Vec<TierEntry> = champion_pool
        .iter()
        .filter_map(|&champion| {
            let value = *raw.get(&champion)?;
            let normalized = ((value - low) / (high - low)).clamp(0.0, 1.0);
            let score = normalized * 100.0;
            let tier = TIER_THRESHOLDS
                .iter()
                .take(TIER_THRESHOLDS.len() - 1)
                .find(|&&(_, threshold)| score >= threshold)
                .map_or(TIER_THRESHOLDS[TIER_THRESHOLDS.len() - 1].0, |&(t, _)| t);
            Some(TierEntry {
                champion,
                tier,
                score,
                normalized,
                value,
            })
        })
        .collect();
    results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(Ordering::Equal));
    results
}
