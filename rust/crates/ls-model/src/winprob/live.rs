//! État de partie depuis la Live Client API (`winprob/live.py`, SPEC-20 §4.1 et §6).
//!
//! Champs vérifiés au spike du 2026-10-02 : `gameData.gameTime`, `allPlayers[*]` (`team`
//! ORDER/CHAOS, `level`, `scores.creepScore`, `isDead`, `respawnTimer`, pas d'or pour les
//! adversaires) et `events.Events` (`ChampionKill`, `TurretKilled`, `InhibKilled`, `DragonKill`,
//! `HeraldKill`, `HordeKill`, `BaronKill`).
//!
//! Les événements sont convertis en événements de timeline LCU et rejoués par le même [`Replay`]
//! que `state` : un même état donne la même win chance, d'où qu'il vienne (§11.3). La lecture
//! HTTP (`fetch`) est hors périmètre : phase 5 (`ls-live`).

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::raw::Event;
use crate::winprob::state::{BLUE, RED, Replay, State};

/// `gameData` de `allgamedata`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameData {
    /// Secondes écoulées depuis le début de la partie.
    #[serde(default)]
    pub game_time: Option<f64>,
}

/// Score d'un joueur.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scores {
    /// CS (arrondi à la dizaine par l'API).
    #[serde(default)]
    pub creep_score: i64,
}

/// Joueur de `allPlayers`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LivePlayer {
    /// `ORDER` (bleu) ou `CHAOS` (rouge).
    pub team: String,
    /// Niveau.
    #[serde(default)]
    pub level: i64,
    /// Scores.
    #[serde(default)]
    pub scores: Scores,
    /// Mort à l'instant.
    #[serde(default)]
    pub is_dead: bool,
    /// Secondes de réapparition restantes.
    #[serde(default)]
    pub respawn_timer: f64,
    /// Nom d'invocateur.
    #[serde(default)]
    pub summoner_name: Option<String>,
    /// Nom de jeu Riot.
    #[serde(default)]
    pub riot_id_game_name: Option<String>,
    /// Identifiant Riot complet (`nom#tag`).
    #[serde(default)]
    pub riot_id: Option<String>,
    /// Champion, préfixé de `game_character_displayname_`.
    #[serde(default)]
    pub raw_champion_name: Option<String>,
    /// Poste (`TOP`, `JUNGLE`, `MIDDLE`, `BOTTOM`, `UTILITY`), vide tant qu'il n'est pas connu.
    #[serde(default)]
    pub position: Option<String>,
}

/// Événement de la Live Client API.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct LiveEvent {
    /// Type : `ChampionKill`, `TurretKilled`, `DragonKill`, ...
    pub event_name: String,
    /// Secondes de partie.
    pub event_time: f64,
    /// Tueur.
    #[serde(default)]
    pub killer_name: Option<String>,
    /// Victime d'un `ChampionKill`.
    #[serde(default)]
    pub victim_name: Option<String>,
    /// Assistants.
    #[serde(default)]
    pub assisters: Vec<String>,
    /// Tour détruite (`Turret_TChaos_...`).
    #[serde(default)]
    pub turret_killed: Option<String>,
    /// Inhibiteur détruit.
    #[serde(default)]
    pub inhib_killed: Option<String>,
    /// `Elder` pour le dragon Ancien.
    #[serde(default)]
    pub dragon_type: Option<String>,
}

/// Liste d'événements de `events`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct LiveEvents {
    /// Événements dans l'ordre.
    #[serde(default)]
    pub events: Vec<LiveEvent>,
}

/// `allgamedata` de la Live Client API (champs lus par le modèle).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveData {
    /// Données de la partie.
    #[serde(default)]
    pub game_data: GameData,
    /// Les dix joueurs.
    #[serde(default)]
    pub all_players: Vec<LivePlayer>,
    /// Événements.
    #[serde(default)]
    pub events: LiveEvents,
}

