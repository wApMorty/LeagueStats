//! État de partie vers variables de la win chance (`winprob/state.py`, SPEC-20 §4.1).
//!
//! Fonctions pures : la timeline LCU (une image par minute plus les événements `CHAMPION_KILL`,
//! `BUILDING_KILL`, `ELITE_MONSTER_KILL`) est rejouée dans l'ordre et chaque état est une
//! différence bleu moins rouge. Le même rejeu sert la Live Client API ([`crate::winprob::live`]).
//! Les joueurs sont parcourus par `participantId` croissant (le brut LCU les liste ainsi).

use std::collections::BTreeMap;

use ls_domain::config::winprob::{BARON_BUFF_S, ELDER_BUFF_S, RESPAWN_BASE_S, SOUL_DRAGONS};

use crate::raw::{Event, Frame, Game, Timeline};

/// Équipe bleue (`teamId` 100).
pub const BLUE: i64 = 100;
/// Équipe rouge (`teamId` 200).
pub const RED: i64 = 200;

/// Variables du modèle ; `gold` est calculé en plus mais hors modèle (absent de la Live Client
/// API), pour mesurer ce que coûte son exclusion (SPEC-20 §4.1).
pub const FEATURES: [&str; 14] = [
    "time_min",
    "kills",
    "towers",
    "inhibitors",
    "dragons",
    "soul",
    "herald",
    "grubs",
    "baron",
    "elder",
    "level",
    "cs",
    "dead",
    "dead_s",
];

/// Équipe adverse (`_other`) : le rouge pour le bleu, le bleu pour tout le reste.
#[must_use]
pub fn other(team: i64) -> i64 {
    if team == BLUE { RED } else { BLUE }
}

/// Un état de partie : différences bleu moins rouge, plus l'a priori de draft (`draft`, 0 quand il
/// n'est pas renseigné). Les compteurs sont des entiers stockés en `f64`, exacts.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct State {
    /// Minutes écoulées.
    pub time_min: f64,
    /// Différence de kills.
    pub kills: f64,
    /// Différence de tours détruites.
    pub towers: f64,
    /// Différence d'inhibiteurs détruits.
    pub inhibitors: f64,
    /// Différence de dragons.
    pub dragons: f64,
    /// Âme du dragon : +1 bleu, -1 rouge, 0 sinon.
    pub soul: f64,
    /// Différence de Hérauts.
    pub herald: f64,
    /// Différence de larves.
    pub grubs: f64,
    /// Buff de Nashor actif : +1 bleu, -1 rouge.
    pub baron: f64,
    /// Buff du dragon Ancien actif : +1 bleu, -1 rouge.
    pub elder: f64,
    /// Différence de niveaux cumulés.
    pub level: f64,
    /// Différence de CS cumulés.
    pub cs: f64,
    /// Différence d'or total (hors modèle).
    pub gold: f64,
    /// Différence de joueurs morts.
    pub dead: f64,
    /// Différence de secondes de réapparition restantes.
    pub dead_s: f64,
    /// Logit de draft (point de vue bleu), constant sur la partie.
    pub draft: f64,
}

impl State {
    /// Valeur d'une variable par son nom (`state[name]`), `None` pour un nom inconnu.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<f64> {
        Some(match name {
            "time_min" => self.time_min,
            "kills" => self.kills,
            "towers" => self.towers,
            "inhibitors" => self.inhibitors,
            "dragons" => self.dragons,
            "soul" => self.soul,
            "herald" => self.herald,
            "grubs" => self.grubs,
            "baron" => self.baron,
            "elder" => self.elder,
            "level" => self.level,
            "cs" => self.cs,
            "gold" => self.gold,
            "dead" => self.dead,
            "dead_s" => self.dead_s,
            "draft" => self.draft,
            _ => return None,
        })
    }

    /// Les variables de [`FEATURES`], dans l'ordre (`to_vector`).
    #[must_use]
    pub fn to_vector(&self) -> [f64; 14] {
        [
            self.time_min,
            self.kills,
            self.towers,
            self.inhibitors,
            self.dragons,
            self.soul,
            self.herald,
            self.grubs,
            self.baron,
            self.elder,
            self.level,
            self.cs,
            self.dead,
            self.dead_s,
        ]
    }

    /// Copie de l'état avec l'a priori de draft renseigné.
    #[must_use]
    pub fn with_draft(mut self, draft: f64) -> Self {
        self.draft = draft;
        self
    }
}

