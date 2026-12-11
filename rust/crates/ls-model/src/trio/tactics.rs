//! Analyse tactique et de couverture d'un trio résolu (`analysis/trio_tactics.py`).
//!
//! Le Python imprimait ; ici [`analyze`] rend un [`TacticalAnalysis`] (l'affichage revient à
//! `ls-ui`, phase 6).
//!
//! Bug Python corrigé côté Rust (ADR-005) : dans `analyze()`, la section « WEAK AGAINST » itérait
//! sur des tuples `(ennemi, delta2)` en lisant `m.winrate`, ce qui levait toujours une
//! `AttributeError` avalée par le `except Exception` : ni « WEAK AGAINST » ni « NEUTRAL MATCHUPS »
//! n'étaient jamais imprimés. Ici, les pires matchups sont ceux dont le `delta2` est négatif, comme
//! le commentaire du Python l'annonce.

use std::cmp::Ordering;
use std::collections::HashMap;

use ls_domain::{ChampionId, Role};

use crate::matrix::MatchupMatrix;
use crate::pool::tree::sort_name;

/// Parties minimales d'un matchup pour entrer dans l'analyse d'un champion.
const MIN_MATCHUP_GAMES: i64 = 200;

/// Matchups forts (et faibles) retenus par champion.
const SHOWN: usize = 5;

/// Matchups examinés en bas du classement pour les faiblesses.
const WEAK_WINDOW: usize = 10;

/// Pires réponses détaillées dans la couverture.
const DIFFICULT_SHOWN: usize = 3;

/// Fourchette de delta2 d'un matchup « neutre » : `-1 <= delta2 <= 1`.
const NEUTRAL_BOUND: f64 = 1.0;

/// Seuil de delta2 d'un contre « excellent » dans la couverture.
const EXCELLENT_COUNTER: f64 = 2.0;

/// Seuil de delta2 d'un contre « bon » dans la couverture.
const GOOD_COUNTER: f64 = 1.0;

/// Analyse d'un champion du trio. Un champion sans matchup d'au moins 200 parties n'a pas
/// d'entrée (le Python n'en imprimait aucune).
#[derive(Debug, Clone, PartialEq)]
pub struct ChampionTactics {
    /// Champion analysé.
    pub champion: ChampionId,
    /// Les cinq meilleurs matchups `(ennemi, delta2)`, meilleur d'abord.
    pub strong_against: Vec<(ChampionId, f64)>,
    /// Jusqu'à cinq matchups négatifs parmi les dix pires, pire d'abord.
    pub weak_against: Vec<(ChampionId, f64)>,
    /// Matchups avec `-1 <= delta2 <= 1`.
    pub neutral_count: usize,
}

/// Jugement global sur la couverture du pool (`DRAFT RECOMMENDATIONS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverageLevel {
    /// 85 % ou plus : très peu de trous.
    Excellent,
    /// 70 % ou plus : trous mineurs.
    Good,
    /// 50 % ou plus : correct, à étoffer.
    Decent,
    /// Moins de 50 % : trous importants.
    Gaps,
}

/// Ce que couvre le trio parmi tous les champions.
#[derive(Debug, Clone, PartialEq)]
pub struct CoverageAnalysis {
    /// Nombre de champions de la base.
    pub total_enemies: usize,
    /// Champions face auxquels le trio a au moins un matchup.
    pub covered: usize,
    /// `covered / total_enemies · 100` (0 sans champion).
    pub coverage_percent: f64,
    /// Champions dont le meilleur contre a `delta2 >= 2`.
    pub excellent: usize,
    /// `1 <= delta2 < 2`.
    pub good: usize,
    /// `0 <= delta2 < 1`.
    pub decent: usize,
    /// `delta2 < 0`.
    pub struggling: usize,
    /// Les trois pires `(ennemi, meilleur contre, delta2)` parmi les champions en difficulté.
    pub difficult: Vec<(ChampionId, ChampionId, f64)>,
    /// Champions sans aucun matchup avec le trio.
    pub uncovered: Vec<ChampionId>,
    /// Jugement sur `coverage_percent`.
    pub level: CoverageLevel,
    /// Le pool favorise le contre-pick (`excellent > struggling`).
    pub aggressive: bool,
}

/// Analyse tactique d'un trio.
#[derive(Debug, Clone, PartialEq)]
pub struct TacticalAnalysis {
    /// Trio analysé : blind, puis les deux contre-picks.
    pub trio: [ChampionId; 3],
    /// Un élément par champion qui a des matchups exploitables, dans l'ordre du trio.
    pub champions: Vec<ChampionTactics>,
    /// Couverture du trio.
    pub coverage: CoverageAnalysis,
}

