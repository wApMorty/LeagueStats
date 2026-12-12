//! Après-partie : écran de fin, capture, rang, constats (tâche 355).

use std::sync::Arc;
use std::time::Duration;

use ls_domain::config::lcu::POLL_INTERVAL_S;
use ls_lcu::Lcu;
use ls_scrape::source::Source;

use crate::shared::Shared;
use crate::supervise::Step;

/// Ce que l'après-partie annonce.
#[derive(Debug, Clone, PartialEq)]
pub enum PostGameEvent {
    /// Une prédiction a reçu l'issue de sa partie.
    Outcome {
        /// Identifiant de la prédiction.
        prediction_id: i64,
        /// Identifiant de la partie.
        game_id: i64,
        /// Victoire.
        win: bool,
        /// Probabilité de victoire prédite.
        probability: f64,
    },
    /// Une partie vient d'être rangée (`game_captured`).
    Captured {
        /// Identifiant de la partie.
        game_id: i64,
    },
    /// La photo de rang d'une partie vient d'être rangée (`rank_captured`).
    Rank {
        /// Identifiant de la partie.
        game_id: i64,
    },
    /// Lignes à montrer : axes jugés, proposition, bilan, avis de calibration.
    Report(Vec<String>),
}

/// Après-partie (`GameCapture` et `PostGameWatcher`).
pub struct PostGame<L, S> {
    shared: Arc<Shared>,
    lcu: Arc<L>,
    source: Arc<S>,
}

impl<L: Lcu, S: Source> PostGame<L, S> {
    /// Tâche neuve ; `lcu` cède la main à la draft, `source` sert les pages `OneTricks` des objectifs.
    #[must_use]
    pub fn new(shared: Arc<Shared>, lcu: Arc<L>, source: Arc<S>) -> Self {
        Self {
            shared,
            lcu,
            source,
        }
    }
}

impl<L: Lcu + 'static, S: Source + Send + 'static> Step for PostGame<L, S> {
    fn name(&self) -> &'static str {
        "après-partie"
    }

    async fn step(&mut self) -> Duration {
        let _ = (&self.shared, &self.lcu, &self.source);
        Duration::from_secs_f64(POLL_INTERVAL_S)
    }
}
