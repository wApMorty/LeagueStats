//! Vérification des postes en partie (`draft/reality_check.py`, SPEC-27) : les postes prédits en draft
//! sont confrontés à ceux de la Live Client API ; un écart recalcule le face-à-face et la build.

use std::collections::BTreeMap;

use ls_domain::config::draft::{REALITY_MAX_CORRECTIONS, REALITY_STABLE_S};
use ls_domain::{ChampionId, Role};
use ls_draft::final_analysis::FinalAnalysis;
use ls_draft::loadout::target::{Target, direct_opponent};
use ls_draft::reality::{Comparison, RosterEntry, compare, real_lanes, resolve_champions};
use ls_draft::state::DraftState;
use ls_lcu::Lcu;
use ls_scrape::source::Source;
use serde_json::{Value, json};

use crate::draft::Setup;
use crate::ingame::LiveState;
use crate::monitor::Monitor;

/// Ce qui a déjà été relevé et corrigé dans cette partie.
#[derive(Debug, Default)]
pub(crate) struct Reality {
    /// Dernier relevé vu.
    seen: Vec<RosterEntry>,
    /// Temps de jeu depuis lequel il n'a pas changé.
    since: f64,
    /// Postes réels déjà traités.
    done: Option<BTreeMap<ChampionId, Role>>,
    corrections: u32,
    /// Analyse de la draft, avant la première correction.
    original: Option<FinalAnalysis>,
}

/// Poste en français, pour l'alerte et l'écran.
fn french(role: Role) -> &'static str {
    match role {
        Role::Top => "haut",
        Role::Jungle => "jungle",
        Role::Middle => "milieu",
        Role::Bottom => "bas",
        Role::Support => "support",
    }
}

impl<L: Lcu + 'static, S: Source + Send + 'static> Monitor<L, S> {
    /// Un tour en partie : attend que le relevé des postes soit stable `REALITY_STABLE_S`, puis le
    /// vérifie, une fois par relevé différent.
    pub(crate) async fn check_reality(&mut self) {
        let Some(setup) = self.draft.setup.clone().filter(|_| self.draft.complete) else {
            return;
        };
        let live = self.shared.ingame.borrow().as_ref().and_then(|game| {
            let playing = game.state == LiveState::Live && !game.roster.is_empty();
            playing.then(|| (game.roster.clone(), game.game_time))
        });
        let Some((roster, time)) = live else {
            return;
        };
        let reality = &mut self.draft.reality;
        if roster != reality.seen {
            (reality.seen, reality.since) = (roster, time);
            return;
        }
        if time - reality.since < REALITY_STABLE_S {
            return;
        }
        let picks = self.draft.last.all_picks();
        let names: Vec<(ChampionId, String)> =
            picks.iter().map(|&id| (id, setup.name(id))).collect();
        let real = real_lanes(&resolve_champions(&roster, &names));
        if reality.done.as_ref() == Some(&real) {
            return;
        }
        reality.done = Some(real.clone());

        let inferred = &self.draft.last.inferred_roles;
        let predicted: Vec<(ChampionId, Role)> = picks
            .iter()
            .filter_map(|id| Some((*id, *inferred.get(id)?)))
            .collect();
        let result = compare(&predicted, &real);
        if result.mismatches.is_empty() {
            self.confirm_lanes(&setup, &result, time).await;
        } else {
            self.correct_lanes(&setup, &real, &result, time).await;
        }
    }

    /// Aucun écart : l'analyse reste, avec le constat à côté. Après une correction, un relevé redevenu
    /// conforme rend l'analyse et la build d'origine ; un relevé devenu partiel garde la correction, la
    /// seule lecture certaine.
    async fn confirm_lanes(&mut self, setup: &Setup, result: &Comparison, time: f64) {
        let complete = result.checked > 0 && result.unverified.is_empty();
        let mut analysis = self.draft.published.clone();
        if self.draft.reality.original.is_some() {
            if !complete {
                return;
            }
            analysis = self.draft.reality.original.take();
            let state = self.draft.last.clone();
            self.retarget_to(setup, &state).await;
        }
        if let Some(mut analysis) = analysis {
            analysis.reality = Some(json!({
                "state": if complete { "ok" } else { "partial" },
                "checked": result.checked,
                "mismatches": [],
                "at": time,
            }));
            self.publish_final(analysis);
        }
    }

    /// Écarts : recalcule le face-à-face et la build avec les postes réels, puis republie.
    async fn correct_lanes(
        &mut self,
        setup: &Setup,
        real: &BTreeMap<ChampionId, Role>,
        result: &Comparison,
        time: f64,
    ) {
        let mismatches = result.mismatches.iter();
        let shown: Vec<(String, &str, &str)> = mismatches
            .map(|m| {
                (
                    setup.name(m.champion_id),
                    french(m.predicted),
                    french(m.real),
                )
            })
            .collect();
        let listed: Vec<String> = shown
            .iter()
            .map(|(champion, predicted, real)| format!("{champion} {predicted} -> {real}"))
            .collect();
        let listed = listed.join(", ");
        self.shared
            .alert(format!("Postes corrigés en partie : {listed}"));
        if self.draft.reality.corrections >= REALITY_MAX_CORRECTIONS {
            tracing::info!("[INFO] Face-à-face conservé : limite de corrections atteinte");
            return;
        }
        self.draft.reality.corrections += 1;
        if self.draft.reality.original.is_none() {
            let published = &self.draft.published;
            self.draft.reality.original.clone_from(published);
        }
        let mut state = self.draft.last.clone();
        state.inferred_roles.extend(real);
        let rebuilt = self.retarget_to(setup, &state).await;
        let lanes = state.inferred_roles.clone();
        let mut analysis = self.final_analysis(setup, &state, &lanes).await;
        let mismatches: Vec<Value> = shown
            .iter()
            .map(|(champion, predicted, real)| {
                json!({"champion": champion, "predicted": predicted, "real": real})
            })
            .collect();
        analysis.reality = Some(json!({
            "state": "corrected",
            "checked": result.checked,
            "mismatches": mismatches,
            "build": rebuilt,
            "at": time,
        }));
        self.publish_final(analysis);
    }

    /// Build de mon champion aux postes de `state` ; faux si elle n'a pas été recalculée.
    async fn retarget_to(&mut self, setup: &Setup, state: &DraftState) -> bool {
        let Some(champion) = self.draft.loadout.champion() else {
            return false;
        };
        let Some(&lane) = state.inferred_roles.get(&champion) else {
            return false;
        };
        let target = Target {
            champion,
            lane: Some(lane),
            opponent: direct_opponent(state, Some(lane)),
        };
        self.retarget_loadout(setup, target).await
    }
}