/// Compare deux `(ennemi, delta2)` : delta2 décroissant, égalité par nom sans casse.
fn by_delta2_desc(matrix: &MatchupMatrix, a: (ChampionId, f64), b: (ChampionId, f64)) -> Ordering {
    b.1.partial_cmp(&a.1)
        .unwrap_or(Ordering::Equal)
        .then_with(|| sort_name(matrix, a.0).cmp(&sort_name(matrix, b.0)))
}

/// Analyse tactique de `trio` sur `lane` (`TrioTacticsReporter.analyze`). `None` : toutes lanes.
#[must_use]
pub fn analyze(
    matrix: &MatchupMatrix,
    trio: [ChampionId; 3],
    lane: Option<Role>,
) -> TacticalAnalysis {
    let matchups: Vec<_> = trio.iter().map(|&c| matrix.matchups_of(c, lane)).collect();
    let mut champions = Vec::new();
    for (&champion, rows) in trio.iter().zip(&matchups) {
        let mut valid: Vec<(ChampionId, f64)> = rows
            .iter()
            .filter(|m| m.games >= MIN_MATCHUP_GAMES)
            .map(|m| (m.peer, m.delta2))
            .collect();
        if valid.is_empty() {
            continue;
        }
        valid.sort_by(|&a, &b| by_delta2_desc(matrix, a, b));
        let mut weak: Vec<(ChampionId, f64)> = valid[valid.len().saturating_sub(WEAK_WINDOW)..]
            .iter()
            .copied()
            .filter(|&(_, delta2)| delta2 < 0.0)
            .collect();
        weak.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal));
        weak.truncate(SHOWN);
        champions.push(ChampionTactics {
            champion,
            strong_against: valid.iter().copied().take(SHOWN).collect(),
            weak_against: weak,
            neutral_count: valid
                .iter()
                .filter(|&&(_, d)| (-NEUTRAL_BOUND..=NEUTRAL_BOUND).contains(&d))
                .count(),
        });
    }
    TacticalAnalysis {
        trio,
        champions,
        coverage: analyze_coverage(matrix, trio, &matchups),
    }
}

/// Ce que couvre le trio parmi tous les champions de la base (`_analyze_coverage`).
fn analyze_coverage(
    matrix: &MatchupMatrix,
    trio: [ChampionId; 3],
    matchups: &[Vec<crate::aggregate::PairStats>],
) -> CoverageAnalysis {
    let by_enemy: Vec<HashMap<ChampionId, f64>> = matchups
        .iter()
        .map(|rows| rows.iter().map(|m| (m.peer, m.delta2)).collect())
        .collect();
    // (ennemi, meilleur contre, delta2) des champions couverts, dans l'ordre des champions.
    let mut covered: Vec<(ChampionId, ChampionId, f64)> = Vec::new();
    let mut uncovered = Vec::new();
    let mut total_enemies = 0_usize;
    for (enemy, _) in matrix.champions() {
        total_enemies += 1;
        let mut best: Option<(ChampionId, f64)> = None;
        for (&ours, table) in trio.iter().zip(&by_enemy) {
            if let Some(&delta2) = table.get(&enemy)
                && best.is_none_or(|(_, current)| delta2 > current)
            {
                best = Some((ours, delta2));
            }
        }
        match best {
            Some((counter, delta2)) => covered.push((enemy, counter, delta2)),
            None => uncovered.push(enemy),
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let coverage_percent = if total_enemies == 0 {
        0.0
    } else {
        covered.len() as f64 / total_enemies as f64 * 100.0
    };
    let count = |keep: fn(f64) -> bool| covered.iter().filter(|&&(_, _, d)| keep(d)).count();
    let excellent = count(|d| d >= EXCELLENT_COUNTER);
    let good = count(|d| (GOOD_COUNTER..EXCELLENT_COUNTER).contains(&d));
    let decent = count(|d| (0.0..GOOD_COUNTER).contains(&d));
    let struggling = count(|d| d < 0.0);
    let mut difficult: Vec<_> = covered
        .iter()
        .copied()
        .filter(|&(_, _, d)| d < 0.0)
        .collect();
    difficult.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(Ordering::Equal));
    difficult.truncate(DIFFICULT_SHOWN);
    let level = if coverage_percent >= 85.0 {
        CoverageLevel::Excellent
    } else if coverage_percent >= 70.0 {
        CoverageLevel::Good
    } else if coverage_percent >= 50.0 {
        CoverageLevel::Decent
    } else {
        CoverageLevel::Gaps
    };
    CoverageAnalysis {
        total_enemies,
        covered: covered.len(),
        coverage_percent,
        excellent,
        good,
        decent,
        struggling,
        difficult,
        uncovered,
        level,
        aggressive: excellent > struggling,
    }
}
