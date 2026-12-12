//! Survols automatiques : le champion conseillé et le ban conseillé (`draft/automation.py`,
//! `BanAdvisor.handle_auto_ban_hover`).

use ls_domain::ChampionId;
use ls_draft::blind_pick::best_blind_pick;
use ls_draft::recommend::Recommendation;
use ls_draft::state::DraftState;
use ls_draft::{bans, phases};
use ls_lcu::Lcu;
use ls_scrape::source::Source;

use crate::draft::Setup;
use crate::event::Event;
use crate::monitor::Monitor;

impl<L: Lcu + 'static, S: Source + Send + 'static> Monitor<L, S> {
    /// Entrée en champ select : survole le meilleur blind pick du pool, une fois par draft.
    pub(crate) async fn hover_blind_pick(&mut self, setup: &Setup, state: &DraftState) {
        if !setup.prefs.auto_hover || self.draft.first_hover_done || state.phase.is_empty() {
            return;
        }
        self.draft.first_hover_done = true;
        let banned: Vec<ChampionId> = state
            .ally_bans
            .iter()
            .chain(&state.enemy_bans)
            .copied()
            .collect();
        if let Some(best) = best_blind_pick(&setup.ctx, setup.lane, &banned) {
            self.hover(setup, best, "pick", "Meilleur blind pick").await;
            self.draft.last_pick = Some(best);
        }
    }

    /// Survole le n° 1 du classement à mon tour ou quand un pick ennemi tombe, si ce n'est pas déjà le
    /// dernier champion survolé.
    pub(crate) async fn hover_best(
        &mut self,
        setup: &Setup,
        state: &DraftState,
        recommendation: &Recommendation,
        enemy_changed: bool,
    ) {
        let Some(best) = recommendation.results.first().map(|r| r.champion) else {
            return;
        };
        if !setup.prefs.auto_hover || self.draft.last_pick == Some(best) {
            return;
        }
        let reason = if phases::is_player_turn(state) {
            "À vous de jouer"
        } else if enemy_changed {
            "Mise à jour d'un pick ennemi"
        } else {
            return;
        };
        self.hover(setup, best, "pick", reason).await;
        self.draft.last_pick = Some(best);
    }

    /// À mon tour de bannir : survole la pire menace encore disponible. Relu quand la draft change, et
    /// à chaque tour tant qu'aucun ban n'a été survolé.
    ///
    /// Le Python ne survolait jamais de ban : `_provide` sort avant d'y arriver tant qu'aucun pick
    /// n'est posé, soit pendant toute la phase de bans.
    pub(crate) async fn hover_ban(&mut self, setup: &Setup, state: &DraftState, changed: bool) {
        if !setup.prefs.auto_ban_hover
            || !phases::is_player_ban_turn(state)
            || (!changed && self.draft.last_ban.is_some())
        {
            return;
        }
        let models = setup.ctx.models();
        let (matrix, request) = (models.matrix, setup.ban_request());
        let worst = bans::recommendations(matrix, models.evaluator, &request, Some(state), 1);
        let Some(ban) = worst.first().map(|threat| threat.enemy) else {
            return;
        };
        if self.draft.last_ban != Some(ban)
            && self.hover(setup, ban, "ban", "Recommandation de ban").await
        {
            self.draft.last_ban = Some(ban);
        }
    }

    /// Survole `champion` dans le client et l'annonce ; faux si le client l'a refusé.
    async fn hover(
        &self,
        setup: &Setup,
        champion: ChampionId,
        action: &'static str,
        reason: &str,
    ) -> bool {
        let champion = setup.name(champion);
        if !self.lcu.hover_champion(&champion, action).await {
            tracing::warn!("[ALERTE] Survol de {champion} ({action}) refusé par le client");
            return false;
        }
        tracing::info!("[OK] {champion} survolé ({reason})");
        self.shared.publish(Event::Recommendation {
            champion,
            action,
            reason: reason.to_owned(),
        });
        true
    }
}