/// Temps de réapparition en secondes : base par niveau, majoré après 15 min (`_respawn_s`).
#[must_use]
pub fn respawn_s(level: i64, t_s: f64) -> f64 {
    let index = usize::try_from(level.clamp(1, 18) - 1).unwrap_or(0);
    let base = RESPAWN_BASE_S[index];
    let m = t_s / 60.0;
    let tif = if m <= 15.0 {
        0.0
    } else if m <= 30.0 {
        (2.0 * (m - 15.0)).ceil() * 0.00425
    } else if m <= 45.0 {
        0.1275 + (2.0 * (m - 30.0)).ceil() * 0.003
    } else {
        0.1725 + (2.0 * (m.min(55.0) - 45.0)).ceil() * 0.0145
    };
    base * (1.0 + tif)
}

/// Compteurs cumulés d'une équipe.
#[derive(Debug, Clone, Copy, Default)]
struct Counts {
    kills: i64,
    towers: i64,
    inhibitors: i64,
    dragons: i64,
    herald: i64,
    grubs: i64,
}

/// Niveau, mort (0 ou 1) et secondes de réapparition restantes de chaque joueur : les variables
/// de [`State`] qui sont des sommes par joueur, avant leur différence d'équipes.
#[derive(Debug, Clone, PartialEq)]
pub struct Players {
    /// Niveau de chaque joueur.
    pub level: BTreeMap<i64, f64>,
    /// 1 si le joueur est mort à l'instant, 0 sinon.
    pub dead: BTreeMap<i64, f64>,
    /// Secondes de réapparition restantes.
    pub dead_s: BTreeMap<i64, f64>,
}

/// Mort d'un joueur : instant (ms) et durée de réapparition (s).
type Death = (f64, f64);

/// Compteurs cumulés par équipe, mis à jour événement par événement (`_Replay`).
#[derive(Debug, Clone)]
pub struct Replay {
    teams: BTreeMap<i64, i64>,
    count: [Counts; 2],
    baron_t: [Option<f64>; 2],
    elder_t: [Option<f64>; 2],
    /// Instant de la mort et réapparition de chaque joueur (la Live Client API les impose).
    pub(crate) deaths: BTreeMap<i64, Death>,
    killers: BTreeMap<i64, Vec<i64>>,
    /// Niveau de chaque joueur.
    pub(crate) level: BTreeMap<i64, i64>,
    /// CS de chaque joueur.
    pub(crate) cs: BTreeMap<i64, i64>,
    gold: BTreeMap<i64, i64>,
}

/// Rang d'une équipe dans les tableaux à deux cases (bleu 0, rouge 1).
fn slot(team: i64) -> usize {
    usize::from(team != BLUE)
}

impl Replay {
    /// Rejeu vide pour les joueurs `teams` (`participantId` vers `teamId`).
    #[must_use]
    pub fn new(teams: BTreeMap<i64, i64>) -> Self {
        let zeros = |value: i64| teams.keys().map(|&p| (p, value)).collect();
        Replay {
            count: [Counts::default(); 2],
            baron_t: [None; 2],
            elder_t: [None; 2],
            deaths: BTreeMap::new(),
            killers: BTreeMap::new(),
            level: zeros(1),
            cs: zeros(0),
            gold: zeros(0),
            teams,
        }
    }

    /// Rejeu des joueurs d'une partie.
    #[must_use]
    pub fn for_game(game: &Game) -> Self {
        Self::new(teams_of(game))
    }

    /// Reprend les niveaux, CS et or de l'image.
    pub fn frame(&mut self, frame: &Frame) {
        for (key, pf) in &frame.participant_frames {
            let Ok(pid) = key.parse::<i64>() else {
                continue;
            };
            if self.teams.contains_key(&pid) {
                self.level.insert(pid, pf.level);
                self.cs
                    .insert(pid, pf.minions_killed + pf.jungle_minions_killed);
                self.gold.insert(pid, pf.total_gold);
            }
        }
    }

