//! Rappel de place en draft (`draft/pick_advice.py`, SPEC-53 §4.2) : quelle place de pick viser, et
//! avec qui demander l'échange.
//!
//! Pur : la ligne de pick vient de `ls_model::pick_order`, les rangs et les échanges de la session
//! (`DraftState::pick_order` et `DraftState::swaps`). La lecture de la séquence dans `db_meta`, son
//! cache et la phrase affichée en console relèvent de la phase 5.

use std::collections::{BTreeMap, BTreeSet};

use ls_domain::Role;
use ls_model::pick_order::{Pick, Side};

use crate::snapshot::SnapshotPickAdvice;
use crate::state::{DraftState, Swap};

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
