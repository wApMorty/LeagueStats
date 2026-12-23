//! Draft dans la boucle (`draft/lifecycle.py`, `recommendations.py`, `final_analysis.py`, parties non
//! pures) : contexte chargé à l'entrée, classement à chaque changement, instantané pour l'écran, analyse
//! et prédiction à la fin.

use std::collections::BTreeMap;
use std::sync::Arc;

use ls_db::repo::plans::list_game_plans;
use ls_db::repo::pools::list_pools;
use ls_db::repo::predictions::{NewPrediction, insert_prediction};
use ls_db::repo::settings::list_strategies;
use ls_domain::config::draft::SNAPSHOT_BAN_COUNT;
use ls_domain::{ChampionId, Role};
use ls_draft::bans::{self, BanRequest};
use ls_draft::final_analysis::{
    FinalAnalysis, FinalInput, PlanReport, build_final_analysis, build_plan, my_champion,
    plan_target, resolve_plan,
};
use ls_draft::parse::{assigned_positions, parse_session};
use ls_draft::pool::{Prefs, load_prefs};
use ls_draft::recommend::{Context, Recommendation, recommend};
use ls_draft::snapshot::{SnapshotInput, build_snapshot, display_name};
use ls_draft::state::DraftState;
use ls_draft::{DraftError, duel, phases, pick_advice, swap_advice};
use ls_lcu::Lcu;
use ls_model::bans::Threat;
use ls_model::blindability::{Blindability, compute_blindability};
use ls_model::lane_indices::load_indices;
use ls_scrape::source::Source;
use serde_json::Value;

use crate::account::{connected_account, played_account};
use crate::command::Command;
use crate::event::Event;
use crate::loadout::Loadout;
use crate::monitor::Monitor;
use crate::reality::Reality;
use crate::shared::Shared;

/// État de la draft en cours ; remis à neuf à chaque draft.
#[derive(Debug, Default)]
pub(crate) struct Draft {
    /// L'analyse de fin de draft est faite.
    pub(crate) complete: bool,
    /// Contexte de la draft, chargé à son premier tour.
    pub(crate) setup: Option<Arc<Setup>>,
    /// Dernier état lu.
    pub(crate) last: DraftState,
    /// Le premier survol est fait.
    pub(crate) first_hover_done: bool,
    /// Dernier champion survolé pour le pick.
    pub(crate) last_pick: Option<ChampionId>,
    /// Dernier champion survolé pour le ban.
    pub(crate) last_ban: Option<ChampionId>,
    /// Dernier classement avant mon pick : (champion, victoire prédite), n° 1 d'abord (SPEC-57).
    ranking: Vec<(ChampionId, f64)>,
    /// Dernier classement publié, et ce que l'écran montrait alors.
    shown: Option<(Recommendation, DraftState, Option<Value>)>,
    /// Postes corrigés à la main (`forced_roles`).
    forced_roles: BTreeMap<ChampionId, Role>,
    /// Build écrite dans le client.
    pub(crate) loadout: Loadout,
    /// Vérification des postes en partie.
    pub(crate) reality: Reality,
    /// Dernière analyse de fin de draft publiée.
    pub(crate) published: Option<FinalAnalysis>,
}

/// Ce qui ne change pas pendant une draft : données, pool du poste, préférences.
#[derive(Debug)]
pub(crate) struct Setup {
    pub(crate) ctx: Context,
    pub(crate) prefs: Prefs,
    /// Mon poste : celui de la file, sinon celui du pool.
    pub(crate) lane: Option<Role>,
    /// Bans précalculés du pool ; `None` pour un pool système.
    cached_bans: Option<Vec<Threat>>,
    /// Matrices des postes de la page Méta du poste, pour le conseil d'échange de place.
    roles: Blindability,
    /// Stratégies du sélecteur.
    strategies: Vec<String>,
}

