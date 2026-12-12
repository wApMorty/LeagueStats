//! Après-partie : écran de fin, capture, rang, constats (tâche 355).

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::Display;
use std::sync::Arc;
use std::time::Duration;

use ls_db::repo::artifacts::latest_artifact;
use ls_db::repo::coaching::{clear_analysis, has_stale_analysis, player_roles, unanalyzed_games};
use ls_db::repo::games::{GameRow, RawGame, captured_ids, insert_game_if_absent, upsert_account};
use ls_db::repo::ranks::{NewRankSnapshot, insert_rank_snapshot};
use ls_db::repo::reference::list_champions;
use ls_domain::Role;
use ls_domain::config::coaching::{
    GRID_VERSION, HISTORY_DEPTH, QUEUE_NAMES, RANKED_QUEUES, REVIEW_EVERY, TIMELINE_GRACE_S,
};
use ls_domain::config::draft::OUTCOME_BACKFILL_LIMIT;
use ls_domain::config::lcu::{
    PHASE_POST_POLL_S, POLL_INTERVAL_S, POST_GAME_RETRY_INTERVAL_S, POST_GAME_RETRY_WINDOW_S,
};
use ls_lcu::Lcu;
use ls_lcu::history::{RecentMatch, recent_matches};
use ls_model::coaching::findings::{Objectives, analyze_pending};
use ls_model::coaching::goals::{judge, propose};
use ls_model::coaching::grid::objective_from_history;
use ls_model::coaching::metrics::participant_roles;
use ls_model::coaching::ranked::{LpNotification, snapshot_after_game, valid_notification};
use ls_model::coaching::report::review;
use ls_model::raw::{Eog, Game};
use ls_model::winprob::model::WinModel;
use ls_model::winprob::pending::compute_pending;
use ls_scrape::onetricks::fetch_page;
use ls_scrape::source::Source;
use serde_json::Value;

use crate::account::{connected_account, played_account};
use crate::event::Event;
use crate::outcome::resolve_pending;
use crate::phase::PhaseKind;
use crate::shared::Shared;
use crate::supervise::Step;

/// Jetons de session du chat d'après-partie : jamais rangés (`EOG_SECRET_KEYS`).
const EOG_SECRET_KEYS: [&str; 2] = ["mucJwtDto", "multiUserChatPassword"];

/// Erreur d'une étape : annoncée une fois, puis oubliée.
type Failure = Box<dyn Error + Send + Sync>;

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
    /// Le rattrapage du démarrage est fait.
    started: bool,
    /// La phase était `post` au pas précédent.
    was_post: bool,
    /// Fin de la fenêtre d'après-partie, ms ; 0 : fermée.
    window_until_ms: i64,
    next_pass_ms: i64,
    /// Écran de fin mis de côté (sans ses secrets), par partie : il disparaît à la draft suivante, bien
    /// avant que l'historique ait la partie.
    eog_by_game: BTreeMap<i64, String>,
    /// Notification de LP mise de côté, pas encore rangée.
    lp_by_game: BTreeMap<i64, LpNotification>,
    /// Objectifs `OneTricks` lus pendant la session, par (champion, poste) ; un échec n'y entre pas.
    objectives: BTreeMap<(i64, Role), Objectives>,
}

impl<L: Lcu, S: Source> PostGame<L, S> {
    /// Tâche neuve ; `lcu` cède la main à la draft, `source` sert les pages `OneTricks` des objectifs.
    #[must_use]
    pub fn new(shared: Arc<Shared>, lcu: Arc<L>, source: Arc<S>) -> Self {
        Self {
            shared,
            lcu,
            source,
            started: false,
            was_post: false,
            window_until_ms: 0,
            next_pass_ms: 0,
            eog_by_game: BTreeMap::new(),
            lp_by_game: BTreeMap::new(),
            objectives: BTreeMap::new(),
        }
    }

    /// Rattrapage au démarrage : issues, parties jouées client fermé, photo du rang, analyse de
    /// synthèse et impact (`GameCapture.on_startup`).
    pub async fn on_startup(&mut self) {
        resolve_pending(&self.shared, &self.lcu, OUTCOME_BACKFILL_LIMIT).await;
        let captured = self.capture_recent().await;
        self.settle("rattrapage", captured);
        let ranked = self.snapshot_current().await;
        self.settle("photo du rang", ranked);
        let analysed = self.analyze(false).await;
        self.settle("analyse", analysed);
        let impact = self.impact().await;
        self.settle("impact", impact);
    }

