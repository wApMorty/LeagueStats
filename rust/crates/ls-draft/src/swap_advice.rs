//! Conseil d'échange de rôle (`draft/swap_advice.py`, SPEC-24 tâche 102) : ce que gagne la victoire
//! prédite si deux alliés échangent leurs rôles, mesuré par le même évaluateur que le Live Coach.
//!
//! Un conseil n'existe que si les deux joueurs ont un champion (le mien survolé ou verrouillé, l'autre
//! verrouillé) et si le gain atteint `SWAP_MIN_GAIN_PTS` : sans cela, aucune métrique, donc rien à dire.
//! Le cache par clé de `DraftRecommender._swap_advice` relève de la phase 5.

use ls_domain::config::draft::SWAP_MIN_GAIN_PTS;
use ls_domain::{ChampionId, Role};
use ls_model::game_eval::Placed;

use crate::final_analysis::Models;
use crate::snapshot::{SnapshotSwapAdvice, display_name, placed};
use crate::state::{DraftState, Swap};

/// Les états d'un échange qu'on peut demander ou accepter (`OPEN_STATES`).
pub const OPEN_STATES: [&str; 2] = ["AVAILABLE", "RECEIVED"];

/// La session liste au moins un échange de ce type qu'on peut demander ou accepter.
#[must_use]
pub fn has_open_swap(swaps: &[Swap], kind: &str) -> bool {
    swaps
        .iter()
        .any(|swap| swap.kind == kind && OPEN_STATES.contains(&swap.state.as_str()))
}

/// Les échanges de rôle qui améliorent la victoire prédite d'au moins `SWAP_MIN_GAIN_PTS`, meilleur
/// gain d'abord (`role_swaps`).
///
/// `allies` : `(cellule, (champion, poste))` pour les seuls alliés qui ont un champion, moi compris,
/// dans l'ordre des cellules.
#[must_use]
pub fn role_swaps(
    models: &Models,
    allies: &[(i64, Placed)],
    enemies: &[Placed],
    me: Option<i64>,
    swaps: &[Swap],
) -> Vec<SnapshotSwapAdvice> {
    let position = |cell: i64| allies.iter().position(|&(id, _)| id == cell);
    let Some(me_index) = me.and_then(position) else {
        return Vec::new();
    };
    let (mine, mine_lane) = allies[me_index].1;
    let Some(mine_lane) = mine_lane else {
        return Vec::new();
    };
    let team: Vec<Placed> = allies.iter().map(|&(_, placed)| placed).collect();
    let base = models.evaluator.win_probability(&team, enemies);
    let mut advice: Vec<SnapshotSwapAdvice> = Vec::new();
    for swap in swaps {
        let Some(cell) = swap.cell_id else { continue };
        let Some(other_index) = position(cell) else {
            continue;
        };
        let (other, other_lane) = allies[other_index].1;
        let Some(other_lane) = other_lane else {
            continue;
        };
        if swap.kind != "position" || !OPEN_STATES.contains(&swap.state.as_str()) {
            continue;
        }
        // Le second écrit gagne quand l'autre joueur est moi, comme les clés d'un dict Python.
        let mut swapped = team.clone();
        swapped[me_index] = (mine, Some(other_lane));
        swapped[other_index] = (other, Some(mine_lane));
        let gain = (models.evaluator.win_probability(&swapped, enemies) - base) * 100.0;
        if gain >= SWAP_MIN_GAIN_PTS {
            let (mine_name, other_name) = (
                display_name(models.matrix, mine),
                display_name(models.matrix, other),
            );
            advice.push(SnapshotSwapAdvice {
                kind: "position".into(),
                cell_id: cell,
                champion: other_name.clone(),
                gain_pts: gain,
                reason: format!(
                    "{mine_name} en {}, {other_name} en {}",
                    other_lane.as_str(),
                    mine_lane.as_str()
                ),
            });
        }
    }
    advice.sort_by(|a, b| b.gain_pts.total_cmp(&a.gain_pts));
    advice
}

/// Conseils d'échange de rôle de l'état `state` (`DraftRecommender._swap_advice`, sans le cache).
///
/// Mon champion est celui que je survole tant que je n'ai rien verrouillé ; le poste d'un allié est
/// celui que l'inférence a donné à son champion verrouillé, sinon celui de la file.
#[must_use]
pub fn for_state(models: &Models, state: &DraftState) -> Vec<SnapshotSwapAdvice> {
    if !has_open_swap(&state.swaps, "position") {
        return Vec::new();
    }
    let me = state.local_player_cell_id;
    let mut allies: Vec<(i64, Placed)> = Vec::new();
    for cell in &state.ally_cells {
        let Some(cell_id) = cell.cell_id else {
            continue;
        };
        let champion = if cell.champion_id != 0 {
            cell.champion_id
        } else if Some(cell_id) == me {
            cell.hover_id
        } else {
            0
        };
        if champion != 0 {
            let lane: Option<Role> = state
                .inferred_roles
                .get(&ChampionId(cell.champion_id))
                .copied()
                .or(cell.position);
            let value = (ChampionId(champion), lane);
            match allies.iter_mut().find(|(id, _)| *id == cell_id) {
                Some(entry) => entry.1 = value,
                None => allies.push((cell_id, value)),
            }
        }
    }
    let enemies = placed(&state.enemy_picks, state);
    role_swaps(models, &allies, &enemies, me, &state.swaps)
}