impl Setup {
    async fn load(
        shared: &Shared,
        account: Option<i64>,
        position: Option<Role>,
    ) -> Result<Self, DraftError> {
        let db = &shared.db;
        let ctx = Context::load(db, account, position).await?;
        let declared = ctx.named_pool().and_then(|pool| pool.role);
        let name = ctx.named_pool().filter(|p| !p.system).map(|p| &p.name);
        let pools = list_pools(db).await?;
        let cached_bans = match pools.iter().find(|row| Some(&row.name) == name) {
            Some(row) => Some(bans::load_cached(db, row.id).await?),
            None => None,
        };
        let customs = list_strategies(db).await?;
        Ok(Self {
            prefs: load_prefs(db).await?,
            lane: position.or(declared),
            cached_bans,
            roles: compute_blindability(ctx.matrix()),
            strategies: ls_model::strategy::all_strategies(&[])
                .into_iter()
                .map(|strategy| strategy.name)
                .chain(customs.into_iter().map(|row| row.name))
                .collect(),
            ctx,
        })
    }

    /// Nom affiché d'un champion.
    pub(crate) fn name(&self, champion: ChampionId) -> String {
        display_name(self.ctx.matrix(), champion)
    }

    /// Ce que le conseil de ban lit du pool.
    pub(crate) fn ban_request(&self) -> BanRequest<'_> {
        BanRequest {
            pool: self.ctx.pool(),
            pool_lane: self.lane,
            declared_lane: self.ctx.named_pool().and_then(|pool| pool.role),
            cached: self.cached_bans.as_deref(),
        }
    }
}

impl<L: Lcu + 'static, S: Source + Send + 'static> Monitor<L, S> {
    /// Traite une session de champ select : survols, classement, build, analyse finale.
    pub(crate) async fn on_champ_select(&mut self, session: &Value) {
        let Some(setup) = self.setup(session).await else {
            return;
        };
        let (setup, ordered) = self.apply_commands(session, setup).await;
        let distributions = setup.ctx.distributions();
        let state = parse_session(session, &mut self.draft.forced_roles, distributions).state;
        // Une correction ne compte que si son champion est dans la draft : sinon l'analyse l'a retirée.
        let ordered = ordered.iter().any(|order| match order {
            Command::Role { champion, .. } => self.draft.forced_roles.contains_key(champion),
            Command::Reload => true,
            Command::ManualLoadout(_) => false,
        });
        let changed = phases::has_draft_changed(&state, &self.draft.last);
        if (changed || ordered) && !self.draft.complete {
            self.on_draft_change(&setup, &state).await;
        }
        self.hover_ban(&setup, &state, changed).await;
        self.publish_draft(&setup, &state);
        self.draft.last = state.clone();
        self.import_loadout(&setup, session, &state).await;
        if phases::is_draft_complete(&state) && !self.draft.complete {
            self.finish_draft(&setup, &state).await;
        }
    }

    /// Applique les ordres de l'interface avant la lecture de la session (`CommandListener.apply_pending`).
    /// Rend le contexte à utiliser et les ordres reçus ; un contexte illisible garde celui d'avant.
    async fn apply_commands(
        &mut self,
        session: &Value,
        mut setup: Arc<Setup>,
    ) -> (Arc<Setup>, Vec<Command>) {
        let commands = self.shared.take_commands();
        for command in &commands {
            match *command {
                Command::Role { champion, lane } => {
                    self.draft.forced_roles.insert(champion, lane);
                }
                Command::ManualLoadout(manual) => self.draft.loadout.set_manual(manual),
                Command::Reload => match self.load_setup(session).await {
                    Ok(loaded) => {
                        setup = Arc::new(loaded);
                        self.draft.setup = Some(Arc::clone(&setup));
                        let strategy = &setup.ctx.strategy().name;
                        tracing::info!("[OK] Réglages de draft relus, stratégie {strategy}");
                    }
                    Err(error) => self
                        .shared
                        .alert(format!("Réglages de draft non relus ({error})")),
                },
            }
        }
        (setup, commands)
    }