    /// Un passage de la fenêtre d'après-partie : issues, notification de LP, capture, analyse, impact
    /// (`GameCapture.on_post_game`). Chaque étape est isolée des autres.
    pub async fn pass(&mut self) {
        resolve_pending(&self.shared, &self.lcu, OUTCOME_BACKFILL_LIMIT).await;
        self.watch_transients().await;
        let written = self.write_lp_snapshots().await;
        self.settle("photo de LP", written);
        match self.capture_recent().await {
            Ok(fresh) => {
                if let Some(game_id) = fresh.into_iter().max() {
                    self.shared
                        .publish(Event::PostGame(PostGameEvent::Captured { game_id }));
                    // Les joueurs de la partie passent en tête de la collecte.
                    self.shared.seed.notify_one();
                }
            }
            Err(error) => self.failed("capture", &error),
        }
        // Un écran quitté vite disparaît pendant les étapes longues : relu entre elles (SPEC-25).
        self.watch_transients().await;
        let analysed = self.analyze(true).await;
        self.settle("analyse", analysed);
        self.watch_transients().await;
        let impact = self.impact().await;
        self.settle("impact", impact);
    }

    /// Met de côté l'écran de fin et la notification de LP, sans toucher à la base : ils ne répondent
    /// que sur l'écran de fin (`GameCapture.read_transients`).
    pub async fn watch_transients(&mut self) {
        if let Some(block) = self.lcu.eog_stats().await.value() {
            self.remember_end_of_game(block);
        }
        if let Some(note) = self.lcu.lp_notification().await.value()
            && let Some(note) = valid_notification(&note)
        {
            self.lp_by_game.insert(note.game_id, note);
        }
    }

    /// L'écran de fin d'une partie classée, rangé sans ses secrets.
    fn remember_end_of_game(&mut self, block: Value) {
        let ranked = block
            .get("queueType")
            .and_then(Value::as_str)
            .is_some_and(|queue| RANKED_QUEUES.contains(&queue));
        let (true, Some(game_id), Value::Object(mut clean)) =
            (ranked, block.get("gameId").and_then(Value::as_i64), block)
        else {
            return;
        };
        for key in EOG_SECRET_KEYS {
            clean.remove(key);
        }
        self.eog_by_game
            .insert(game_id, Value::Object(clean).to_string());
    }

    /// Annonce une erreur d'étape, une seule fois par erreur distincte (`_warn`).
    fn failed(&self, step: &str, error: &dyn Display) {
        let message = format!("Après-partie, {step} ({error})");
        self.shared.alert_once(&message.clone(), message);
    }

    /// Une étape en erreur n'arrête pas la suite : l'erreur s'annonce et le passage continue.
    fn settle<T>(&self, step: &str, done: Result<T, Failure>) {
        if let Err(error) = done {
            self.failed(step, &error);
        }
    }

    /// Compte du joueur d'une partie : celui de son écran de fin, à défaut le compte connecté.
    async fn account_of(&self, game_id: i64) -> Result<Option<i64>, Failure> {
        let puuid = self
            .eog_by_game
            .get(&game_id)
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .and_then(|eog| {
                eog.pointer("/localPlayer/puuid")?
                    .as_str()
                    .map(str::to_owned)
            })
            .filter(|puuid| !puuid.is_empty());
        match puuid {
            Some(puuid) => Ok(Some(upsert_account(&self.shared.db, &puuid).await?)),
            None => Ok(connected_account(&self.shared, &self.lcu).await),
        }
    }

    /// Range les notifications de LP mises de côté ; celle qu'une erreur de base a refusée, ou dont le
    /// compte est inconnu, repart au passage suivant.
    async fn write_lp_snapshots(&mut self) -> Result<(), Failure> {
        for (game_id, note) in self.lp_by_game.clone() {
            let Some(account) = self.account_of(game_id).await? else {
                self.shared.alert_once(
                    "photo sans compte",
                    "Photo de rang gardée : le compte du joueur est inconnu".to_owned(),
                );
                continue;
            };
            let line = snapshot_after_game(&note, &self.shared.db, account).await?;
            self.lp_by_game.remove(&game_id);
            if let Some(line) = line {
                tracing::info!("{line}");
                self.shared
                    .publish(Event::PostGame(PostGameEvent::Rank { game_id }));
            }
        }
        Ok(())
    }

