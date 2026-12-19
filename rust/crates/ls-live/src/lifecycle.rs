//! Un tour de la boucle et le passage d'une partie à la suivante (`draft/lifecycle.py`).

use std::sync::Arc;

use ls_domain::config::lcu::{CHAMP_SELECT_EXIT_TICKS, READY_CHECK_REACCEPT_S};
use ls_draft::pool::load_prefs;
use ls_lcu::Lcu;
use ls_scrape::source::Source;
use serde_json::Value;

use crate::event::Event;
use crate::monitor::Monitor;
use crate::scout::Player;

impl<L: Lcu + 'static, S: Source + Send + 'static> Monitor<L, S> {
    /// Un tour : lit la phase, puis fait ce qu'elle demande. Aucune erreur n'en sort.
    pub async fn tick(&mut self) {
        let timer = Arc::clone(&self.timer);
        timer.begin();
        let phase = timer.time("phase", self.read_phase()).await;
        if phase.as_deref() == Some("ReadyCheck") {
            timer.time("ready_check", self.on_ready_check()).await;
        } else {
            self.accepted_ms = None;
        }
        if phase.as_deref() == Some("ChampSelect") {
            self.exit_ticks = 0;
            self.rearm_for_new_draft();
            let session = timer.time("champ_select", self.lcu.champ_select_session());
            if let Some(session) = session.await.value() {
                timer.time("draft", self.on_champ_select(&session)).await;
            }
        } else {
            self.outside_champ_select(phase.as_deref());
            if phase.as_deref() == Some("InProgress") {
                timer.time("reality_check", self.check_reality()).await;
                timer.time("scout", self.launch_scout()).await;
            }
        }
        timer.end(phase.as_deref());
    }

    /// Lit la phase du client et publie son changement.
    async fn read_phase(&mut self) -> Option<String> {
        let read = self.lcu.gameflow_phase().await;
        if self.tracker.observe(read.as_deref()) {
            let info = self.tracker.current().clone();
            self.shared.phase.send_replace(info.clone());
            self.shared.publish(Event::Phase(info));
        }
        self.tracker.current().phase.clone()
    }

    /// Partie trouvée : l'accepte si l'utilisateur l'a demandé, et de nouveau si le client la propose
    /// encore `READY_CHECK_REACCEPT_S` plus tard (une autre partie trouvée).
    ///
    /// Le Python ne retentait jamais une acceptation refusée avant la draft suivante, sa remise à zéro
    /// n'étant appelée qu'en `ReadyCheck` ; ici, le tour suivant retente.
    async fn on_ready_check(&mut self) {
        let recent = self
            .accepted_ms
            .is_some_and(|at| self.shared.clock.elapsed_s(at) <= READY_CHECK_REACCEPT_S);
        if recent {
            return;
        }
        match load_prefs(&self.shared.db).await {
            Ok(prefs) if prefs.auto_accept_queue => {}
            Ok(_) => return,
            Err(error) => {
                self.shared
                    .alert_once("réglages", format!("Réglages non lus ({error})"));
                return;
            }
        }
        if self.lcu.accept_ready_check().await {
            tracing::info!("[OK] Partie trouvée, file acceptée");
            self.accepted_ms = Some(self.shared.clock.now_ms());
        } else {
            tracing::warn!("[ALERTE] Partie trouvée, acceptation refusée par le client");
        }
    }

    /// Hors champ select : vide l'écran de draft au bout de `CHAMP_SELECT_EXIT_TICKS` tours (une requête
    /// ratée ressemble à une sortie), et remet l'état à zéro de retour au lobby.
    fn outside_champ_select(&mut self, phase: Option<&str>) {
        self.exit_ticks = self.exit_ticks.saturating_add(1);
        if self.exit_ticks == CHAMP_SELECT_EXIT_TICKS {
            self.shared.publish(Event::Draft(None));
        }
        let idle = matches!(phase, Some("Lobby" | "Matchmaking" | "None" | ""));
        if idle && self.draft.complete {
            self.reset_for_next_game();
        }
    }

    /// Nouvelle draft (esquive, ou partie finie sans que la boucle ait vu le lobby) : l'état de la
    /// précédente ne doit pas la rendre muette (SPEC-28).
    fn rearm_for_new_draft(&mut self) {
        let episode = self.tracker.draft_episode();
        if episode == self.episode {
            return;
        }
        self.episode = episode;
        self.reset_for_next_game();
        self.shared.builds.forget_refusals();
        self.shared.take_commands();
        let since = self.tracker.current().since_ms;
        self.timer.draft_seen(self.shared.clock.elapsed_s(since));
    }

    /// Oublie tout de la partie précédente : draft, analyse, éclaireur.
    fn reset_for_next_game(&mut self) {
        self.draft = crate::draft::Draft::default();
        self.accepted_ms = None;
        self.shared.players.send_replace(None);
        self.shared.publish(Event::Final(None));
    }

    /// En partie : donne les dix joueurs à l'éclaireur, une fois par partie (SPEC-33 §4.4). Session
    /// absente ou incomplète : rien, nouvel essai au tour suivant.
    async fn launch_scout(&mut self) {
        if self.shared.players.borrow().is_some() {
            return;
        }
        let Some(session) = self.lcu.gameflow_session().await.value() else {
            return;
        };
        if let Some(players) = ten_players(&session) {
            self.shared.players.send_replace(Some(players));
        }
    }
}

/// Les dix joueurs d'une session gameflow ; `None` s'il en manque un ou son `puuid`.
fn ten_players(session: &Value) -> Option<Vec<Player>> {
    let data = session.get("gameData")?;
    let mut players = Vec::new();
    for (key, team) in [("teamOne", 100), ("teamTwo", 200)] {
        for player in data.get(key)?.as_array()? {
            let puuid = player.get("puuid").and_then(Value::as_str)?;
            if puuid.is_empty() {
                return None;
            }
            players.push(Player {
                puuid: puuid.to_owned(),
                champion_id: player.get("championId").and_then(Value::as_i64),
                team,
            });
        }
    }
    (players.len() == 10).then_some(players)
}
