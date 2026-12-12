//! Ce que fait le joueur : survoler un pick, viser et poser un ban, verrouiller (`hoverPick`, `aimBan`,
//! `confirmLock`, `confirmBan` de `draft.js`), puis les effets de ces gestes : sceau, tampon de ban, jauge.
//!
//! Un geste montre son effet tout de suite (sélection, aperçu), puis part dans le client `LoL` ; un refus
//! s'affiche en bandeau et rien n'est écrit.

use std::time::Duration;

use leptos::leptos_dom::helpers::{request_animation_frame, set_timeout};
use leptos::prelude::*;
use ls_domain::config::client::{
    DRAFT_BALANCE_MS, DRAFT_HOLD_MS, DRAFT_TIME_TOTAL_MS, DRAFT_TOAST_MS,
};
use ls_domain::view::StageState;
use serde_json::json;

use super::{Local, Preview, now_ms, query};
use crate::ban_logic::{self, BanState};
use crate::{api, motion};

/// Affiche un message en bandeau, puis le retire ; sans effet si l'écran a été quitté.
pub(super) fn toast(local: Local, message: String) {
    if !local.alive() {
        return;
    }
    let id = local.toast_seq.get_value() + 1;
    local.toast_seq.set_value(id);
    local.toasts.update(|toasts| toasts.push((id, message)));
    set_timeout(
        move || {
            local
                .toasts
                .update(|toasts| toasts.retain(|(known, _)| *known != id));
        },
        Duration::from_millis(u64::from(DRAFT_TOAST_MS)),
    );
}

/// Envoie l'action au client `LoL` ; un refus s'affiche tel quel. Vrai si le client l'a acceptée.
pub(super) async fn post(local: Local, name: &str, champion_id: u32) -> bool {
    match api::draft_action(name, champion_id).await {
        Ok(()) => true,
        Err(refusal) => {
            toast(local, refusal.message);
            false
        }
    }
}

/// Le champion que la jauge montre : celui de la sélection, sinon le premier du classement.
fn balance_target(local: Local, state: &StageState) -> Option<f64> {
    let picked = local
        .sel
        .get_untracked()
        .and_then(|sel| state.win.get(&sel.to_string()).copied());
    picked.or(state.shown).or(state.base)
}

/// Peint la jauge à `probability` ; sans valeur, les chiffres se vident et la jauge reste où elle est.
fn paint_balance(local: Local, probability: Option<f64>) {
    local.shown.set(probability);
    if let Some(probability) = probability {
        local.fill.set(Some(probability));
    }
}

/// La jauge glisse vers la probabilité de la sélection (`renderBalance`), en `DRAFT_BALANCE_MS`.
pub(super) fn render_balance(local: Local, state: &StageState) {
    let target = balance_target(local, state);
    let generation = local.pulse.get_value() + 1;
    local.pulse.set_value(generation);
    let from = local.shown.get_untracked();
    match from {
        Some(from) if target.is_some() && !motion::reduced() => {
            glide(local, generation, from, target.unwrap_or(from), now_ms());
        }
        _ => paint_balance(local, target),
    }
}

/// Une image de la glissade : la valeur suit une courbe d'ordre 3.
fn glide(local: Local, generation: u32, from: f64, target: f64, start: f64) {
    if !local.alive() || local.pulse.get_value() != generation {
        return;
    }
    let p = ((now_ms() - start) / DRAFT_BALANCE_MS).min(1.0);
    paint_balance(
        local,
        Some(from + (target - from) * (1.0 - (1.0 - p).powi(3))),
    );
    if p < 1.0 {
        request_animation_frame(move || glide(local, generation, from, target, start));
    }
}

/// Choisit `id` pour la jauge et la sélection (`select`) ; sans effet une fois verrouillé.
pub(super) fn select(local: Local, id: u32) {
    let Some(state) = local.state.get_untracked() else {
        return;
    };
    if state.locked_id != 0 || local.sel.get_untracked() == Some(id) {
        return;
    }
    local.sel.set(Some(id));
    render_balance(local, &state);
}

/// Survole un pick (carte ou grimoire) : aperçu tout de suite, survol dans le client à mon tour.
pub(super) fn hover_pick(local: Local, id: u32, name: String, image: Option<String>) {
    let Some(state) = local.state.get_untracked() else {
        return;
    };
    if state.locked_id != 0 || state.kind.as_deref() == Some("ban") {
        return;
    }
    if local.sel.get_untracked() == Some(id) {
        return;
    }
    local.pick_name.set(Some(name.clone()));
    local.hover_until.set_value(now_ms() + DRAFT_HOLD_MS);
    select(local, id);
    local.preview.set(Some(Preview { name, image }));
    if !motion::reduced()
        && let Some(portrait) = query("#draft-stage img[data-me]")
    {
        motion::bloom(&portrait);
        let (x, y) = motion::center(&portrait);
        let options = json!({
            "n": 26,
            "radius": 340,
            "life": 650,
            "colors": [motion::color("copper"), motion::color("gold"), motion::color("violet")],
        });
        motion::converge(x, y, &options.to_string());
    }
    if state.my_turn {
        leptos::task::spawn_local(async move {
            post(local, "hover", id).await;
        });
    }
}

/// Verrouille la sélection ; le sceau suit quand le client confirme. Vrai si le client l'a acceptée.
pub(super) async fn confirm_lock(local: Local) -> bool {
    let my_turn = local
        .state
        .get_untracked()
        .is_some_and(|state| state.my_turn);
    match local.sel.get_untracked() {
        Some(sel) if my_turn => post(local, "lock", sel).await,
        _ => false,
    }
}

