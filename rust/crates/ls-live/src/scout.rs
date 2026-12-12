//! Éclaireur des joueurs en partie (`winprob/scout.py`, SPEC-33 §4.3) : dès l'écran de chargement, lit
//! l'historique des dix joueurs (un à la fois : le client les sert un par un), puis leurs parties
//! classées par rang pour en tirer l'impact ΔP de SPEC-20.
//!
//! Les lectures du client et le calcul d'impact tournent dans un `JoinSet` ; seul le pas de l'éclaireur
//! récolte, écrit dans `crawl.db` et publie. Une partie déjà dans `crawl.db` est servie sans requête.
//! La collecte se tait tant que l'éclaireur est actif. Best-effort : rien ici n'interrompt la boucle.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use ls_db::repo::artifacts::latest_artifact;
use ls_db::repo::crawl::{GameMeta, mark_visited, store_game, store_history, stored_raw};
use ls_db::{Db, DbError};
use ls_domain::config::lcu::POLL_INTERVAL_S;
use ls_domain::config::winprob::{
    CRAWL_BACKOFF_S, SCOUT_HISTORY_WORKERS, SCOUT_IN_GAME_WORKERS, SCOUT_LIVE_POLL_S,
    SCOUT_WINDOWS, SCOUT_WORKERS,
};
use ls_lcu::{Lcu, Reply};
use ls_model::winprob::crawl::{history_rows, prepare_game, unpack};
use ls_model::winprob::form::{Form, RankedGame, form, player_impact};
use ls_model::winprob::model::WinModel;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::task::{Id, JoinError, JoinSet};
use tokio::time::timeout;

use crate::crawl::{is_blank, ranked_history};
use crate::event::Event;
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

/// Pourquoi une lecture n'a rien donné.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Miss {
    /// 429 : le client demande de ralentir.
    Throttled,
    /// Réponse absente, vide ou illisible.
    Failed,
    /// La draft a la priorité : le travail est remis, ce n'est pas un échec.
    Yielded,
}

type Fetched<T> = Result<T, Miss>;

/// Le corps d'une réponse, s'il est exploitable.
fn fetched(reply: Reply, usable: impl FnOnce(&Value) -> bool) -> Fetched<Value> {
    if reply.throttled() {
        return Err(Miss::Throttled);
    }
    if reply == Reply::Yielded {
        return Err(Miss::Yielded);
    }
    reply.value().filter(usable).ok_or(Miss::Failed)
}

/// Une partie lue : ce qu'il reste à ranger (rien si elle venait de `crawl.db`) et l'impact de chacun.
#[derive(Debug)]
struct GameRead {
    stored: Option<(GameMeta, String)>,
    impacts: BTreeMap<String, f64>,
}

/// Impact de chacun des `puuids` sur une partie rangée ; vide sans modèle.
fn impacts_of(
    model: Option<&WinModel>,
    packed: &str,
    puuids: &[String],
) -> Fetched<BTreeMap<String, f64>> {
    let Some(model) = model else {
        return Ok(BTreeMap::new());
    };
    let packed = unpack(packed).map_err(|_| Miss::Failed)?;
    let found = puuids.iter().filter_map(|puuid| {
        let impact = player_impact(model, &packed.game, packed.timeline.as_ref(), puuid)?;
        Some((puuid.clone(), impact))
    });
    Ok(found.collect())
}

async fn read_history<L: Lcu>(lcu: Arc<L>, puuid: String) -> Fetched<Vec<RankedGame>> {
    let history = fetched(lcu.player_history(&puuid).await, |_| true)?;
    Ok(ranked_history(Some(&history)))
}

async fn read_game<L: Lcu>(
    lcu: Arc<L>,
    model: Option<Arc<WinModel>>,
    game_id: i64,
    puuids: Vec<String>,
) -> Fetched<GameRead> {
    let has_participants = |game: &Value| {
        let participants = game.get("participants").and_then(Value::as_array);
        participants.is_some_and(|participants| !participants.is_empty())
    };
    let mut game = fetched(lcu.game(game_id).await, has_participants)?;
    let timeline = fetched(lcu.timeline(game_id).await, |timeline| !is_blank(timeline))?;
    if let Some(fields) = game.as_object_mut() {
        fields.insert("gameId".to_owned(), game_id.into());
    }
    let prepared = game
        .as_object()
        .and_then(|fields| prepare_game(fields, Some(&timeline)));
    let (_, meta, packed) = prepared.ok_or(Miss::Failed)?;
    let impacts = impacts_of(model.as_deref(), &packed, &puuids)?;
    Ok(GameRead {
        stored: Some((meta, packed)),
        impacts,
    })
}

