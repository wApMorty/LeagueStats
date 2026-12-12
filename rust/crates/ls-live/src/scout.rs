//! Éclaireur des joueurs en partie (tâche 356).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use ls_domain::config::lcu::POLL_INTERVAL_S;
use ls_lcu::Lcu;
use ls_model::winprob::form::Form;

use crate::shared::Shared;
use crate::supervise::Step;

/// Un joueur de la partie en cours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    /// Identifiant Riot.
    pub puuid: String,
    /// Son champion.
    pub champion_id: Option<i64>,
    /// 100 ou 200.
    pub team: i64,
}

/// Forme d'un joueur (`_Run.snapshot`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerForm {
    /// Son champion.
    pub champion_id: Option<i64>,
    /// 100 ou 200.
    pub team: i64,
    /// Son historique a répondu, ou échoué.
    pub ready: bool,
    /// Forme par fenêtre de parties (5, 10, 20).
    pub windows: BTreeMap<usize, Form>,
    /// Parties dont l'impact reste à lire.
    pub pending: usize,
    /// Son historique a échoué.
    pub failed: bool,
}

/// Forme des dix joueurs, par `puuid`.
pub type ScoutReport = BTreeMap<String, PlayerForm>;

/// Éclaireur (`Scout`, SPEC-33).
pub struct Scout<L> {
    shared: Arc<Shared>,
    lcu: Arc<L>,
}

impl<L: Lcu> Scout<L> {
    /// Éclaireur neuf ; démarre quand [`Shared::players`] donne dix joueurs.
    #[must_use]
    pub fn new(shared: Arc<Shared>, lcu: Arc<L>) -> Self {
        Self { shared, lcu }
    }
}

impl<L: Lcu + 'static> Step for Scout<L> {
    fn name(&self) -> &'static str {
        "éclaireur"
    }

    async fn step(&mut self) -> Duration {
        let _ = (&self.shared, &self.lcu);
        Duration::from_secs_f64(POLL_INTERVAL_S)
    }
}
