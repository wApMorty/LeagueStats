//! Rappel de place en draft (`draft/pick_advice.py`, SPEC-53 §4.2) : quelle place de pick viser, et
//! avec qui demander l'échange.
//!
//! Pur : la ligne de pick vient de `ls_model::pick_order`, les rangs et les échanges de la session
//! (`DraftState::pick_order` et `DraftState::swaps`). La lecture de la séquence dans `db_meta`, son
//! cache et la phrase affichée en console relèvent de la phase 5.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use ls_domain::Role;
use ls_domain::config::draft::PICK_SWAP_MIN_GAIN;
use ls_model::blindability::RoleMatrix;
use ls_model::pick_order::{PICK_SEQUENCE, Pick, Side, swap_gains, turn_of};
use serde::{Deserialize, Serialize};

use crate::snapshot::SnapshotPickAdvice;
use crate::state::{DraftState, Swap};

/// Le conseil d'échange de place pour mon pick : ce qui rapporte le plus à l'équipe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceAdvice {
    /// Mon poste.
    pub lane: Cow<'static, str>,
    /// `"blue"` ou `"red"`.
    pub side: Cow<'static, str>,
    /// Mon rang, de 1 à 10.
    pub current: u32,
    /// L'échange qui rapporte le plus ; `None` : garder sa place.
    pub best: Option<BestSwap>,
    /// Demandes reçues, par cellule : `"gain"`, `"loss"` ou `"same_turn"` ; absente si elle ne change
    /// presque rien.
    pub request_effects: BTreeMap<i64, Cow<'static, str>>,
}

/// L'échange de place conseillé.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BestSwap {
    /// Cellule de l'allié.
    pub cell_id: i64,
    /// Son poste.
    pub lane: Cow<'static, str>,
    /// Son rang, de 1 à 10.
    pub rank: u32,
    /// `AVAILABLE` (à demander), `SENT` (déjà demandé) ou `RECEIVED` (l'allié le propose).
    pub state: String,
}

/// Un allié : son rang, sa cellule, son poste.
type Placed = (u32, i64, Role);

/// L'équipe dans l'ordre de ses picks et son côté ; `None` si les cinq rangs ne sont pas ceux d'un camp
/// ou si les cinq postes ne sont pas connus et distincts.
fn team_of(lanes: &BTreeMap<i64, Role>, ranks: &BTreeMap<i64, u32>) -> Option<([Placed; 5], Side)> {
    let mut team = ranks
        .iter()
        .map(|(&cell, &rank)| Some((rank, cell, *lanes.get(&cell)?)))
        .collect::<Option<Vec<Placed>>>()?;
    team.sort_unstable();
    let team: [Placed; 5] = team.try_into().ok()?;
    let distinct: BTreeSet<Role> = team.iter().map(|&(_, _, lane)| lane).collect();
    if distinct.len() < team.len() {
        return None;
    }
    let side = side_of(ranks);
    let letter = if side == Side::Blue { 'B' } else { 'R' };
    let slots = (1_u32..)
        .zip(PICK_SEQUENCE.chars())
        .filter(|&(_, side)| side == letter)
        .map(|(rank, _)| rank);
    slots
        .eq(team.iter().map(|&(rank, ..)| rank))
        .then_some((team, side))
}