fn cached_game(raw: &str, model: Option<&WinModel>, puuids: &[String]) -> Fetched<GameRead> {
    let impacts = impacts_of(model, raw, puuids)?;
    Ok(GameRead {
        stored: None,
        impacts,
    })
}

/// Résultat d'une tâche du `JoinSet`.
enum Outcome {
    History(Fetched<Vec<RankedGame>>),
    Game(Fetched<GameRead>),
}

/// Ce qu'une tâche en vol lit.
enum Job {
    History(String),
    Game(i64, Vec<String>),
}

/// À ranger dans `crawl.db`, par la tâche qui récolte.
enum Write {
    History(String, Vec<RankedGame>),
    Game(i64, GameMeta, String),
}

/// L'historique d'un joueur.
enum History {
    /// Pas encore lu.
    Pending,
    /// Illisible.
    Failed,
    /// Ses parties classées, plus récentes d'abord.
    Read(Vec<RankedGame>),
}

/// Un joueur éclairé.
struct Slot {
    player: Player,
    history: History,
    /// Rang de la prochaine partie à lire.
    cursor: usize,
    /// Parties soumises pour lui.
    claimed: BTreeSet<i64>,
    impacts: BTreeMap<i64, f64>,
    resolved: BTreeSet<i64>,
}

/// Les parties que l'éclaireur lit : la plus grande fenêtre de forme.
fn depth() -> usize {
    SCOUT_WINDOWS.iter().copied().max().unwrap_or(0)
}

impl Slot {
    fn new(player: Player) -> Self {
        Self {
            player,
            history: History::Pending,
            cursor: 0,
            claimed: BTreeSet::new(),
            impacts: BTreeMap::new(),
            resolved: BTreeSet::new(),
        }
    }

    /// Ses parties classées lues, plus récentes d'abord, dans la limite de `depth`.
    fn games(&self) -> &[RankedGame] {
        let all = match &self.history {
            History::Read(games) => games.as_slice(),
            _ => &[],
        };
        &all[..all.len().min(depth())]
    }
}

/// Un éclairage : les dix joueurs d'une partie, du premier historique à la dernière partie lue.
#[allow(clippy::struct_excessive_bools)]
struct Run {
    slots: Vec<Slot>,
    jobs: JoinSet<Outcome>,
    in_flight: BTreeMap<Id, Job>,
    /// Historiques pas encore demandés.
    to_ask: VecDeque<String>,
    /// Parties illisibles : pas de nouvelle requête.
    unavailable: BTreeSet<i64>,
    /// Sans modèle, aucun impact à calculer : aucune partie à lire.
    model: Option<Arc<WinModel>>,
    /// Dernière soumission : plus rien à lancer pour l'instant.
    idle: bool,
    throttled: bool,
    /// Ce tour, la draft a repris le client : attendre avant de redemander.
    yielded: bool,
    in_game: bool,
    next_live_ms: i64,
    active: bool,
}

impl Run {
    fn new(players: Vec<Player>, model: Option<Arc<WinModel>>) -> Self {
        Self {
            to_ask: players.iter().map(|p| p.puuid.clone()).collect(),
            slots: players.into_iter().map(Slot::new).collect(),
            jobs: JoinSet::new(),
            in_flight: BTreeMap::new(),
            unavailable: BTreeSet::new(),
            model,
            idle: false,
            throttled: false,
            yielded: false,
            in_game: false,
            next_live_ms: 0,
            active: true,
        }
    }

    fn same_players(&self, players: &[Player]) -> bool {
        let wanted: BTreeSet<&str> = players.iter().map(|p| p.puuid.as_str()).collect();
        let have: BTreeSet<&str> = self.slots.iter().map(|s| s.player.puuid.as_str()).collect();
        wanted == have
    }