    /// Applique l'événement ; `false` s'il n'est pas de ceux que le modèle suit.
    pub fn event(&mut self, e: &Event) -> bool {
        let ts = e.timestamp;
        if e.kind == "CHAMPION_KILL" && self.teams.contains_key(&e.victim_id) {
            let victim = e.victim_id;
            let victim_team = self.teams[&victim];
            self.count[slot(other(victim_team))].kills += 1;
            let level = self.level.get(&victim).copied().unwrap_or(1);
            #[allow(clippy::cast_precision_loss)]
            self.deaths
                .insert(victim, (ts as f64, respawn_s(level, ts as f64 / 1000.0)));
            let killers = std::iter::once(&e.killer_id)
                .chain(&e.assisting_participant_ids)
                .copied()
                .filter(|p| self.teams.get(p).is_some_and(|&t| t != victim_team))
                .collect();
            self.killers.insert(victim, killers);
        } else if e.kind == "BUILDING_KILL" {
            // `teamId` est le propriétaire du bâtiment détruit.
            if ![BLUE, RED].contains(&e.team_id) {
                return false;
            }
            let count = &mut self.count[slot(other(e.team_id))];
            match e.building_type.as_str() {
                "TOWER_BUILDING" => count.towers += 1,
                "INHIBITOR_BUILDING" => count.inhibitors += 1,
                _ => return false,
            }
        } else if e.kind == "ELITE_MONSTER_KILL" && self.teams.contains_key(&e.killer_id) {
            let team = slot(self.teams[&e.killer_id]);
            #[allow(clippy::cast_precision_loss)]
            let at = Some(ts as f64);
            match (e.monster_type.as_str(), e.monster_sub_type.as_str()) {
                ("DRAGON", "ELDER_DRAGON") => self.elder_t[team] = at,
                ("DRAGON", _) => self.count[team].dragons += 1,
                ("BARON_NASHOR", _) => self.baron_t[team] = at,
                ("RIFTHERALD", _) => self.count[team].herald += 1,
                ("HORDE", _) => self.count[team].grubs += 1,
                _ => return false,
            }
        } else {
            return false;
        }
        true
    }

    /// Niveau, mort et réapparition restante de chaque joueur à `t_ms`.
    #[must_use]
    pub fn players(&self, t_ms: f64) -> Players {
        let left = |p: &i64| {
            self.deaths
                .get(p)
                .map_or(0.0, |&(d, r)| (d + r * 1000.0 - t_ms) / 1000.0)
        };
        Players {
            level: self.level.iter().map(|(&p, &v)| (p, level_f(v))).collect(),
            dead: self
                .teams
                .keys()
                .map(|p| (*p, f64::from(u8::from(left(p) > 0.0))))
                .collect(),
            dead_s: self.teams.keys().map(|p| (*p, left(p).max(0.0))).collect(),
        }
    }

    /// État de la partie à `t_ms` (sans a priori de draft).
    #[must_use]
    pub fn state(&self, t_ms: f64) -> State {
        let active = |started: Option<f64>, buff_s: f64| {
            started.is_some_and(|s| (0.0..=buff_s * 1000.0).contains(&(t_ms - s)))
        };
        let signed = |blue: bool, red: bool| f64::from(i32::from(blue) - i32::from(red));
        let by_team = |values: &BTreeMap<i64, f64>| {
            let sum = |team| {
                crate::stats::py_sum(
                    values
                        .iter()
                        .filter(|&(p, _)| self.teams[p] == team)
                        .map(|(_, &v)| v),
                )
            };
            sum(BLUE) - sum(RED)
        };
        let int_by_team = |values: &BTreeMap<i64, i64>| {
            let sum = |team| -> i64 {
                values
                    .iter()
                    .filter(|&(p, _)| self.teams[p] == team)
                    .map(|(_, &v)| v)
                    .sum()
            };
            level_f(sum(BLUE) - sum(RED))
        };
        let c = &self.count;
        let per_player = self.players(t_ms);
        let soul = |team: usize| c[team].dragons >= SOUL_DRAGONS;
        let diff = |f: fn(&Counts) -> i64| level_f(f(&c[0]) - f(&c[1]));
        State {
            time_min: t_ms / 60_000.0,
            soul: signed(soul(0), soul(1)),
            baron: signed(
                active(self.baron_t[0], BARON_BUFF_S),
                active(self.baron_t[1], BARON_BUFF_S),
            ),
            elder: signed(
                active(self.elder_t[0], ELDER_BUFF_S),
                active(self.elder_t[1], ELDER_BUFF_S),
            ),
            level: int_by_team(&self.level),
            cs: int_by_team(&self.cs),
            gold: int_by_team(&self.gold),
            dead: by_team(&per_player.dead),
            dead_s: by_team(&per_player.dead_s),
            kills: diff(|k| k.kills),
            towers: diff(|k| k.towers),
            inhibitors: diff(|k| k.inhibitors),
            dragons: diff(|k| k.dragons),
            herald: diff(|k| k.herald),
            grubs: diff(|k| k.grubs),
            draft: 0.0,
        }
    }

    /// Tueur et assistants de la dernière mort de chaque joueur.
    #[must_use]
    pub fn killers(&self) -> BTreeMap<i64, Vec<i64>> {
        self.killers.clone()
    }
}