    /// Lit le contexte de la draft : compte connecté et poste de la session.
    async fn load_setup(&self, session: &Value) -> Result<Setup, DraftError> {
        let position = session
            .get("localPlayerCellId")
            .and_then(Value::as_i64)
            .and_then(|cell| assigned_positions(session).get(&cell).copied());
        let account = played_account(&self.shared, &*self.lcu).await;
        Setup::load(&self.shared, account, position).await
    }

    /// Le contexte de la draft, chargé à son premier tour ; `None` si la base n'est pas lisible (nouvel
    /// essai au tour suivant).
    async fn setup(&mut self, session: &Value) -> Option<Arc<Setup>> {
        if self.draft.setup.is_none() {
            match self.load_setup(session).await {
                Ok(setup) => self.draft.setup = Some(Arc::new(setup)),
                Err(error) => self
                    .shared
                    .alert_once("draft", format!("Données de draft non lues ({error})")),
            }
        }
        self.draft.setup.clone()
    }

    /// Picks, bans ou phase ont changé : classement et survols.
    async fn on_draft_change(&mut self, setup: &Setup, state: &DraftState) {
        self.hover_blind_pick(setup, state).await;
        let enemy_changed = phases::enemy_picks_changed(state, &self.draft.last);
        if enemy_changed {
            self.draft.last_pick = None;
        }
        let recommendation = recommend(&setup.ctx, state);
        let to_play = state.remaining_picks.iter().any(|t| t.is_local_player);
        if to_play && !recommendation.results.is_empty() {
            let results = recommendation.results.iter();
            self.draft.ranking = results.map(|r| (r.champion, r.win_probability)).collect();
        }
        self.hover_best(setup, state, &recommendation, enemy_changed)
            .await;
        self.draft.shown = Some((recommendation, DraftState::default(), None));
    }

    /// Publie l'instantané si l'écran doit changer : classement, survols, tour, échanges ou build. Le
    /// minuteur seul ne compte pas.
    fn publish_draft(&mut self, setup: &Setup, state: &DraftState) {
        let seen = DraftState {
            time_left_ms: None,
            time_total_ms: None,
            ..state.clone()
        };
        let loadout = self.draft.loadout.describe(false);
        let Some((recommendation, last_seen, last_loadout)) = &mut self.draft.shown else {
            return;
        };
        if *last_seen == seen && *last_loadout == loadout {
            return;
        }
        let models = setup.ctx.models();
        let (ban_advice, ban_gains) = if phases::is_ban_phase(state) {
            let (matrix, evaluator) = (models.matrix, models.evaluator);
            let request = setup.ban_request();
            bans::advice(matrix, evaluator, &request, state, SNAPSHOT_BAN_COUNT)
        } else {
            Default::default()
        };
        let input = SnapshotInput {
            swap_advice: swap_advice::for_state(&models, state),
            pick_advice: pick_advice::for_state(
                state,
                &setup.roles.matchups,
                &setup.roles.synergies,
            ),
            ban_advice,
            ban_gains,
            pool_name: setup.ctx.named_pool().map(|pool| pool.name.clone()),
            pool: setup.ctx.pool().to_vec(),
            loadout: loadout.clone(),
            strategies: setup.strategies.clone(),
        };
        let snapshot = build_snapshot(&setup.ctx, state, recommendation, input);
        (*last_seen, *last_loadout) = (seen, loadout);
        self.shared.publish(Event::Draft(Some(Box::new(snapshot))));
    }

