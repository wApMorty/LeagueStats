//! Prédicats de phase de la draft (`phases.py`), sans le mode `verbose`.

use ls_domain::config::draft::{DRAFT_BANS_TOTAL, DRAFT_PICKS_TOTAL};

use crate::state::DraftState;

/// La draft est complète : les 10 champions sont verrouillés.
#[must_use]
pub fn is_draft_complete(state: &DraftState) -> bool {
    state.ally_picks.len() + state.enemy_picks.len() >= DRAFT_PICKS_TOTAL
}

/// L'état a changé de façon significative depuis `previous` (picks, bans ou phase).
#[must_use]
pub fn has_draft_changed(current: &DraftState, previous: &DraftState) -> bool {
    current.ally_picks != previous.ally_picks
        || current.enemy_picks != previous.enemy_picks
        || current.ally_bans != previous.ally_bans
        || current.enemy_bans != previous.enemy_bans
        || current.phase != previous.phase
}

/// La cellule locale a une action en cours.
///
/// Bans et picks se jouent par lots : `current_actor` n'est que la première action non terminée,
/// `acting_cells` dit qui joue. Sans `isInProgress` dans la session, on retombe sur
/// `current_actor`.
fn is_local_acting(state: &DraftState) -> bool {
    let Some(local) = state.local_player_cell_id else {
        return false;
    };
    if state.acting_cells.is_empty() {
        state.current_actor == Some(local)
    } else {
        state.acting_cells.contains(&local)
    }
}

/// C'est au joueur local de picker.
#[must_use]
pub fn is_player_turn(state: &DraftState) -> bool {
    is_local_acting(state)
}

/// La phase de bans est active : aucun pick encore et moins de 10 bans.
#[must_use]
pub fn is_ban_phase(state: &DraftState) -> bool {
    if state.phase.is_empty() {
        return false;
    }
    // La phase de bans précède tout pick, même si le minuteur dit « BAN_PICK ».
    if !state.ally_picks.is_empty() || !state.enemy_picks.is_empty() {
        return false;
    }
    state.ally_bans.len() + state.enemy_bans.len() < DRAFT_BANS_TOTAL
}

/// C'est au joueur local de bannir.
#[must_use]
pub fn is_player_ban_turn(state: &DraftState) -> bool {
    is_ban_phase(state) && is_local_acting(state)
}

/// La composition ennemie a changé depuis `previous`.
#[must_use]
pub fn enemy_picks_changed(state: &DraftState, previous: &DraftState) -> bool {
    state.enemy_picks != previous.enemy_picks
}

/// Les bans s'affichent tant que les bans ennemis ne sont pas révélés.
#[must_use]
pub fn should_show_bans(state: &DraftState) -> bool {
    !state.phase.is_empty() && state.enemy_bans.is_empty()
}
