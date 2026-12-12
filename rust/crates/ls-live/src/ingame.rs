//! Partie en cours, lue dans la Live Client API (`client/ingame.py`, SPEC-24 §4.9) : win chance par le
//! même suiveur que l'overlay de SPEC-20, série, objectifs et relevé des dix champions. Lecture seule.
//! Best-effort : aucune erreur ne sort de la tâche, une lecture impossible s'annonce une fois.

use std::borrow::Cow;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use ls_db::Db;
use ls_domain::config::lcu::{
    INGAME_GRACE_POLLS, INGAME_IDLE_POLL_S, INGAME_MAX_POINTS, INGAME_POLL_S, INGAME_SAMPLE_S,
};
use ls_domain::config::winprob::OVERLAY_TREND_S;
use ls_draft::reality::RosterEntry;
use ls_lcu::Lcu;
use ls_model::MatchupMatrix;
use ls_model::game_eval::GameEvaluator;
use ls_model::winprob::draft::{RAW_CHAMPION_PREFIX, live_draft};
use ls_model::winprob::live::{LiveData, LivePlayer, player_names, state_from_live};
use ls_model::winprob::model::WinModel;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::event::Event;
use crate::scout::load_model;
use crate::shared::Shared;
use crate::supervise::Step;

/// Phase du client pendant la partie.
const IN_PROGRESS: &str = "InProgress";

/// Événements de la Live Client API marqués sur la courbe : nom, famille.
const OBJECTIVES: [(&str, &str); 5] = [
    ("DragonKill", "dragon"),
    ("HeraldKill", "herald"),
    ("BaronKill", "baron"),
    ("TurretKilled", "turret"),
    ("InhibKilled", "inhibitor"),
];

/// Propriétaire d'une structure d'après son nom (`Turret_TOrder_...`).
const STRUCTURE_OWNER: [(&str, &str); 4] = [
    ("TOrder", "ORDER"),
    ("TChaos", "CHAOS"),
    ("T1", "ORDER"),
    ("T2", "CHAOS"),
];

/// Où en est la partie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

impl InGame {
    /// Hors lecture : rien d'affiché.
    fn blank(state: LiveState) -> Self {
        Self {
            state,
            game_time: 0.0,
            p: None,
            delta: None,
            series: Vec::new(),
            objectives: Vec::new(),
            me: None,
            roster: Vec::new(),
        }
    }
}

/// Un objectif pris.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Objective {
    /// Temps de jeu, en secondes.
    pub t: f64,
    /// `dragon`, `herald`, `baron`, `turret` ou `inhibitor`.
    pub kind: Cow<'static, str>,
    /// `ORDER` ou `CHAOS`, si l'équipe est connue.
    pub team: Option<String>,
}

/// Mon joueur dans `allPlayers` : celui que `activePlayer` désigne (aucun : spectateur).
fn my_player<'a>(live: &'a LiveData, data: &Value) -> Option<(usize, &'a LivePlayer)> {
    let active = data.get("activePlayer");
    let mine: Vec<&str> = ["summonerName", "riotId", "riotIdGameName"]
        .iter()
        .filter_map(|key| active?.get(key)?.as_str())
        .collect();
    live.all_players.iter().enumerate().find(|(_, player)| {
        player_names(player)
            .iter()
            .any(|name| mine.contains(&name.as_str()))
    })
}

/// Ce que l'écran affiche de moi : champion, équipe, poste, niveau, or, objets, compétences.
fn me_of(live: &LiveData, data: &Value) -> Option<Value> {
    let (index, _) = my_player(live, data)?;
    let player = data.pointer(&format!("/allPlayers/{index}"))?;
    let active = data.get("activePlayer")?;
    let field = |key: &str| player.get(key).cloned().unwrap_or(Value::Null);
    // `null` quand l'API ne sert pas `items` (« achats indisponibles ») ; `[]` : rien d'acheté.
    let items = player.get("items").and_then(Value::as_array).map(|items| {
        items
            .iter()
            .map(|item| {
                json!({
                    "id": item.get("itemID"),
                    "name": item.get("displayName"),
                    "slot": item.get("slot"),
                    "count": item.get("count").cloned().unwrap_or(json!(1)),
                    "price": item.get("price"),
                })
            })
            .collect::<Vec<_>>()
    });
    let abilities: serde_json::Map<String, Value> = active
        .get("abilities")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(key, _)| key.as_str() != "Passive")
        .map(|(key, ability)| {
            let level = ability.get("abilityLevel").cloned();
            (key.clone(), level.unwrap_or(Value::Null))
        })
        .collect();
    Some(json!({
        "champion": field("championName"),
        "team": field("team"),
        "position": field("position"),
        "level": field("level"),
        "gold": active.get("currentGold"),
        "items": items,
        "abilities": abilities,
    }))
}