    /// Les dix champions sont verrouillés : publie l'analyse et enregistre la prédiction, une fois.
    async fn finish_draft(&mut self, setup: &Setup, state: &DraftState) {
        if state.ally_picks.len() < 5 || state.enemy_picks.len() < 5 {
            return;
        }
        let analysis = self
            .final_analysis(setup, state, &state.inferred_roles)
            .await;
        // Après le calcul : un `panic` y est retenté au tour suivant, comme en Python.
        self.draft.complete = true;
        // SPEC-41 §2 : la draft seule, sans ma maîtrise.
        let probability = analysis
            .draft_probability
            .unwrap_or(analysis.win_probability);
        self.publish_final(analysis);
        let account = connected_account(&self.shared, &*self.lcu).await;
        self.save_prediction(setup, state, account, probability)
            .await;
    }

    /// Publie l'analyse de fin de draft et la garde pour la vérification des postes.
    pub(crate) fn publish_final(&mut self, analysis: FinalAnalysis) {
        self.draft.published = Some(analysis.clone());
        self.shared.publish(Event::Final(Some(Box::new(analysis))));
    }

    /// Calcule l'analyse de fin de draft sur les postes `lanes` (inférés, ou corrigés en partie).
    pub(crate) async fn final_analysis(
        &mut self,
        setup: &Setup,
        state: &DraftState,
        lanes: &BTreeMap<ChampionId, Role>,
    ) -> FinalAnalysis {
        let input = FinalInput {
            ally_picks: state.ally_picks.clone(),
            enemy_picks: state.enemy_picks.clone(),
            lanes: lanes.clone(),
            my_champion: my_champion(state),
            loadout: self.draft.loadout.describe(true),
            plan: self.plan(setup, state, lanes).await,
        };
        build_final_analysis(&setup.ctx.models(), input)
    }

    /// Plan de jeu de mon champion contre mon vis-à-vis (SPEC-58) : fiche, indices et duel.
    async fn plan(
        &mut self,
        setup: &Setup,
        state: &DraftState,
        lanes: &BTreeMap<ChampionId, Role>,
    ) -> Option<PlanReport> {
        let target = plan_target(state, &state.enemy_picks, lanes, setup.lane)?;
        let rows = list_game_plans(&self.shared.db).await.unwrap_or_default();
        let indices = load_indices(&self.shared.db).await;
        let page = match target.opponent {
            Some(_) => {
                let (lane, opponent) = (Some(target.role), target.opponent);
                self.page(setup, target.champion, lane, opponent).await
            }
            None => None,
        };
        let duel = duel::read(page.as_deref()).and_then(|d| serde_json::to_value(d).ok());
        let fiche = resolve_plan(&rows, target);
        build_plan(setup.ctx.matrix(), target, fiche, &indices, duel)
    }

    /// Enregistre la prédiction et l'adhérence au conseil (SPEC-57 §4.5).
    async fn save_prediction(
        &self,
        setup: &Setup,
        state: &DraftState,
        account_id: Option<i64>,
        probability: f64,
    ) {
        let side = |picks: &[ChampionId]| -> Vec<(i64, Option<&'static str>)> {
            picks
                .iter()
                .map(|id| {
                    let role = state.inferred_roles.get(id).map(|role| role.as_str());
                    (i64::from(id.0), role)
                })
                .collect()
        };
        let ranking = &self.draft.ranking;
        let best = ranking.first();
        let picked = best.and_then(|_| my_champion(state));
        let mine = ranking.iter().find(|(id, _)| Some(*id) == picked);
        let prediction = NewPrediction {
            account_id,
            created_ms: self.shared.clock.now_ms(),
            strategy: Some(&setup.ctx.strategy().name),
            model_version: &setup.ctx.calibration().version,
            probability,
            recommended_champion_id: best.map(|(id, _)| i64::from(id.0)),
            picked_champion_id: picked.map(|id| i64::from(id.0)),
            adherence_gap_pts: best.zip(mine).map(|((_, top), (_, p))| 100.0 * (top - p)),
            allies: &side(&state.ally_picks),
            enemies: &side(&state.enemy_picks),
        };
        if let Err(error) = insert_prediction(&self.shared.db, &prediction).await {
            self.shared
                .alert(format!("Prédiction non enregistrée ({error})"));
        }
    }
}