/// Le conseil d'échange de place, ou `None` s'il n'y a pas de quoi le calculer : matrices vides, poste ou
/// rang inconnu dans l'équipe.
///
/// `lanes` et `ranks` : poste et rang de pick de chaque cellule alliée. Un allié du même tour que moi
/// n'est jamais conseillé : nous choisissons en même temps. Les autres échanges ouverts ou en cours sont
/// classés par gain d'équipe ([`swap_gains`]) ; le meilleur n'est retenu qu'au-dessus de
/// [`PICK_SWAP_MIN_GAIN`].
#[must_use]
pub fn place_advice(
    matchups: &RoleMatrix,
    synergies: &RoleMatrix,
    my_cell: Option<i64>,
    lanes: &BTreeMap<i64, Role>,
    ranks: &BTreeMap<i64, u32>,
    swaps: &[Swap],
) -> Option<PlaceAdvice> {
    if matchups.is_empty() {
        return None;
    }
    let (team, side) = team_of(lanes, ranks)?;
    let me = team
        .iter()
        .position(|&(_, cell, _)| Some(cell) == my_cell)?;
    let (current, _, lane) = team[me];
    let gains = swap_gains(matchups, synergies, side, team.map(|(.., lane)| lane), me);
    let turn = |rank: u32| usize::try_from(rank).ok().and_then(turn_of);

    let mut best: Option<(f64, BestSwap)> = None;
    let mut request_effects = BTreeMap::new();
    for swap in swaps.iter().filter(|swap| swap.kind == "pick_order") {
        let Some(at) = team.iter().position(|&(_, c, _)| Some(c) == swap.cell_id) else {
            continue;
        };
        let ((rank, cell_id, lane), gain) = (team[at], gains[at]);
        let same_turn = turn(rank) == turn(current);
        if swap.state == "RECEIVED" {
            let effect = if same_turn {
                Some("same_turn")
            } else if gain > PICK_SWAP_MIN_GAIN {
                Some("gain")
            } else if gain < -PICK_SWAP_MIN_GAIN {
                Some("loss")
            } else {
                None
            };
            if let Some(effect) = effect {
                request_effects.insert(cell_id, effect.into());
            }
        }
        if !same_turn
            && matches!(swap.state.as_str(), "AVAILABLE" | "SENT" | "RECEIVED")
            && gain > best.as_ref().map_or(PICK_SWAP_MIN_GAIN, |&(top, _)| top)
        {
            let lane = lane.as_str().into();
            let state = swap.state.clone();
            best = Some((
                gain,
                BestSwap {
                    cell_id,
                    lane,
                    rank,
                    state,
                },
            ));
        }
    }
    Some(PlaceAdvice {
        lane: lane.as_str().into(),
        side: side.as_str().into(),
        current,
        best: best.map(|(_, swap)| swap),
        request_effects,
    })
}

/// Le conseil de place pour mon pick (`PickAdvice`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PickAdvice {
    /// Mon poste.
    pub lane: Role,
    /// Mon côté.
    pub side: Side,
    /// `"blind"` si mon pick précède celui du même poste côté adverse, sinon `"counter"`.
    pub mode: &'static str,
    /// Rang visé, de 1 à 10.
    pub target: u32,
    /// Mon rang actuel.
    pub current: u32,
    /// Allié avec qui demander l'échange d'ordre.
    pub cell_id: Option<i64>,
    /// Cet échange donne exactement la place visée.
    pub target_cell: bool,
}

/// Le côté de mon équipe : bleu si une de mes cellules a le rang 1, sinon rouge.
fn side_of(ranks: &BTreeMap<i64, u32>) -> Side {
    if ranks.values().any(|&rank| rank == 1) {
        Side::Blue
    } else {
        Side::Red
    }
}

