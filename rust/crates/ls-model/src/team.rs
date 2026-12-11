//! Analyse et comparaison de deux compositions complètes (`analysis/team_analysis.py`).
//!
//! Le Python imprimait ; [`analyze_teams`] rend un [`TeamAnalysis`]. `analyze_teams_interactive`
//! (`input()`) n'est pas portée.

use ls_domain::ChampionId;

use crate::matrix::MatchupMatrix;
use crate::scoring::{ChampionScorer, ScoreContext, calculate_team_winrate};

/// Écart de winrate d'équipe à partir duquel l'avantage est « fort ».
const STRONG_DIFF: f64 = 10.0;

/// Écart à partir duquel l'avantage est « modéré ».
const MODERATE_DIFF: f64 = 5.0;

/// Écart à partir duquel l'avantage est « léger ».
const SMALL_DIFF: f64 = 2.0;

/// Niveau de confiance du pronostic, selon l'écart de winrate d'équipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    /// Écart d'au moins 10 points.
    Strong,
    /// Au moins 5 points.
    Moderate,
    /// Au moins 2 points.
    Small,
    /// Moins de 2 points.
    VeryClose,
}

/// Une équipe analysée.
#[derive(Debug, Clone, PartialEq)]
pub struct TeamSide {
    /// `(champion, avantage en points depuis 50 %)`, dans l'ordre de l'équipe.
    pub advantages: Vec<(ChampionId, f64)>,
    /// Winrate d'équipe avant normalisation, en %.
    pub raw_winrate: f64,
    /// Winrate d'équipe normalisé pour que les deux équipes somment 100 %.
    pub team_winrate: f64,
}

/// Comparaison de deux équipes.
#[derive(Debug, Clone, PartialEq)]
pub struct TeamAnalysis {
    /// Équipe 1.
    pub team1: TeamSide,
    /// Équipe 2.
    pub team2: TeamSide,
    /// `team1.team_winrate − team2.team_winrate`.
    pub team_diff: f64,
    /// Confiance du pronostic.
    pub confidence: Confidence,
}

/// Avantage de chaque champion de `team` contre `opponents`, toutes lanes (`scores1`/`scores2`).
fn advantages(
    matrix: &MatchupMatrix,
    scorer: &ChampionScorer<'_>,
    team: &[ChampionId],
    opponents: &[ChampionId],
) -> Vec<(ChampionId, f64)> {
    team.iter()
        .map(|&champion| {
            let matchups = matrix.matchups_of(champion, None);
            let ctx = ScoreContext {
                champion: Some(champion),
                team: opponents,
                ..ScoreContext::default()
            };
            (champion, scorer.score_against_team(&matchups, &ctx))
        })
        .collect()
}

/// Compare deux compositions : avantage de chaque champion, winrate d'équipe par somme de
/// log-odds, normalisation à 100 % et niveau de confiance (`TeamAnalyzer.analyze_teams`).
#[must_use]
pub fn analyze_teams(
    matrix: &MatchupMatrix,
    scorer: &ChampionScorer<'_>,
    team1: &[ChampionId],
    team2: &[ChampionId],
) -> TeamAnalysis {
    let scores1 = advantages(matrix, scorer, team1, team2);
    let scores2 = advantages(matrix, scorer, team2, team1);
    // Un avantage est en points depuis 50 % : winrate = 50 + avantage.
    let raw1 = calculate_team_winrate(&scores1.iter().map(|&(_, a)| 50.0 + a).collect::<Vec<_>>());
    let raw2 = calculate_team_winrate(&scores2.iter().map(|&(_, a)| 50.0 + a).collect::<Vec<_>>());
    let total = raw1 + raw2;
    let (norm1, norm2) = if total > 0.0 {
        (raw1 / total * 100.0, raw2 / total * 100.0)
    } else {
        (50.0, 50.0)
    };
    let team_diff = norm1 - norm2;
    let gap = team_diff.abs();
    let confidence = if gap >= STRONG_DIFF {
        Confidence::Strong
    } else if gap >= MODERATE_DIFF {
        Confidence::Moderate
    } else if gap >= SMALL_DIFF {
        Confidence::Small
    } else {
        Confidence::VeryClose
    };
    TeamAnalysis {
        team1: TeamSide {
            advantages: scores1,
            raw_winrate: raw1,
            team_winrate: norm1,
        },
        team2: TeamSide {
            advantages: scores2,
            raw_winrate: raw2,
            team_winrate: norm2,
        },
        team_diff,
        confidence,
    }
}
