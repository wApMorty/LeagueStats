//! Brut LCU lu par le modèle : structs `serde` partielles de `games/{id}`, de la timeline et de
//! l'écran de fin (SPEC-64 §4.1).
//!
//! Seuls les champs que le Python lit sont décodés. Un champ que le Python lit par `[...]` est
//! obligatoire ici (son absence rend une erreur de décodage, là où le Python levait `KeyError`) ;
//! un champ lu par `.get` porte `#[serde(default)]`.

use std::collections::BTreeMap;

use serde::Deserialize;

/// Point de la carte (`position` d'un événement ou d'une image). Un point sans coordonnées compte
/// pour absent ([`Position::is_set`]), comme le `{}` du Python.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
pub struct Position {
    /// Abscisse.
    #[serde(default)]
    pub x: Option<f64>,
    /// Ordonnée.
    #[serde(default)]
    pub y: Option<f64>,
}

impl Position {
    /// Vrai si le point porte au moins une coordonnée (un `{}` est faux, comme en Python).
    #[must_use]
    pub fn is_set(&self) -> bool {
        self.x.is_some() || self.y.is_some()
    }
}

/// Événement de la timeline. Les champs absents valent 0 ou la chaîne vide : l'événement n'entre
/// alors dans aucune branche du rejeu.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    /// Type (`CHAMPION_KILL`, `BUILDING_KILL`, `ELITE_MONSTER_KILL`, ...).
    #[serde(rename = "type")]
    pub kind: String,
    /// Instant, en ms de partie.
    pub timestamp: i64,
    /// Victime d'un `CHAMPION_KILL`.
    #[serde(default)]
    pub victim_id: i64,
    /// Tueur (0 : aucun joueur).
    #[serde(default)]
    pub killer_id: i64,
    /// Assistants.
    #[serde(default)]
    pub assisting_participant_ids: Vec<i64>,
    /// `TOWER_BUILDING` ou `INHIBITOR_BUILDING` d'un `BUILDING_KILL`.
    #[serde(default)]
    pub building_type: String,
    /// Propriétaire du bâtiment détruit.
    #[serde(default)]
    pub team_id: i64,
    /// Monstre d'un `ELITE_MONSTER_KILL`.
    #[serde(default)]
    pub monster_type: String,
    /// Sous-type du monstre (`ELDER_DRAGON`).
    #[serde(default)]
    pub monster_sub_type: String,
    /// Lieu de l'événement.
    #[serde(default)]
    pub position: Option<Position>,
}

/// Image d'un joueur à une minute.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParticipantFrame {
    /// Niveau.
    pub level: i64,
    /// Sbires tués.
    pub minions_killed: i64,
    /// Monstres de la jungle tués.
    pub jungle_minions_killed: i64,
    /// Or total gagné.
    pub total_gold: i64,
    /// Expérience (0 si absente).
    #[serde(default)]
    pub xp: f64,
    /// Position sur la carte.
    #[serde(default)]
    pub position: Option<Position>,
}

/// Image de la timeline (une par minute).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    /// Instant de l'image, en ms.
    pub timestamp: i64,
    /// Images des joueurs, clés `"1"` à `"10"`.
    pub participant_frames: BTreeMap<String, ParticipantFrame>,
    /// Événements survenus depuis l'image précédente.
    #[serde(default)]
    pub events: Vec<Event>,
}

/// Timeline LCU.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Timeline {
    /// Images, une par minute.
    #[serde(default)]
    pub frames: Vec<Frame>,
}