/// Le conseil de place pour mon pick, ou `None` s'il n'y a rien à dire (`pick_advice`).
///
/// `ranks` : cellule alliée -> rang de pick (1 à 10) ; seuls les échanges d'ordre `AVAILABLE` sont
/// demandables. `None` sans ligne, sans poste, sans rang pour moi, ou sans pick adverse au même poste.
#[must_use]
pub fn pick_advice(
    order: &[Pick],
    lane: Option<Role>,
    my_cell: Option<i64>,
    ranks: &BTreeMap<i64, u32>,
    swaps: &[Swap],
) -> Option<PickAdvice> {
    let lane = lane?;
    let current = *ranks.get(&my_cell?)?;
    if order.is_empty() {
        return None;
    }
    let side = side_of(ranks);
    let other = if side == Side::Blue {
        Side::Red
    } else {
        Side::Blue
    };
    let mine = order.iter().find(|p| p.side == side && p.lane == lane)?;
    let theirs = order.iter().find(|p| p.side == other && p.lane == lane)?;
    let target = u32::try_from(mine.slot).unwrap_or(u32::MAX);
    let mode = if mine.slot < theirs.slot {
        "blind"
    } else {
        "counter"
    };

    // Un échange ne compte que s'il rapproche strictement mon rang de la place visée. Entre deux
    // rangs à égale distance, un counter prend le plus tardif, un blind le plus tôt.
    let best = swaps
        .iter()
        .filter(|swap| swap.kind == "pick_order" && swap.state == "AVAILABLE")
        .filter_map(|swap| {
            let cell = swap.cell_id?;
            let rank = *ranks.get(&cell)?;
            (rank.abs_diff(target) < current.abs_diff(target)).then_some((rank, cell))
        })
        .min_by_key(|&(rank, _)| {
            let tie = if mode == "counter" {
                -i64::from(rank)
            } else {
                i64::from(rank)
            };
            (rank.abs_diff(target), tie)
        });
    Some(PickAdvice {
        lane,
        side,
        mode,
        target,
        current,
        cell_id: best.map(|(_, cell)| cell),
        target_cell: best.is_some_and(|(rank, _)| rank == target),
    })
}

/// Effet sur mon rang si j'accepte l'échange avec `cell_id` (`request_effect`) : `"closer"` si le
/// rang de l'autre rapproche de ma place visée, `"farther"` s'il s'en éloigne, `None` s'il ne change
/// rien ou si son rang est inconnu.
#[must_use]
pub fn request_effect(
    advice: &PickAdvice,
    ranks: &BTreeMap<i64, u32>,
    cell_id: i64,
) -> Option<&'static str> {
    let rank = *ranks.get(&cell_id)?;
    let gain =
        i64::from(advice.current.abs_diff(advice.target)) - i64::from(rank.abs_diff(advice.target));
    match gain.cmp(&0) {
        std::cmp::Ordering::Greater => Some("closer"),
        std::cmp::Ordering::Less => Some("farther"),
        std::cmp::Ordering::Equal => None,
    }
}

/// Place de pick conseillée à publier (`DraftRecommender._pick_advice`, sans le cache ni la phrase de
/// console), tant que la session liste des échanges d'ordre et que mon pick reste à jouer.
///
/// `order` : la séquence principale de pick, lue de `db_meta` par l'appelant.
#[must_use]
pub fn for_state(state: &DraftState, order: &[Pick]) -> Option<SnapshotPickAdvice> {
    if !state.swaps.iter().any(|swap| swap.kind == "pick_order") {
        return None;
    }
    if !state
        .remaining_picks
        .iter()
        .any(|turn| turn.is_local_player)
    {
        return None;
    }
    let ally_cells: BTreeSet<i64> = state.ally_cells.iter().filter_map(|c| c.cell_id).collect();
    let ranks: BTreeMap<i64, u32> = state
        .pick_order
        .iter()
        .filter(|(cell, _)| ally_cells.contains(cell))
        .map(|(&cell, &rank)| (cell, rank))
        .collect();
    let me = state.local_player_cell_id;
    let lane = me.and_then(|cell| state.ally_positions.get(&cell)).copied();
    let advice = pick_advice(order, lane, me, &ranks, &state.swaps)?;
    let mut request_effects = BTreeMap::new();
    for swap in &state.swaps {
        if swap.kind == "pick_order"
            && swap.state == "RECEIVED"
            && let Some(cell) = swap.cell_id
            && let Some(effect) = request_effect(&advice, &ranks, cell)
        {
            request_effects.insert(cell, effect.into());
        }
    }
    Some(SnapshotPickAdvice {
        lane: advice.lane.as_str().into(),
        side: advice.side.as_str().into(),
        mode: advice.mode.into(),
        target: advice.target,
        current: advice.current,
        cell_id: advice.cell_id,
        target_cell: advice.target_cell,
        request_effects,
    })
}