    /// Une photo par file classée où le joueur a un rang, au compte connecté (`snapshot_current`).
    async fn snapshot_current(&self) -> Result<(), Failure> {
        let Some(account) = connected_account(&self.shared, &self.lcu).await else {
            return Ok(());
        };
        let Some(stats) = self.lcu.ranked_stats().await.value() else {
            return Ok(());
        };
        for queue in stats
            .get("queues")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let text = |key: &str| queue.get(key).and_then(Value::as_str);
            let number = |key: &str| queue.get(key).and_then(Value::as_i64);
            let (Some(kind), Some(tier)) =
                (text("queueType"), text("tier").filter(|t| !t.is_empty()))
            else {
                continue;
            };
            if !RANKED_QUEUES.contains(&kind) {
                continue;
            }
            let shot = NewRankSnapshot {
                account_id: account,
                queue: kind,
                tier,
                division: text("division"),
                lp: number("leaguePoints").unwrap_or(0),
                wins: number("wins"),
                losses: number("losses"),
                lp_delta: None,
                game_id: None,
            };
            insert_rank_snapshot(&self.shared.db, &shot).await?;
        }
        Ok(())
    }

    /// Capture les parties `SoloQ` et Flex de l'historique et de l'écran de fin que la base n'a pas ;
    /// rend leurs identifiants.
    async fn capture_recent(&mut self) -> Result<Vec<i64>, Failure> {
        let db = &self.shared.db;
        let captured = captured_ids(db).await?;
        let history = self.lcu.match_history(HISTORY_DEPTH - 1).await.value();
        let mut matches: Vec<(i64, Option<RecentMatch>)> = history
            .as_ref()
            .map(recent_matches)
            .unwrap_or_default()
            .into_iter()
            .map(|found| (found.game_id, Some(found)))
            .collect();
        // Seule la liste de l'historique a ~5 min de retard : le détail et la timeline d'une partie de
        // l'écran de fin sont servis tout de suite.
        for game_id in self.eog_by_game.keys() {
            if !matches.iter().any(|(id, _)| id == game_id) {
                matches.push((*game_id, None));
            }
        }
        let mut fresh = Vec::new();
        for (game_id, found) in matches {
            let skipped = found
                .as_ref()
                .is_some_and(|m| !is_captured_queue(m.queue_id));
            if captured.contains(&game_id) || skipped {
                continue;
            }
            let Some(game) = self.lcu.game(game_id).await.value().filter(|game| {
                game.get("participants")
                    .is_some_and(|p| p.as_array().is_some_and(|p| !p.is_empty()))
            }) else {
                continue;
            };
            let played = match found {
                Some(found) => Some(Played {
                    creation_ms: found.game_creation_ms,
                    queue_id: found.queue_id,
                    participant_id: found.participant_id,
                }),
                None => played_from_detail(&game, self.eog_by_game.get(&game_id)),
            };
            let Some(played) = played.filter(|p| is_captured_queue(p.queue_id)) else {
                continue;
            };
            if let Some(id) = self.capture(game_id, &game, &played).await? {
                fresh.push(id);
            }
        }
        if !fresh.is_empty() {
            tracing::info!(
                "[DATA] Coach de gameplay : {} partie(s) capturée(s)",
                fresh.len()
            );
        }
        Ok(fresh)
    }

    /// Range une partie ; rend son identifiant si elle est nouvelle. Elle attend un passage si sa
    /// timeline n'est pas encore servie.
    #[allow(clippy::cast_possible_truncation)]
    async fn capture(
        &mut self,
        game_id: i64,
        game: &Value,
        played: &Played,
    ) -> Result<Option<i64>, Failure> {
        let duration_s = game
            .get("gameDuration")
            .and_then(Value::as_f64)
            .map_or(0, |seconds| seconds as i64);
        let reply = self.lcu.timeline(game_id).await;
        let unanswered = reply.unanswered();
        let timeline = reply.value().filter(|t| {
            t.get("frames")
                .and_then(Value::as_array)
                .is_some_and(|frames| !frames.is_empty())
        });
        if timeline.is_none() {
            // Requête abandonnée (draft en cours) : prochain passage.
            if unanswered {
                return Ok(None);
            }
            // Sans doute pas encore servie : prochain passage.
            let ended_ms = played.creation_ms + duration_s * 1000;
            if self.shared.clock.now_ms() - ended_ms < TIMELINE_GRACE_S * 1000 {
                return Ok(None);
            }
        }
        let Some(puuid) = played
            .participant_id
            .and_then(|participant| player_puuid(game, participant))
        else {
            self.shared.alert_once(
                "capture sans compte",
                "Partie non capturée : le compte du joueur n'y figure pas".to_owned(),
            );
            return Ok(None);
        };
        let db = &self.shared.db;
        let row = GameRow {
            id: game_id,
            account_id: upsert_account(db, puuid).await?,
            queue_id: played.queue_id.unwrap_or_default(),
            created_ms: played.creation_ms,
            duration_s: Some(duration_s),
            participant_id: played.participant_id,
            captured_ms: self.shared.clock.now_ms(),
        };
        let raw = RawGame {
            game: game.to_string(),
            timeline: timeline.map(|t| t.to_string()),
            eog: self.eog_by_game.get(&game_id).cloned(),
        };
        let inserted = insert_game_if_absent(db, &row, &raw).await?;
        self.eog_by_game.remove(&game_id);
        Ok(inserted.then_some(game_id))
    }

    /// Lit les pages `OneTricks` des parties à analyser : `analyze_pending` prend une fonction
    /// synchrone, les pages doivent donc être lues avant. Sans page, la partie est jugée sans objectif.
    async fn read_objectives(&mut self) -> Result<(), Failure> {
        let db = &self.shared.db;
        // Une grille changée vide l'analyse : ses parties sont alors à relire aussi.
        if has_stale_analysis(db, GRID_VERSION).await? {
            clear_analysis(db).await?;
        }
        let wanted: BTreeSet<(i64, Role)> = unanalyzed_games(db)
            .await?
            .iter()
            .filter_map(player_of)
            .filter(|pair| !self.objectives.contains_key(pair))
            .collect();
        if wanted.is_empty() {
            return Ok(());
        }
        let names: BTreeMap<i64, String> = list_champions(db)
            .await?
            .into_iter()
            .map(|champion| (champion.id, champion.name))
            .collect();
        for (champion, role) in wanted {
            let Some(name) = names.get(&champion) else {
                continue;
            };
            if let Some(page) = fetch_page(&*self.source, name, Some(role), None).await {
                let source = format!("OneTricks {name}");
                let refs = objective_from_history(&page.match_history, role, &source);
                self.objectives.insert((champion, role), refs);
            }
        }
        Ok(())
    }

    /// Analyse les parties capturées et juge les axes de travail ; en direct, un bilan toutes les
    /// `REVIEW_EVERY` parties (`GameCapture.analyze`).
    async fn analyze(&mut self, live: bool) -> Result<(), Failure> {
        self.read_objectives().await?;
        let objectives = &self.objectives;
        let analyses = analyze_pending(&self.shared.db, &|champion, role| {
            objectives
                .get(&(champion, role))
                .cloned()
                .unwrap_or_default()
        })
        .await?;
        let Some(last) = analyses.last() else {
            return Ok(());
        };
        let db = &self.shared.db;
        let account = played_account(&self.shared, &self.lcu).await;
        let mut lines = Vec::new();
        for analysis in &analyses {
            lines.extend(judge(db, account, analysis).await?);
        }
        if !live {
            lines.push(format!(
                "[DATA] Coach de gameplay : {} partie(s) analysée(s)",
                analyses.len()
            ));
        }
        if let Some(role) = last.role {
            lines.extend(propose(db, account, role).await?);
        }
        let total: i64 = player_roles(db, account)
            .await?
            .iter()
            .map(|(_, games)| games)
            .sum();
        let done = i64::try_from(analyses.len()).unwrap_or(i64::MAX);
        if live && total / REVIEW_EVERY > (total - done) / REVIEW_EVERY {
            lines.extend(review(db).await?);
        }
        if !lines.is_empty() {
            self.shared
                .publish(Event::PostGame(PostGameEvent::Report(lines)));
        }
        Ok(())
    }

    /// Impact sur la win chance des parties capturées (SPEC-20) ; sans modèle entraîné, rien.
    async fn impact(&self) -> Result<(), Failure> {
        let Some(artifact) = latest_artifact(&self.shared.db, "winprob").await? else {
            return Ok(());
        };
        let model = WinModel::from_json(&artifact.content)?;
        compute_pending(&self.shared.db, &model).await?;
        Ok(())
    }
}

