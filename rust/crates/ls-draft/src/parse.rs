//! Lecture d'une session de champ select du LCU (`state_parser.py`, `LCUClient.get_assigned_positions`).
//!
//! Aucune I/O : la session est un `serde_json::Value` déjà lu.

use std::collections::{BTreeMap, BTreeSet};

use ls_domain::{ChampionId, Role};
use serde_json::Value;

use crate::roles::{LaneDistributions, RoleSource, infer_team_roles};
use crate::state::{Cell, DraftState, PickTurn, Swap};

/// Résultat de [`parse_session`].
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    /// L'état de la draft.
    pub state: DraftState,
    /// Champion que le joueur local a pické dans cette session, s'il y en a un. L'appelant ne
    /// remplace pas son propre champion suivi par `None`.
    pub player_champion: Option<ChampionId>,
}

/// Poste du LCU (`assignedPosition`) vers le poste de la base (`LCU_POSITION_TO_LANE`) ; le
/// soutien s'appelle `utility` au LCU. Vide ou inconnu : aucun poste.
fn lcu_position(position: &str) -> Option<Role> {
    match position {
        "top" => Some(Role::Top),
        "jungle" => Some(Role::Jungle),
        "middle" => Some(Role::Middle),
        "bottom" => Some(Role::Bottom),
        "utility" => Some(Role::Support),
        _ => None,
    }
}

/// Un entier du LCU, `None` s'il est absent ou n'est pas un entier.
fn int(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(Value::as_i64)
}

/// Un identifiant de champion, 0 s'il est absent ou négatif.
fn champion(value: &Value, key: &str) -> u32 {
    int(value, key)
        .and_then(|id| u32::try_from(id).ok())
        .unwrap_or(0)
}

/// Un booléen du LCU, `false` s'il est absent.
fn flag(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// Les joueurs d'une équipe (`myTeam`, `theirTeam`), vide si la clé manque.
fn team<'a>(session: &'a Value, key: &str) -> &'a [Value] {
    session
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// Les ensembles d'actions, dans l'ordre de la draft.
fn action_sets(session: &Value) -> Vec<Vec<&Value>> {
    session
        .get("actions")
        .and_then(Value::as_array)
        .map(|sets| {
            sets.iter()
                .map(|set| set.as_array().map_or_else(Vec::new, |a| a.iter().collect()))
                .collect()
        })
        .unwrap_or_default()
}

/// Poste assigné à chaque allié par la file (`get_assigned_positions`) : cellule vers poste, sans
/// les joueurs sans `assignedPosition` ni les valeurs inconnues.
#[must_use]
pub fn assigned_positions(session: &Value) -> BTreeMap<i64, Role> {
    team(session, "myTeam")
        .iter()
        .filter_map(|player| {
            let cell = int(player, "cellId")?;
            let role = lcu_position(player.get("assignedPosition")?.as_str()?)?;
            Some((cell, role))
        })
        .collect()
}