/// Statistiques d'un participant lues par le modèle. Les compteurs des métriques du coach sont
/// optionnels : le Python levait `KeyError` s'ils manquaient, ce que `compute_metrics` rend en erreur.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParticipantStats {
    /// Objet de quête de rôle (`null` ou absent : aucun).
    #[serde(default)]
    pub role_bound_item: Option<i64>,
    /// Partie écourtée par un vote de reddition précoce (remake).
    #[serde(default)]
    pub game_ended_in_early_surrender: bool,
    /// Victoire du participant (lue pour le joueur seulement).
    #[serde(default)]
    pub win: Option<bool>,
    /// Éliminations (lu par les métriques du coach ; absent : `None`, que le Python lisait par `[...]`).
    #[serde(default)]
    pub kills: Option<f64>,
    /// Morts (lu par les métriques du coach ; absent : `None`, que le Python lisait par `[...]`).
    #[serde(default)]
    pub deaths: Option<f64>,
    /// Assistances (lu par les métriques du coach ; absent : `None`, que le Python lisait par `[...]`).
    #[serde(default)]
    pub assists: Option<f64>,
    /// Dégâts infligés aux champions (lu par les métriques du coach ; absent : `None`, que le Python lisait par `[...]`).
    #[serde(default)]
    pub total_damage_dealt_to_champions: Option<f64>,
    /// Dégâts infligés aux tourelles (lu par les métriques du coach ; absent : `None`, que le Python lisait par `[...]`).
    #[serde(default)]
    pub damage_dealt_to_turrets: Option<f64>,
    /// Sbires tués (lu par les métriques du coach ; absent : `None`, que le Python lisait par `[...]`).
    #[serde(default)]
    pub total_minions_killed: Option<f64>,
    /// Monstres neutres tués (lu par les métriques du coach ; absent : `None`, que le Python lisait par `[...]`).
    #[serde(default)]
    pub neutral_minions_killed: Option<f64>,
    /// Score de vision (lu par les métriques du coach ; absent : `None`, que le Python lisait par `[...]`).
    #[serde(default)]
    pub vision_score: Option<f64>,
    /// Balises détruites (lu par les métriques du coach ; absent : `None`, que le Python lisait par `[...]`).
    #[serde(default)]
    pub wards_killed: Option<f64>,
    /// Balises de contrôle achetées (lu par les métriques du coach ; absent : `None`, que le Python lisait par `[...]`).
    #[serde(default)]
    pub vision_wards_bought_in_game: Option<f64>,
}

/// Participant de `games/{id}`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    /// Identifiant dans la partie (1 à 10).
    pub participant_id: i64,
    /// Équipe (100 bleue, 200 rouge).
    pub team_id: i64,
    /// Champion joué.
    pub champion_id: i64,
    /// Premier sort d'invocateur.
    #[serde(default)]
    pub spell1_id: Option<i64>,
    /// Second sort d'invocateur.
    #[serde(default)]
    pub spell2_id: Option<i64>,
    /// Statistiques.
    pub stats: ParticipantStats,
}

/// Joueur d'une identité de participant.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Player {
    /// `puuid` Riot.
    #[serde(default)]
    pub puuid: Option<String>,
}

/// Identité d'un participant.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    /// Participant concerné.
    pub participant_id: i64,
    /// Joueur.
    #[serde(default)]
    pub player: Option<Player>,
}

/// Équipe de `games/{id}`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Team {
    /// Identifiant d'équipe.
    #[serde(default)]
    pub team_id: Option<i64>,
    /// `Win` ou `Fail`.
    #[serde(default)]
    pub win: Option<String>,
}

/// `games/{id}` de l'API LCU.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    /// Les dix participants.
    pub participants: Vec<Participant>,
    /// Identités des participants.
    #[serde(default)]
    pub participant_identities: Vec<Identity>,
    /// Les deux équipes, avec l'issue.
    #[serde(default)]
    pub teams: Vec<Team>,
    /// File de jeu.
    #[serde(default)]
    pub queue_id: Option<i64>,
    /// Durée de la partie en secondes (`gameDuration`).
    #[serde(default)]
    pub game_duration: Option<f64>,
}

/// Joueur de l'écran de fin.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EogPlayer {
    /// Poste détecté (`TOP`, `JUNGLE`, `MIDDLE`, `BOTTOM`, `UTILITY`).
    #[serde(default)]
    pub detected_team_position: Option<String>,
    /// Équipe.
    #[serde(default)]
    pub team_id: Option<i64>,
    /// Champion.
    #[serde(default)]
    pub champion_id: Option<i64>,
}

/// Équipe de l'écran de fin.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct EogTeam {
    /// Joueurs de l'équipe.
    #[serde(default)]
    pub players: Option<Vec<EogPlayer>>,
}

/// Écran de fin de partie.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Eog {
    /// Équipes de l'écran de fin.
    #[serde(default)]
    pub teams: Option<Vec<EogTeam>>,
}
