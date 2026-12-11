//! Postes des participants (`coaching/metrics.py`, section « postes ») et accès à la timeline :
//! fonctions pures sur le brut LCU, sans base ni réseau. Les métriques viennent avec la tâche 338.

use std::collections::BTreeMap;

use ls_domain::Role;
use ls_domain::config::coaching::{ROLE_BOUND_ITEMS, SMITE_SPELL_ID};

use crate::raw::{Eog, Event, Game, Participant, ParticipantFrame, Timeline};

/// Postes de l'écran de fin (`detectedTeamPosition`) et lanes internes.
pub const EOG_POSITIONS: [(&str, Role); 5] = [
    ("TOP", Role::Top),
    ("JUNGLE", Role::Jungle),
    ("MIDDLE", Role::Middle),
    ("BOTTOM", Role::Bottom),
    ("UTILITY", Role::Support),
];

/// Les cinq postes dans l'ordre de `EOG_POSITIONS` (`ROLES` du Python).
pub const ROLES: [Role; 5] = Role::ALL;

/// Poste de chaque participant (`participantId`), `None` quand il reste ambigu.
pub type Roles = BTreeMap<i64, Option<Role>>;

/// Lane d'un poste de l'écran de fin (`EOG_POSITIONS.get`).
#[must_use]
pub fn eog_position(position: &str) -> Option<Role> {
    EOG_POSITIONS
        .iter()
        .find(|(name, _)| *name == position)
        .map(|&(_, role)| role)
}

/// Poste de chaque participant, `None` si le poste reste ambigu.
///
/// L'écran de fin fait foi quand il existe ; sinon l'objet de quête de rôle (`roleBoundItem`),
/// puis Châtiment pour la jungle, puis l'élimination : le dernier inconnu d'une équipe prend le
/// dernier poste libre. Un joueur de l'écran de fin sans équipe ou sans champion est ignoré (le
/// Python levait `KeyError`).
#[must_use]
pub fn participant_roles(game: &Game, eog: Option<&Eog>) -> Roles {
    let mut positions: BTreeMap<(i64, i64), Role> = BTreeMap::new();
    for team in eog.and_then(|e| e.teams.as_ref()).into_iter().flatten() {
        for player in team.players.iter().flatten() {
            let lane = player
                .detected_team_position
                .as_deref()
                .and_then(eog_position);
            if let (Some(lane), Some(team_id), Some(champion)) =
                (lane, player.team_id, player.champion_id)
            {
                positions.insert((team_id, champion), lane);
            }
        }
    }

    let mut roles = Roles::new();
    let mut team_ids: Vec<i64> = game.participants.iter().map(|p| p.team_id).collect();
    team_ids.sort_unstable();
    team_ids.dedup();
    for team_id in team_ids {
        let mut guesses: Vec<(i64, Option<Role>)> = game
            .participants
            .iter()
            .filter(|p| p.team_id == team_id)
            .map(|p| (p.participant_id, guess_role(p, &positions)))
            .collect();
        let taken: Vec<Role> = guesses.iter().filter_map(|&(_, lane)| lane).collect();
        for (_, lane) in &mut guesses {
            // Un poste revendiqué deux fois est ambigu.
            if lane.is_some_and(|l| taken.iter().filter(|&&t| t == l).count() > 1) {
                *lane = None;
            }
        }
        let unknown: Vec<usize> = (0..guesses.len())
            .filter(|&i| guesses[i].1.is_none())
            .collect();
        let free: Vec<Role> = ROLES
            .into_iter()
            .filter(|role| !guesses.iter().any(|&(_, lane)| lane == Some(*role)))
            .collect();
        if let ([i], [role]) = (unknown.as_slice(), free.as_slice()) {
            guesses[*i].1 = Some(*role);
        }
        roles.extend(guesses);
    }
    roles
}

fn guess_role(participant: &Participant, positions: &BTreeMap<(i64, i64), Role>) -> Option<Role> {
    if let Some(&known) = positions.get(&(participant.team_id, participant.champion_id)) {
        return Some(known);
    }
    let item = participant.stats.role_bound_item.unwrap_or(0);
    if let Some(&(_, role)) = ROLE_BOUND_ITEMS.iter().find(|&&(id, _)| id == item) {
        return Some(role);
    }
    if [participant.spell1_id, participant.spell2_id].contains(&Some(SMITE_SPELL_ID)) {
        return Some(Role::Jungle);
    }
    (item != 0).then_some(Role::Bottom)
}

/// Partie écourtée (remake) : rien à juger.
#[must_use]
pub fn is_remake(game: &Game) -> bool {
    game.participants
        .iter()
        .any(|p| p.stats.game_ended_in_early_surrender)
}

/// `participantFrames` à la minute donnée (une image par minute), ou `None`.
#[must_use]
pub fn frame(
    timeline: Option<&Timeline>,
    minute: usize,
) -> Option<&BTreeMap<String, ParticipantFrame>> {
    timeline?.frames.get(minute).map(|f| &f.participant_frames)
}

/// Événements de la timeline du type `kind`, dans l'ordre des images.
#[must_use]
pub fn events<'a>(timeline: Option<&'a Timeline>, kind: &str) -> Vec<&'a Event> {
    timeline
        .into_iter()
        .flat_map(|t| &t.frames)
        .flat_map(|f| &f.events)
        .filter(|e| e.kind == kind)
        .collect()
}