    fn slot_mut(&mut self, puuid: &str) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.player.puuid == puuid)
    }

    /// Ferme l'éclairage : les tâches en vol sont abandonnées, leurs résultats jetés.
    fn close(&mut self) {
        self.active = false;
        self.jobs.abort_all();
        self.in_flight.clear();
    }

    /// Un tour : récolte, lecture de la fin du chargement, soumissions. Vrai si l'état a changé.
    async fn advance<L: Lcu + 'static>(
        &mut self,
        shared: &Shared,
        lcu: &Arc<L>,
    ) -> Result<bool, DbError> {
        let mut finished = Vec::new();
        if !self.in_flight.is_empty() {
            let wait = Duration::from_secs_f64(SCOUT_LIVE_POLL_S);
            if let Ok(Some(done)) = timeout(wait, self.jobs.join_next_with_id()).await {
                finished.push(done);
            }
        }
        while let Some(done) = self.jobs.try_join_next_with_id() {
            finished.push(done);
        }
        self.yielded = false;
        let mut writes = Vec::new();
        let mut changed = false;
        for done in finished {
            changed |= self.absorb(shared, done, &mut writes);
        }
        self.write(shared, writes).await?;
        self.watch_loading(shared, lcu).await;
        self.submit(shared, lcu).await?;
        if self.in_flight.is_empty() && self.nothing_left() {
            self.close();
            changed = true;
        }
        Ok(changed)
    }

    /// Range le résultat d'une tâche ; ce qui va dans `crawl.db` est rendu dans `writes`. Faux si la
    /// tâche est seulement remise.
    fn absorb(
        &mut self,
        shared: &Shared,
        done: Result<(Id, Outcome), JoinError>,
        writes: &mut Vec<Write>,
    ) -> bool {
        let (id, outcome) = match done {
            Ok((id, outcome)) => (id, Some(outcome)),
            Err(error) => (error.id(), None),
        };
        let Some(job) = self.in_flight.remove(&id) else {
            return false;
        };
        let put_back = matches!(
            outcome,
            Some(Outcome::History(Err(Miss::Yielded)) | Outcome::Game(Err(Miss::Yielded)))
        );
        self.yielded |= put_back;
        match (job, outcome) {
            (Job::History(puuid), outcome) => {
                let result = match outcome {
                    Some(Outcome::History(result)) => result,
                    _ => Err(Miss::Failed),
                };
                self.absorb_history(shared, puuid, result, writes);
            }
            (Job::Game(game_id, puuids), outcome) => {
                let result = match outcome {
                    Some(Outcome::Game(result)) => result,
                    _ => Err(Miss::Failed),
                };
                self.absorb_game(shared, game_id, &puuids, result, writes);
            }
        }
        !put_back
    }

    fn absorb_history(
        &mut self,
        shared: &Shared,
        puuid: String,
        result: Fetched<Vec<RankedGame>>,
        writes: &mut Vec<Write>,
    ) {
        match result {
            Err(Miss::Yielded) => self.to_ask.push_front(puuid),
            Ok(games) => {
                if let Some(slot) = self.slot_mut(&puuid) {
                    slot.history = History::Read(games.clone());
                }
                writes.push(Write::History(puuid, games));
            }
            Err(miss) => {
                if miss == Miss::Throttled {
                    self.throttle(shared);
                }
                if let Some(slot) = self.slot_mut(&puuid) {
                    slot.history = History::Failed;
                }
            }
        }
    }

    fn absorb_game(
        &mut self,
        shared: &Shared,
        game_id: i64,
        puuids: &[String],
        result: Fetched<GameRead>,
        writes: &mut Vec<Write>,
    ) {
        match result {
            Err(Miss::Yielded) => {
                for puuid in puuids {
                    if let Some(slot) = self.slot_mut(puuid) {
                        slot.claimed.remove(&game_id);
                        slot.cursor = 0; // le curseur l'avait dépassée : il repasse sur ce qui reste
                    }
                }
                return;
            }
            Ok(read) => {
                if let Some((meta, packed)) = read.stored {
                    writes.push(Write::Game(game_id, meta, packed));
                }
                for (puuid, impact) in read.impacts {
                    if let Some(slot) = self.slot_mut(&puuid) {
                        slot.impacts.insert(game_id, impact);
                    }
                }
            }
            Err(Miss::Throttled) => self.throttle(shared),
            Err(Miss::Failed) => {
                self.unavailable.insert(game_id);
            }
        }
        for puuid in puuids {
            if let Some(slot) = self.slot_mut(puuid) {
                slot.resolved.insert(game_id);
            }
        }
    }

    /// 429 : plus aucune requête pour cette partie, et la collecte recule.
    fn throttle(&mut self, shared: &Shared) {
        if self.throttled {
            return;
        }
        self.throttled = true;
        shared.hold_crawl(CRAWL_BACKOFF_S);
        shared.alert("Éclaireur : 429 du client, plus aucune requête pour cette partie".to_owned());
    }

    /// Range historiques et parties lues dans `crawl.db`, en une transaction.
    async fn write(&self, shared: &Shared, writes: Vec<Write>) -> Result<(), DbError> {
        let Some(crawl) = shared.crawl.as_ref().filter(|_| !writes.is_empty()) else {
            return Ok(());
        };
        let now = shared.clock.now_ms();
        let mut tx = crawl.begin().await?;
        for write in &writes {
            match write {
                Write::History(puuid, games) => {
                    store_history(&mut tx, puuid, &history_rows(games)).await?;
                    let priority = games.first().map_or(0, |game| game.creation_ms);
                    mark_visited(&mut tx, puuid, priority, now).await?;
                }
                Write::Game(game_id, meta, packed) => {
                    store_game(&mut tx, *game_id, meta, packed, 1, now).await?;
                }
            }
        }
        tx.commit().await?;
        Ok(())
    }

    /// Fin du chargement : premier `gameTime` > 0 de la Live Client API, lue au plus une fois par
    /// `SCOUT_LIVE_POLL_S` ; ensuite plus aucune lecture.
    #[allow(clippy::cast_possible_truncation)]
    async fn watch_loading<L: Lcu>(&mut self, shared: &Shared, lcu: &Arc<L>) {
        let now = shared.clock.now_ms();
        if self.in_game || now < self.next_live_ms {
            return;
        }
        self.next_live_ms = now + (SCOUT_LIVE_POLL_S * 1000.0) as i64;
        let data = lcu.live().await;
        let time = data
            .as_ref()
            .and_then(|data| data.pointer("/gameData/gameTime"))
            .and_then(Value::as_f64);
        self.in_game = time.unwrap_or(0.0) > 0.0;
    }

    /// Historiques d'abord, `SCOUT_HISTORY_WORKERS` à la fois (le client les sert un par un) ; le reste
    /// des places lit les parties des joueurs dont l'historique est revenu.
    async fn submit<L: Lcu + 'static>(
        &mut self,
        shared: &Shared,
        lcu: &Arc<L>,
    ) -> Result<(), DbError> {
        let limit = if self.in_game {
            SCOUT_IN_GAME_WORKERS
        } else {
            SCOUT_WORKERS
        };
        self.idle = false;
        while self.in_flight.len() < limit && !self.throttled {
            let histories = self
                .in_flight
                .values()
                .filter(|job| matches!(job, Job::History(_)))
                .count();
            if histories < SCOUT_HISTORY_WORKERS
                && let Some(puuid) = self.to_ask.pop_front()
            {
                let task = read_history(Arc::clone(lcu), puuid.clone());
                let handle = self.jobs.spawn(async move { Outcome::History(task.await) });
                self.in_flight.insert(handle.id(), Job::History(puuid));
                continue;
            }
            let Some((game_id, puuids)) = self.next_game() else {
                self.idle = true;
                return Ok(());
            };
            let cached = match &shared.crawl {
                Some(crawl) => stored_raw(crawl, game_id).await?,
                None => None,
            };
            let model = self.model.clone();
            let job = Job::Game(game_id, puuids.clone());
            let handle = if let Some(raw) = cached {
                let read = move || cached_game(&raw, model.as_deref(), &puuids);
                self.jobs.spawn(async move { Outcome::Game(read()) })
            } else {
                let task = read_game(Arc::clone(lcu), model, game_id, puuids);
                self.jobs.spawn(async move { Outcome::Game(task.await) })
            };
            self.in_flight.insert(handle.id(), job);
        }
        Ok(())
    }

    /// La prochaine partie à lire, une fois les dix historiques revenus : lues en même temps, les parties
    /// ralentissaient les historiques (banc du 2026-10-15). Le plus petit rang d'abord, à rang égal l'ordre
    /// des joueurs. Une partie déjà soumise, lue ou illisible est sautée ; une partie en vol pour un autre
    /// joueur est attendue (le cache la servira ensuite). Elle est soumise pour tous ceux qui l'ont jouée.
    fn next_game(&mut self) -> Option<(i64, Vec<String>)> {
        self.model.as_ref()?;
        if self
            .slots
            .iter()
            .any(|slot| matches!(slot.history, History::Pending))
        {
            return None;
        }
        let flying: BTreeSet<i64> = self
            .in_flight
            .values()
            .filter_map(|job| match job {
                Job::Game(game_id, _) => Some(*game_id),
                Job::History(_) => None,
            })
            .collect();
        let mut best: Option<(usize, usize)> = None;
        for (index, slot) in self.slots.iter_mut().enumerate() {
            let ids: Vec<i64> = slot.games().iter().map(|game| game.game_id).collect();
            while let Some(&game_id) = ids.get(slot.cursor) {
                if self.unavailable.contains(&game_id) {
                    slot.resolved.insert(game_id);
                }
                if !slot.resolved.contains(&game_id) && !slot.claimed.contains(&game_id) {
                    break;
                }
                slot.cursor += 1;
            }
            let rank = slot.cursor;
            let free = ids.get(rank).is_some_and(|id| !flying.contains(id));
            if free && best.is_none_or(|(best_rank, _)| rank < best_rank) {
                best = Some((rank, index));
            }
        }
        let (rank, index) = best?;
        let game_id = self.slots[index].games()[rank].game_id;
        let mut players = Vec::new();
        for slot in &mut self.slots {
            let played = slot.games().iter().any(|game| game.game_id == game_id);
            if played && !slot.resolved.contains(&game_id) && slot.claimed.insert(game_id) {
                players.push(slot.player.puuid.clone());
            }
        }
        Some((game_id, players))
    }

    fn nothing_left(&self) -> bool {
        self.throttled
            || (self.to_ask.is_empty()
                && self
                    .slots
                    .iter()
                    .all(|slot| !matches!(slot.history, History::Pending))
                && self.idle)
    }

    /// La forme des dix joueurs, sur les fenêtres de `SCOUT_WINDOWS`.
    fn snapshot(&self) -> ScoutReport {
        self.slots
            .iter()
            .map(|slot| {
                let games = slot.games();
                let champion = slot.player.champion_id.unwrap_or(0);
                let windows = SCOUT_WINDOWS
                    .iter()
                    .map(|&window| (window, form(games, &slot.impacts, champion, window)))
                    .collect();
                let pending = games
                    .iter()
                    .filter(|game| !slot.resolved.contains(&game.game_id))
                    .count();
                let report = PlayerForm {
                    champion_id: slot.player.champion_id,
                    team: slot.player.team,
                    ready: !matches!(slot.history, History::Pending),
                    windows,
                    pending,
                    failed: matches!(slot.history, History::Failed),
                };
                (slot.player.puuid.clone(), report)
            })
            .collect()
    }
}