/// Lit une session de champ select.
///
/// `forced_roles` (postes corrigés à la main) écrase l'inférence ; les champions qui ne sont plus
/// dans la draft en sont retirés. `distributions` nourrit l'inférence des postes.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn parse_session(
    session: &Value,
    forced_roles: &mut BTreeMap<ChampionId, Role>,
    distributions: &LaneDistributions,
) -> Parsed {
    let mut state = DraftState::default();
    let mut player_champion = None;

    let timer = session.get("timer");
    state.phase = String::from(
        timer
            .and_then(|t| t.get("phase"))
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    state.local_player_cell_id = int(session, "localPlayerCellId");
    state.time_left_ms = timer.and_then(|t| int(t, "adjustedTimeLeftInPhase"));
    state.time_total_ms = timer.and_then(|t| int(t, "totalTimeInPhase"));

    let my_team = team(session, "myTeam");
    let their_team = team(session, "theirTeam");
    state.ally_positions = assigned_positions(session);

    for (picks, players) in [
        (&mut state.ally_picks, my_team),
        (&mut state.enemy_picks, their_team),
    ] {
        for player in players {
            let id = champion(player, "championId");
            if id > 0 {
                picks.push(ChampionId(id));
            }
        }
    }

    // Les bans sont dans `actions[]` (type "ban", terminés) : l'objet `bans{}` du LCU est vide ou
    // peu fiable.
    let sets = action_sets(session);
    let ally_cells: Vec<Option<i64>> = my_team.iter().map(|p| int(p, "cellId")).collect();
    for action in sets.iter().flatten() {
        if action.get("type").and_then(Value::as_str) == Some("ban") && flag(action, "completed") {
            let id = champion(action, "championId");
            if id > 0 {
                let bans = if ally_cells.contains(&int(action, "actorCellId")) {
                    &mut state.ally_bans
                } else {
                    &mut state.enemy_bans
                };
                if !bans.contains(&ChampionId(id)) {
                    bans.push(ChampionId(id));
                }
            }
        }
    }

    // Survols : pick non terminé qui porte un champion.
    let mut hovers: BTreeMap<Option<i64>, u32> = BTreeMap::new();
    for action in sets.iter().flatten() {
        if action.get("type").and_then(Value::as_str) == Some("pick")
            && !flag(action, "completed")
            && champion(action, "championId") > 0
        {
            hovers.insert(int(action, "actorCellId"), champion(action, "championId"));
        }
    }
    for action in sets.iter().flatten() {
        if action.get("type").and_then(Value::as_str) == Some("ban")
            && int(action, "actorCellId") == state.local_player_cell_id
            && champion(action, "championId") > 0
        {
            if flag(action, "completed") {
                state.my_ban_id = champion(action, "championId");
            } else {
                state.my_ban_hover_id = champion(action, "championId");
            }
        }
    }
    for (players, cells) in [
        (my_team, &mut state.ally_cells),
        (their_team, &mut state.enemy_cells),
    ] {
        for player in players {
            let cell_id = int(player, "cellId");
            let intent = champion(player, "championPickIntent");
            cells.push(Cell {
                cell_id,
                champion_id: champion(player, "championId"),
                hover_id: hovers.get(&cell_id).copied().unwrap_or(intent),
                position: cell_id.and_then(|c| state.ally_positions.get(&c).copied()),
                skin_id: champion(player, "selectedSkinId"),
            });
        }
    }

    // Rang de pick de chaque cellule, dans l'ordre des actions.
    let mut rank = 0;
    for action in sets.iter().flatten() {
        if action.get("type").and_then(Value::as_str) == Some("pick")
            && let Some(cell) = int(action, "actorCellId")
        {
            rank += 1;
            state.pick_order.insert(cell, rank);
        }
    }
    for (kind, key) in [
        ("pick_order", "pickOrderSwaps"),
        ("position", "positionSwaps"),
    ] {
        let swaps = session.get(key).and_then(Value::as_array);
        for swap in swaps.into_iter().flatten() {
            state.swaps.push(Swap {
                kind: kind.to_owned(),
                id: int(swap, "id"),
                cell_id: int(swap, "cellId"),
                state: swap
                    .get("state")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            });
        }
    }

    // Picks encore à venir, dans l'ordre de la draft : une action non terminée est un pick qui
    // reste à jouer, y compris celui en cours.
    for action in sets.iter().flatten() {
        if action.get("type").and_then(Value::as_str) != Some("pick") || flag(action, "completed") {
            continue;
        }
        let actor = int(action, "actorCellId");
        state.remaining_picks.push(PickTurn {
            is_ally: ally_cells.contains(&actor),
            is_local_player: actor == state.local_player_cell_id,
        });
    }

    // Acteur courant et champion du joueur : la recherche s'arrête à la première action non
    // terminée. La cellule 0 est une cellule : on teste `None`, jamais la valeur.
    for set in &sets {
        for action in set {
            if int(action, "actorCellId") == state.local_player_cell_id
                && action.get("type").and_then(Value::as_str) == Some("pick")
                && champion(action, "championId") > 0
            {
                player_champion = Some(ChampionId(champion(action, "championId")));
            }
            if !flag(action, "completed") {
                state.current_actor = int(action, "actorCellId");
                break;
            }
        }
        if state.current_actor.is_some() {
            break;
        }
    }
    state.acting_cells = sets
        .iter()
        .flatten()
        .filter(|action| flag(action, "isInProgress"))
        .filter_map(|action| int(action, "actorCellId"))
        .collect::<BTreeSet<_>>();

    infer_roles(&mut state, my_team, distributions, forced_roles);

    Parsed {
        state,
        player_champion,
    }
}

/// Postes des deux équipes, recalculés à chaque lecture, puis postes forcés par l'utilisateur.
/// Les alliés à `assignedPosition` sont fixes ; les ennemis sont purement inférés.
fn infer_roles(
    state: &mut DraftState,
    my_team: &[Value],
    distributions: &LaneDistributions,
    forced_roles: &mut BTreeMap<ChampionId, Role>,
) {
    let mut assignments = Vec::new();
    if !state.ally_picks.is_empty() {
        let known: BTreeMap<ChampionId, Role> = my_team
            .iter()
            .filter(|player| champion(player, "championId") > 0)
            .filter_map(|player| {
                let role = state.ally_positions.get(&int(player, "cellId")?)?;
                Some((ChampionId(champion(player, "championId")), *role))
            })
            .collect();
        assignments.push(infer_team_roles(&state.ally_picks, distributions, &known));
    }
    if !state.enemy_picks.is_empty() {
        assignments.push(infer_team_roles(
            &state.enemy_picks,
            distributions,
            &BTreeMap::new(),
        ));
    }
    for assignment in assignments {
        state.inferred_roles.extend(assignment.roles);
        state.role_confidence.extend(assignment.confidence);
        state.role_source.extend(assignment.source);
    }

    // Un poste forcé survit tant que le champion reste dans la draft.
    forced_roles.retain(|champion, role| {
        let present = state.ally_picks.contains(champion) || state.enemy_picks.contains(champion);
        if present {
            state.inferred_roles.insert(*champion, *role);
            state.role_confidence.insert(*champion, 1.0);
            state.role_source.insert(*champion, RoleSource::User);
        }
        present
    });
}
