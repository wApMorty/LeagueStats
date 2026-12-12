//! Partie en cours, lue dans la Live Client API (tâche 356).

use std::sync::Arc;
use std::time::Duration;

use ls_domain::config::lcu::INGAME_IDLE_POLL_S;
use ls_draft::reality::RosterEntry;
use ls_lcu::Lcu;
use serde::Serialize;
use serde_json::Value;

use crate::shared::Shared;
use crate::supervise::Step;

/// Où en est la partie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LiveState {
    /// Hors partie.
    Idle,
    /// En partie.
    Live,
    /// Partie finie, sa dernière lecture reste affichée.
    Ended,
}

/// État de la partie en cours (sujet `ingame` du Python).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InGame {
    /// Où en est la partie.
    pub state: LiveState,
    /// Temps de jeu, en secondes.
    pub game_time: f64,
    /// Probabilité de victoire ; `None` sans modèle.
    pub p: Option<f64>,
    /// Sa variation récente.
    pub delta: Option<f64>,
    /// Courbe : (temps de jeu, probabilité).
    pub series: Vec<(f64, f64)>,
    /// Objectifs pris.
    pub objectives: Vec<Objective>,
    /// Ce que l'écran affiche du joueur.
    pub me: Option<Value>,
    /// Les dix champions et leur poste, sans identité de joueur.
    pub roster: Vec<RosterEntry>,
}

/// Un objectif pris.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Objective {
    /// Temps de jeu, en secondes.
    pub t: f64,
    /// `dragon`, `herald`, `baron`, `turret` ou `inhibitor`.
    pub kind: &'static str,
    /// `ORDER` ou `CHAOS`, si l'équipe est connue.
    pub team: Option<String>,
}

/// Suiveur de la partie (`LiveGame`).
pub struct LiveGame<L> {
    shared: Arc<Shared>,
    lcu: Arc<L>,
}

impl<L: Lcu> LiveGame<L> {
    /// Suiveur neuf.
    #[must_use]
    pub fn new(shared: Arc<Shared>, lcu: Arc<L>) -> Self {
        Self { shared, lcu }
    }
}

impl<L: Lcu + 'static> Step for LiveGame<L> {
    fn name(&self) -> &'static str {
        "partie en cours"
    }

    async fn step(&mut self) -> Duration {
        let _ = (&self.shared, &self.lcu);
        Duration::from_secs_f64(INGAME_IDLE_POLL_S)
    }
}