/// Le dernier modèle de win chance ; `None` s'il n'y en a pas ou s'il ne se lit pas.
pub(crate) async fn load_model(db: &Db) -> Option<Arc<WinModel>> {
    let stored = latest_artifact(db, "winprob").await.ok()??;
    WinModel::from_json(&stored.content).ok().map(Arc::new)
}

/// L'éclaireur est actif : la collecte se tait.
fn set_active(shared: &Shared, active: bool) {
    shared.scout_active.send_if_modified(|current| {
        let changed = *current != active;
        *current = active;
        changed
    });
}

/// Éclaireur (`Scout`, SPEC-33).
pub struct Scout<L> {
    shared: Arc<Shared>,
    lcu: Arc<L>,
    run: Option<Run>,
}

impl<L: Lcu> Scout<L> {
    /// Éclaireur neuf ; démarre quand [`Shared::players`] donne dix joueurs, s'arrête à `None`.
    #[must_use]
    pub fn new(shared: Arc<Shared>, lcu: Arc<L>) -> Self {
        Self {
            shared,
            lcu,
            run: None,
        }
    }

    /// Suit [`Shared::players`] : un éclairage neuf pour d'autres joueurs, rien de plus pour les mêmes,
    /// l'arrêt (résultats en retard jetés) quand la partie est finie.
    async fn follow(&mut self) {
        let players = self.shared.players.borrow().clone();
        let Some(players) = players else {
            if self.run.take().is_some() {
                set_active(&self.shared, false);
                self.shared.publish(Event::Scout(None));
            }
            return;
        };
        if self
            .run
            .as_ref()
            .is_some_and(|run| run.same_players(&players))
        {
            return;
        }
        let model = load_model(&self.shared.db).await;
        self.run = Some(Run::new(players, model));
        set_active(&self.shared, true);
    }
}

impl<L: Lcu + 'static> Step for Scout<L> {
    fn name(&self) -> &'static str {
        "éclaireur"
    }

    async fn step(&mut self) -> Duration {
        self.follow().await;
        let idle = Duration::from_secs_f64(POLL_INTERVAL_S);
        let Some(run) = self.run.as_mut().filter(|run| run.active) else {
            return idle;
        };
        let mut report = None;
        match run.advance(&self.shared, &self.lcu).await {
            Ok(true) => report = Some(run.snapshot()),
            Ok(false) => {}
            Err(error) => {
                // Une erreur qui se répéterait à chaque tour tairait la collecte toute la partie.
                run.close();
                let message = format!("Éclaireur : lecture ou écriture impossible ({error})");
                self.shared.alert_once("éclaireur", message);
            }
        }
        let waiting = run.active && !run.yielded && !run.in_flight.is_empty();
        set_active(&self.shared, run.active);
        if let Some(report) = report {
            self.shared.publish(Event::Scout(Some(report)));
        }
        // Le pas a déjà attendu une tâche : tant qu'il en reste en vol, il repart aussitôt.
        if waiting { Duration::ZERO } else { idle }
    }
}
