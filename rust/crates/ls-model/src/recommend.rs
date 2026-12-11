//! Recommandations de champions pour une draft (`analysis/recommendations.py`).
//!
//! `draft_simple` (version interactive historique) n'est pas portée : elle lit l'entrée standard,
//! sa première itération lève un `NameError` (`analysis_analysis_config`) et personne ne l'appelle.
//! Le mélange avec un `DraftScorer` (`src/draft`, phase 4) est une fermeture facultative.

use std::cmp::Ordering;

use ls_domain::config::analysis::MIN_GAMES_COMPETITIVE;
use ls_domain::{ChampionId, Role};

use crate::matrix::MatchupMatrix;
use crate::scoring::{ChampionScorer, ScoreContext};

/// Score final d'un champion à partir de son score de matchup (`DraftScorer.final_score` avec le
/// score de synergie du champion).
pub type FinalScore<'a> = &'a dyn Fn(ChampionId, f64) -> f64;

/// Moteur de recommandations : matrice, scorer et mélange facultatif.
pub struct RecommendationEngine<'a> {
    matrix: &'a MatchupMatrix,
    scorer: &'a ChampionScorer<'a>,
    final_score: Option<FinalScore<'a>>,
}

/// Recommandations triées, avec le nombre de champions écartés faute de données.
#[derive(Debug, Clone, PartialEq)]
pub struct Recommendations {
    /// `(champion, avantage en points)`, meilleur d'abord.
    pub scores: Vec<(ChampionId, f64)>,
    /// Champions sous `MIN_GAMES_COMPETITIVE` parties.
    pub skipped_low_data: usize,
}

impl<'a> RecommendationEngine<'a> {
    /// Moteur sur `scorer`. `final_score` : mélange avec la synergie du camp allié ; `None` =
    /// classement sur les matchups seuls.
    #[must_use]
    pub fn new(
        matrix: &'a MatchupMatrix,
        scorer: &'a ChampionScorer<'a>,
        final_score: Option<FinalScore<'a>>,
    ) -> Self {
        Self {
            matrix,
            scorer,
            final_score,
        }
    }

    /// Recommandations de `champion_pool` contre `enemy_team` (`calculate_and_display_recommendations`
    /// sans l'affichage ; le pool par défaut du Python est à fournir par l'appelant). Les champions
    /// déjà pickés ou bannis sont ignorés. Égalité de score : l'ordre du pool (tri stable).
    #[must_use]
    pub fn calculate_recommendations(
        &self,
        enemy_team: &[ChampionId],
        ally_team: &[ChampionId],
        champion_pool: &[ChampionId],
        banned_champions: &[ChampionId],
        lane: Option<Role>,
    ) -> Recommendations {
        let mut scores = Vec::new();
        let mut skipped_low_data = 0;
        for &champion in champion_pool {
            if enemy_team.contains(&champion)
                || ally_team.contains(&champion)
                || banned_champions.contains(&champion)
            {
                continue;
            }
            let matchups = self.matrix.matchups_of(champion, lane);
            let total_games: i64 = matchups.iter().map(|m| m.games).sum();
            if total_games < MIN_GAMES_COMPETITIVE {
                skipped_low_data += 1;
                continue;
            }
            let matchup_score = self.scorer.score_against_team(
                &matchups,
                &ScoreContext {
                    champion: Some(champion),
                    team: enemy_team,
                    lane,
                    ..ScoreContext::default()
                },
            );
            let score = self
                .final_score
                .map_or(matchup_score, |blend| blend(champion, matchup_score));
            scores.push((champion, score));
        }
        scores.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal));
        Recommendations {
            scores,
            skipped_low_data,
        }
    }
}