/// Vise un ban (carte ou grimoire) : l'aperçu part dans le client par un survol de ban.
pub(super) fn aim_ban(local: Local, id: u32, name: String) {
    let Some(state) = local.state.get_untracked() else {
        return;
    };
    let clicked = local.ban_sel.get_untracked();
    if !ban_logic::should_send_hover(BanState::from(&state), clicked, id) {
        return;
    }
    local.ban_sel.set(Some(id));
    local.ban_name.set(Some(name));
    if !motion::reduced()
        && let Some(slot) = query("#draft-stage [data-ban-me]")
    {
        motion::bloom(&slot);
    }
    leptos::task::spawn_local(async move {
        post(local, "hover_ban", id).await;
    });
}

/// Tampon sur mon ban : retour d'échelle, explosion magenta, secousse de l'écran.
fn ban_stamp() {
    let Some(slot) = query("#draft-stage [data-ban-me]") else {
        return;
    };
    if motion::reduced() {
        return;
    }
    let frames = json!([
        {"transform": "scale(2.4) rotate(-30deg)", "opacity": 0},
        {"transform": "scale(.9) rotate(6deg)", "opacity": 1, "offset": 0.6},
        {"transform": "none", "opacity": 1},
    ]);
    let options = json!({"duration": 560, "easing": motion::ease("sceau")});
    motion::animate(&slot, &frames.to_string(), &options.to_string());
    set_timeout(
        move || {
            let (x, y) = motion::center(&slot);
            let options = json!({
                "n": 130,
                "speed": 11,
                "glyphs": 14,
                "ringR": 220,
                "ringW": 6,
                "colors": [motion::color("magenta"), motion::color("rose"), motion::color("white")],
            });
            motion::burst(x, y, &options.to_string());
            if let Some(stage) = query("#draft-stage") {
                motion::shake(&stage, 6.0, 360.0);
            }
        },
        Duration::from_millis(300),
    );
}

/// Pose le ban visé ; le tampon suit si le client l'accepte. Vrai si le client l'a accepté.
pub(super) async fn confirm_ban(local: Local) -> bool {
    let Some(target) = local.ban_sel.get_untracked() else {
        return false;
    };
    let done = post(local, "ban", target).await;
    if done {
        ban_stamp();
    }
    done
}

/// Verrouillage confirmé : sceau apposé, impact, 170 étincelles, secousse.
pub(super) fn seal_moment() {
    if let (Some(root), Some(stage)) = (query("#draft"), query("#draft-stage")) {
        motion::seal(&root, &stage);
    }
}

/// Le chrono : secondes restantes et décalage de l'anneau (`tick`) ; `None` sans durée annoncée.
pub(super) fn countdown(state: &StageState, received: f64, now: f64) -> Option<(f64, f64)> {
    #[allow(
        clippy::cast_precision_loss,
        reason = "des millisecondes tiennent dans f64"
    )]
    let left_ms = state.time_left_ms? as f64;
    #[allow(
        clippy::cast_precision_loss,
        reason = "des millisecondes tiennent dans f64"
    )]
    let total = state
        .time_total_ms
        .filter(|total| *total != 0)
        .map_or(DRAFT_TIME_TOTAL_MS, |total| total as f64);
    let left = (left_ms - (now - received)).max(0.0);
    Some(((left / 1000.0).ceil(), 1.0 - (left / total).min(1.0)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn state(left: Option<i64>, total: Option<i64>) -> StageState {
        StageState {
            phase: "pick_turn".to_owned(),
            kind: Some("pick".to_owned()),
            my_turn: true,
            time_left_ms: left,
            time_total_ms: total,
            base: None,
            projected: None,
            shown: None,
            win: BTreeMap::new(),
            hover_id: 0,
            locked_id: 0,
            skin_id: 0,
            loadout: String::new(),
            my_ban_id: 0,
            ban_hover_id: 0,
            recs: Vec::new(),
            bans: Vec::new(),
            names: BTreeMap::new(),
        }
    }

    /// Le chrono à `secondes` près d'anneau `decalage`, à une tolérance de flottant.
    fn assert_chrono(got: Option<(f64, f64)>, seconds: f64, offset: f64) {
        let (got_seconds, got_offset) = got.unwrap();
        assert!(
            (got_seconds - seconds).abs() < 1e-9 && (got_offset - offset).abs() < 1e-9,
            "{got_seconds} s, décalage {got_offset} (attendu {seconds} s, {offset})"
        );
    }

    #[test]
    fn le_chrono_descend_entre_deux_instantanes_et_ne_passe_pas_sous_zero() {
        let state = state(Some(24_000), Some(30_000));
        assert_chrono(countdown(&state, 1000.0, 1000.0), 24.0, 0.2);
        // 1,5 s plus tard : 22,5 s, arrondi au-dessus.
        assert_chrono(countdown(&state, 1000.0, 2500.0), 23.0, 0.25);
        assert_chrono(countdown(&state, 1000.0, 99_000.0), 0.0, 1.0);
    }

    #[test]
    fn sans_duree_annoncee_le_chrono_se_vide_ou_prend_trente_secondes() {
        assert_eq!(countdown(&state(None, None), 0.0, 0.0), None);
        assert_chrono(countdown(&state(Some(15_000), None), 0.0, 0.0), 15.0, 0.5);
    }
}