/// Ce que la capture retient d'une partie jouée : l'historique (`get_recent_matches`) ou, à défaut, le
/// détail de la partie et son écran de fin.
struct Played {
    creation_ms: i64,
    queue_id: Option<i64>,
    participant_id: Option<i64>,
}

fn is_captured_queue(queue_id: Option<i64>) -> bool {
    queue_id.is_some_and(|queue| QUEUE_NAMES.iter().any(|(id, _)| *id == queue))
}

/// `puuid` du participant `participant_id` dans le détail de la partie.
fn player_puuid(game: &Value, participant_id: i64) -> Option<&str> {
    game.get("participantIdentities")?
        .as_array()?
        .iter()
        .find(|identity| {
            identity.get("participantId").and_then(Value::as_i64) == Some(participant_id)
        })?
        .pointer("/player/puuid")?
        .as_str()
        .filter(|puuid| !puuid.is_empty())
}

/// La partie vue du joueur de l'écran de fin, retrouvé par son `puuid` ; `None` : l'historique prendra
/// le relais.
fn played_from_detail(game: &Value, raw_eog: Option<&String>) -> Option<Played> {
    let eog: Value = serde_json::from_str(raw_eog?).ok()?;
    let puuid = eog.pointer("/localPlayer/puuid")?.as_str()?;
    let participant_id = game
        .get("participantIdentities")?
        .as_array()?
        .iter()
        .find(|identity| identity.pointer("/player/puuid").and_then(Value::as_str) == Some(puuid))?
        .get("participantId")?
        .as_i64()?;
    Some(Played {
        creation_ms: game.get("gameCreation")?.as_i64()?,
        queue_id: game.get("queueId").and_then(Value::as_i64),
        participant_id: Some(participant_id),
    })
}