/// Les dix joueurs de `allPlayers` : champion, nom brut, équipe et poste (`""` si absent). Aucune
/// identité de joueur (`summonerName`, `riotId`) : seuls le champion et son poste sortent.
fn roster_of(data: &Value) -> Vec<RosterEntry> {
    let text = |player: &Value, key: &str| {
        player
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let players = data.get("allPlayers").and_then(Value::as_array);
    players
        .into_iter()
        .flatten()
        .map(|player| {
            let raw = text(player, "rawChampionName");
            RosterEntry {
                champion: text(player, "championName"),
                raw: raw
                    .strip_prefix(RAW_CHAMPION_PREFIX)
                    .map_or_else(|| raw.clone(), str::to_owned),
                team: text(player, "team"),
                position: text(player, "position"),
            }
        })
        .collect()
}

/// Dragons, Héraut, Nashor, tours et inhibiteurs pris. Sans tueur connu, une tour ou un inhibiteur
/// tombé revient au camp opposé à son propriétaire.
fn objectives_of(live: &LiveData) -> Vec<Objective> {
    let mut teams: BTreeMap<String, &str> = BTreeMap::new();
    for player in &live.all_players {
        for name in player_names(player) {
            teams.insert(name, player.team.as_str());
        }
    }
    let mut found = Vec::new();
    for event in &live.events.events {
        let Some((_, kind)) = OBJECTIVES
            .iter()
            .find(|(name, _)| *name == event.event_name)
        else {
            continue;
        };
        let killer = event.killer_name.as_deref().unwrap_or("");
        let mut team = teams.get(killer).map(|team| (*team).to_owned());
        if team.is_none() {
            let structure = [&event.turret_killed, &event.inhib_killed]
                .into_iter()
                .flatten()
                .find(|name| !name.is_empty())
                .map_or("", String::as_str);
            let owner = STRUCTURE_OWNER
                .iter()
                .find(|(key, _)| structure.contains(&format!("_{key}_")))
                .map(|(_, owner)| *owner);
            team = match owner {
                Some("ORDER") => Some("CHAOS".to_owned()),
                Some("CHAOS") => Some("ORDER".to_owned()),
                _ => None,
            };
        }
        found.push(Objective {
            t: event.event_time,
            kind: (*kind).into(),
            team,
        });
    }
    found
}

/// Évaluateur de draft de la base, pour l'a priori de la win chance.
struct DraftReader {
    matrix: MatchupMatrix,
    evaluator: GameEvaluator,
}

impl DraftReader {
    /// `None` si la base ne se lit pas : la win chance reste affichée, sans a priori.
    async fn load(db: &Db) -> Option<Self> {
        let matrix = MatchupMatrix::load(db).await.ok()?;
        let evaluator = GameEvaluator::load(db, &matrix).await.ok()?;
        Some(Self { matrix, evaluator })
    }
}

/// Win chance de l'équipe du joueur, et sa variation sur la dernière minute (`overlay.Tracker`).
struct Tracker {
    model: Arc<WinModel>,
    reader: Option<DraftReader>,
    /// Lu une fois, dès que les dix postes sont connus ; 0 si la base ne se lit pas.
    draft: Option<f64>,
    history: VecDeque<(f64, f64)>,
}

impl Tracker {
    async fn new(model: Arc<WinModel>, db: &Db) -> Self {
        let reader = DraftReader::load(db).await;
        Self {
            model,
            draft: reader.is_none().then_some(0.0),
            reader,
            history: VecDeque::new(),
        }
    }

    /// `(p, delta)` à `game_time` ; `None` si l'instantané est incomplet (équipe inconnue).
    fn update(&mut self, live: &LiveData, data: &Value, game_time: f64) -> Option<(f64, f64)> {
        let state = state_from_live(live)?;
        if self.draft.is_none()
            && let Some(reader) = &self.reader
        {
            let resolve = |name: &str| reader.matrix.id_of(name);
            self.draft = live_draft(live, &reader.evaluator, resolve);
        }
        let mut p = self
            .model
            .predict(&state.with_draft(self.draft.unwrap_or(0.0)));
        // Spectateur ou joueur introuvable : point de vue de l'équipe bleue.
        let ordered = my_player(live, data).is_none_or(|(_, player)| player.team == "ORDER");
        if !ordered {
            p = 1.0 - p;
        }
        self.history.push_back((game_time, p));
        while self
            .history
            .front()
            .is_some_and(|&(t, _)| t < game_time - OVERLAY_TREND_S)
        {
            self.history.pop_front();
        }
        let first = self.history.front().map_or(p, |&(_, first)| first);
        Some((p, p - first))
    }
}

/// Suiveur de la partie (`LiveGame`).
pub struct LiveGame<L> {
    shared: Arc<Shared>,
    lcu: Arc<L>,
    tracker: Option<Tracker>,
    /// Le modèle a été cherché pour cette partie.
    tried: bool,
    series: Vec<(f64, f64)>,
    /// Une partie a été lue depuis le dernier « idle ».
    seen: bool,
    misses: u32,
    last_time: Option<f64>,
    last_state: Option<LiveState>,
    last_error: Option<&'static str>,
    /// Dernière lecture publiée, gardée pour « ended ».
    last: Option<InGame>,
}

impl<L: Lcu> LiveGame<L> {
    /// Suiveur neuf.
    #[must_use]
    pub fn new(shared: Arc<Shared>, lcu: Arc<L>) -> Self {
        Self {
            shared,
            lcu,
            tracker: None,
            tried: false,
            series: Vec::new(),
            seen: false,
            misses: 0,
            last_time: None,
            last_state: None,
            last_error: None,
            last: None,
        }
    }

    fn publish(&mut self, game: InGame) {
        self.last_state = Some(game.state);
        self.shared.ingame.send_replace(Some(game.clone()));
        self.shared.publish(Event::InGame(Box::new(game)));
    }

    /// Hors partie : la partie qui vient de finir passe en « ended », sinon « idle » (une fois).
    fn leave_game(&mut self) {
        if self.seen {
            self.end();
        } else if self.last_state.is_none() {
            self.publish(InGame::blank(LiveState::Idle));
        }
    }

    /// La série et la dernière lecture sont gardées jusqu'à la partie suivante.
    fn end(&mut self) {
        self.seen = false;
        if self.last_state != Some(LiveState::Ended) {
            let last = self
                .last
                .clone()
                .unwrap_or_else(|| InGame::blank(LiveState::Ended));
            self.publish(InGame {
                state: LiveState::Ended,
                series: self.series.clone(),
                ..last
            });
        }
    }

    /// Un tour : lit la Live Client API et publie. Rend l'attente avant le suivant.
    async fn tick(&mut self) -> Result<f64, &'static str> {
        let in_progress = self.shared.phase.borrow().phase.as_deref() == Some(IN_PROGRESS);
        if !in_progress {
            self.leave_game();
            return Ok(INGAME_IDLE_POLL_S);
        }
        let Some(data) = self.lcu.live().await else {
            self.misses += 1;
            if self.seen && self.misses >= INGAME_GRACE_POLLS {
                self.end();
            }
            return Ok(INGAME_POLL_S);
        };
        (self.misses, self.seen) = (0, true);
        self.read(&data).await?;
        Ok(INGAME_POLL_S)
    }

    /// Une lecture : win chance, série, objectifs. Un instantané incomplet (chargement) n'en publie rien.
    async fn read(&mut self, data: &Value) -> Result<(), &'static str> {
        const INCOMPLETE: &str = "instantané incomplet";
        let live: LiveData = serde_json::from_value(data.clone()).map_err(|_| INCOMPLETE)?;
        let game_time = live.game_data.game_time.ok_or(INCOMPLETE)?;
        if self.last_time.is_some_and(|last| game_time < last - 1.0) {
            // Une autre partie.
            (self.series, self.tracker, self.tried) = (Vec::new(), None, false);
        }
        self.last_time = Some(game_time);
        if self.tracker.is_none() && !self.tried {
            self.tried = true;
            if let Some(model) = load_model(&self.shared.db).await {
                self.tracker = Some(Tracker::new(model, &self.shared.db).await);
            }
        }
        let (mut p, mut delta) = (None, None);
        if let Some(tracker) = self.tracker.as_mut() {
            let (now, change) = tracker.update(&live, data, game_time).ok_or(INCOMPLETE)?;
            (p, delta) = (Some(now), Some(change));
            let sampled = self
                .series
                .last()
                .is_none_or(|&(t, _)| game_time - t >= INGAME_SAMPLE_S);
            if sampled {
                self.series.push((game_time, now));
                let extra = self.series.len().saturating_sub(INGAME_MAX_POINTS);
                self.series.drain(..extra);
            }
        }
        let game = InGame {
            state: LiveState::Live,
            game_time,
            p,
            delta,
            series: self.series.clone(),
            objectives: objectives_of(&live),
            me: me_of(&live, data),
            roster: roster_of(data),
        };
        self.last = Some(game.clone());
        self.publish(game);
        Ok(())
    }
}

impl<L: Lcu + 'static> Step for LiveGame<L> {
    fn name(&self) -> &'static str {
        "partie en cours"
    }

    async fn step(&mut self) -> Duration {
        let wait = match self.tick().await {
            Ok(wait) => wait,
            Err(message) => {
                if self.last_error != Some(message) {
                    self.last_error = Some(message);
                    tracing::info!("[INFO] Écran « En partie » : lecture impossible ({message})");
                }
                INGAME_POLL_S
            }
        };
        Duration::from_secs_f64(wait)
    }
}