/// Formes sous lesquelles les événements nomment ce joueur.
#[must_use]
pub fn player_names(player: &LivePlayer) -> Vec<String> {
    let riot_id = player.riot_id.clone().unwrap_or_default();
    let short = riot_id.split('#').next().unwrap_or("").to_owned();
    [
        player.summoner_name.clone().unwrap_or_default(),
        player.riot_id_game_name.clone().unwrap_or_default(),
        riot_id,
        short,
    ]
    .into_iter()
    .filter(|n| !n.is_empty())
    .collect()
}

/// Événement Live Client vers événement de timeline LCU ; `None` s'il n'est pas suivi.
#[must_use]
pub fn timeline_event(e: &LiveEvent, pid_of: &BTreeMap<String, i64>) -> Option<Event> {
    let pid = |name: Option<&str>| pid_of.get(name.unwrap_or("")).copied().unwrap_or(0);
    #[allow(clippy::cast_possible_truncation)]
    let base = Event {
        timestamp: (e.event_time * 1000.0) as i64,
        killer_id: pid(e.killer_name.as_deref()),
        assisting_participant_ids: e
            .assisters
            .iter()
            .filter_map(|a| pid_of.get(a).copied())
            .collect(),
        ..Event::default()
    };
    let name = e.event_name.as_str();
    if name == "ChampionKill" {
        return Some(Event {
            kind: "CHAMPION_KILL".to_owned(),
            victim_id: pid(e.victim_name.as_deref()),
            ..base
        });
    }
    for (key, building, killed) in [
        ("TurretKilled", "TOWER_BUILDING", &e.turret_killed),
        ("InhibKilled", "INHIBITOR_BUILDING", &e.inhib_killed),
    ] {
        if name == key {
            let owner = if killed.as_deref()?.contains("TChaos") {
                RED
            } else {
                BLUE
            };
            return Some(Event {
                kind: "BUILDING_KILL".to_owned(),
                building_type: building.to_owned(),
                team_id: owner,
                ..base
            });
        }
    }
    let (monster, sub) = match name {
        "DragonKill" if e.dragon_type.as_deref() == Some("Elder") => ("DRAGON", "ELDER_DRAGON"),
        "DragonKill" => ("DRAGON", ""),
        "HeraldKill" => ("RIFTHERALD", ""),
        "HordeKill" => ("HORDE", ""),
        "BaronKill" => ("BARON_NASHOR", ""),
        _ => return None,
    };
    Some(Event {
        kind: "ELITE_MONSTER_KILL".to_owned(),
        monster_type: monster.to_owned(),
        monster_sub_type: sub.to_owned(),
        ..base
    })
}

/// Vecteur d'état (différences bleu moins rouge) à l'instant `gameData.gameTime`.
///
/// Joueurs morts et temps restant viennent de `isDead` et `respawnTimer`, exacts, là où la
/// timeline doit les déduire. Pas d'or : l'API ne le sert pas pour les adversaires, `gold` reste à
/// 0 (le Python n'avait pas la clé). `None` sans `gameTime` ou avec une équipe inconnue.
#[must_use]
pub fn state_from_live(data: &LiveData) -> Option<State> {
    let t_ms = data.game_data.game_time? * 1000.0;
    let players = &data.all_players;
    let mut teams = BTreeMap::new();
    let mut pid_of = BTreeMap::new();
    for (i, p) in (1_i64..).zip(players) {
        let team = match p.team.as_str() {
            "ORDER" => BLUE,
            "CHAOS" => RED,
            _ => return None,
        };
        teams.insert(i, team);
        for form in player_names(p) {
            pid_of.insert(form, i);
        }
    }
    let mut replay = Replay::new(teams);
    for (i, p) in (1_i64..).zip(players) {
        replay.level.insert(i, p.level);
        replay.cs.insert(i, p.scores.creep_score);
        if p.is_dead {
            replay.deaths.insert(i, (t_ms, p.respawn_timer));
        }
    }
    for e in &data.events.events {
        if let Some(event) = timeline_event(e, &pid_of) {
            // Rejoue l'événement sans toucher aux morts : la partie sait déjà qui est mort.
            let deaths = replay.deaths.clone();
            replay.event(&event);
            replay.deaths = deaths;
        }
    }
    let mut state = replay.state(t_ms);
    state.gold = 0.0;
    Some(state)
}