/// Entier de jeu (niveau, compteur) en flottant exact.
#[allow(clippy::cast_precision_loss)]
fn level_f(value: i64) -> f64 {
    value as f64
}

/// `participantId` vers `teamId` d'une partie.
#[must_use]
pub fn teams_of(game: &Game) -> BTreeMap<i64, i64> {
    game.participants
        .iter()
        .map(|p| (p.participant_id, p.team_id))
        .collect()
}

/// Un pas du rejeu : instant, événement (`None` pour une image) et état.
pub type Step<'a> = (i64, Option<&'a Event>, State);

/// Rejoue une partie : un état après chaque événement suivi (événement donné) et un par image
/// (événement `None`). Les événements d'une image utilisent le niveau et les CS de l'image
/// précédente.
#[must_use]
pub fn walk<'a>(game: &Game, timeline: &'a Timeline) -> Vec<Step<'a>> {
    let mut replay = Replay::for_game(game);
    let mut steps = Vec::new();
    for frame in &timeline.frames {
        for e in &frame.events {
            if replay.event(e) {
                #[allow(clippy::cast_precision_loss)]
                steps.push((e.timestamp, Some(e), replay.state(e.timestamp as f64)));
            }
        }
        replay.frame(frame);
        #[allow(clippy::cast_precision_loss)]
        steps.push((frame.timestamp, None, replay.state(frame.timestamp as f64)));
    }
    steps
}

/// `(événement, état juste avant, état juste après)` de chaque événement suivi.
///
/// Les deux états portent le même instant : seul l'événement les distingue, ce qui isole son effet
/// de la simple fuite du temps (SPEC-20 §5).
#[must_use]
pub fn transitions<'a>(game: &Game, timeline: &'a Timeline) -> Vec<(&'a Event, State, State)> {
    let mut replay = Replay::for_game(game);
    let mut out = Vec::new();
    for frame in &timeline.frames {
        for e in &frame.events {
            #[allow(clippy::cast_precision_loss)]
            let ts = e.timestamp as f64;
            let before = replay.state(ts);
            if replay.event(e) {
                out.push((e, before, replay.state(ts)));
            }
        }
        replay.frame(frame);
    }
    out
}

/// Intervalle entre deux événements suivis : états aux deux bouts, `players()` aux deux instants
/// et `killers` (tueur et assistants de la dernière mort de chaque joueur au début).
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    /// État juste après le premier événement.
    pub a: State,
    /// État juste avant le suivant.
    pub b: State,
    /// Joueurs à l'instant de `a`.
    pub players_a: Players,
    /// Joueurs à l'instant de `b`.
    pub players_b: Players,
    /// Tueur et assistants de la dernière mort de chaque joueur, au début de l'intervalle.
    pub killers: BTreeMap<i64, Vec<i64>>,
}

/// Intervalles entre événements suivis (`segments`) : entre deux événements, seuls le temps, les
/// niveaux (images) et la réapparition bougent, et `transitions` ne les couvre pas.
#[must_use]
pub fn segments(game: &Game, timeline: &Timeline) -> Vec<Segment> {
    let mut replay = Replay::for_game(game);
    let mut previous: Option<(State, Players, BTreeMap<i64, Vec<i64>>)> = None;
    let mut out = Vec::new();
    for frame in &timeline.frames {
        for e in &frame.events {
            #[allow(clippy::cast_precision_loss)]
            let ts = e.timestamp as f64;
            let before = (replay.state(ts), replay.players(ts));
            if replay.event(e) {
                if let Some((a, players_a, killers)) = previous.take() {
                    out.push(Segment {
                        a,
                        b: before.0,
                        players_a,
                        players_b: before.1,
                        killers,
                    });
                }
                previous = Some((replay.state(ts), replay.players(ts), replay.killers()));
            }
        }
        replay.frame(frame);
    }
    out
}

/// Un état par image (une par minute) : les lignes d'entraînement du modèle.
#[must_use]
pub fn frame_states(game: &Game, timeline: &Timeline) -> Vec<State> {
    walk(game, timeline)
        .into_iter()
        .filter(|(_, event, _)| event.is_none())
        .map(|(_, _, state)| state)
        .collect()
}

/// Étiquette de la partie : victoire bleue, `None` si l'issue est inconnue (`blue_win`).
#[must_use]
pub fn blue_win(game: &Game) -> Option<bool> {
    game.teams
        .iter()
        .find(|t| t.team_id == Some(BLUE) && matches!(t.win.as_deref(), Some("Win" | "Fail")))
        .map(|t| t.win.as_deref() == Some("Win"))
}