/// Champion et poste du joueur d'une partie à analyser ; `None` si la partie est illisible ou son
/// poste inconnu (elle est alors jugée sans objectif).
fn player_of(record: &ls_db::repo::coaching::AnalysisRecord) -> Option<(i64, Role)> {
    let game: Game = serde_json::from_str(&record.game).ok()?;
    let eog = record
        .eog
        .as_deref()
        .filter(|text| !text.is_empty())
        .and_then(|text| serde_json::from_str::<Option<Eog>>(text).ok())
        .flatten();
    let participant_id = record.participant_id?;
    let player = game
        .participants
        .iter()
        .find(|p| p.participant_id == participant_id)?;
    let role = participant_roles(&game, eog.as_ref())
        .get(&participant_id)
        .copied()
        .flatten()?;
    Some((player.champion_id, role))
}

/// Durée en millisecondes.
#[allow(clippy::cast_possible_truncation)]
fn millis(seconds: f64) -> i64 {
    (seconds * 1000.0) as i64
}

impl<L: Lcu + 'static, S: Source + Send + 'static> Step for PostGame<L, S> {
    fn name(&self) -> &'static str {
        "après-partie"
    }

    async fn step(&mut self) -> Duration {
        // Le rattrapage attend un client qui répond (et la fin d'une draft, qui garde la priorité).
        if !self.started && self.lcu.current_summoner().await.value().is_some() {
            self.started = true;
            self.on_startup().await;
        }
        let post = self.shared.phase.borrow().kind == PhaseKind::Post;
        let now = self.shared.clock.now_ms();
        if post && !self.was_post {
            self.window_until_ms = now + millis(POST_GAME_RETRY_WINDOW_S);
            self.next_pass_ms = 0;
        }
        let open = now < self.window_until_ms;
        // La lecture qui suit la sortie de `post` est la dernière.
        if (post || self.was_post) && open {
            self.watch_transients().await;
        }
        self.was_post = post;
        if open && now >= self.next_pass_ms {
            self.next_pass_ms = now + millis(POST_GAME_RETRY_INTERVAL_S);
            self.pass().await;
        }
        Duration::from_secs_f64(if post {
            PHASE_POST_POLL_S
        } else {
            POLL_INTERVAL_S
        })
    }
}
