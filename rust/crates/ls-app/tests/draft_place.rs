//! Le conseil d'échange de place à l'écran (`specs/echange-de-place-equipe/`) : la ligne d'aide, le bouton
//! conseillé, les demandes reçues. L'instantané est un cas de la sonde `snapshot`, le conseil posé dessus.

#![allow(clippy::unwrap_used)]

use ls_app::views::Champions;
use ls_app::views::draft::stage_view;
use ls_domain::view::Stage;
use ls_parity::cases;
use serde_json::{Value, json};

/// L'écran avec ces échanges d'ordre (`[cellule, état]`) et ce conseil.
fn stage(swaps: &[(i64, &str)], advice: &Value) -> Stage {
    let mut snapshot = cases("snapshot").remove(0).output;
    snapshot["swaps"] = swaps
        .iter()
        .map(|(cell, state)| {
            json!({"kind": "pick_order", "id": cell, "cell_id": cell, "state": state})
        })
        .collect();
    snapshot["pick_advice"] = advice.clone();
    let snapshot = serde_json::from_value(snapshot).unwrap();
    let view = stage_view(Some(&snapshot), &Champions::default(), false, None);
    view.stage().unwrap().clone()
}

/// Les cellules de mes alliés, moi exclu.
fn allies() -> Vec<i64> {
    let snapshot = cases("snapshot").remove(0).output;
    let players = snapshot["allies"].as_array().unwrap().iter();
    players
        .filter(|player| player["is_local"] == false)
        .map(|player| player["cell_id"].as_i64().unwrap())
        .collect()
}

fn advice(lane: &str, current: u32, best: &Value, effects: &Value) -> Value {
    json!({
        "lane": lane, "side": "blue", "current": current, "best": best, "request_effects": effects,
    })
}

fn best(cell: i64, lane: &str, rank: u32, state: &str) -> Value {
    json!({"cell_id": cell, "lane": lane, "rank": rank, "state": state})
}

fn line(stage: &Stage) -> &str {
    &stage.pick_advice.as_ref().unwrap().text
}

/// Le libellé, l'infobulle et la marque de chaque bouton d'échange.
fn buttons(stage: &Stage) -> Vec<(i64, String, String, bool)> {
    let members = stage.seals.allies.iter();
    members
        .flat_map(|member| {
            member.swap.iter().map(|button| {
                let cell = member.cell_id.unwrap();
                (
                    cell,
                    button.label.clone(),
                    button.title.clone(),
                    button.advised,
                )
            })
        })
        .collect()
}

#[test]
fn la_ligne_nomme_l_allie_et_son_bouton_seul_est_conseille() {
    let cells = allies();
    let swaps: Vec<(i64, &str)> = cells.iter().map(|&cell| (cell, "AVAILABLE")).collect();
    let chosen = best(cells[1], "bottom", 4, "AVAILABLE");
    let stage = stage(&swaps, &advice("top", 1, &chosen, &json!({})));
    assert_eq!(
        line(&stage),
        "Top côté bleu, n° 1 : demande l'échange à l'ADC (n° 4)"
    );
    let buttons = buttons(&stage);
    assert_eq!(buttons.len(), 4);
    let marked: Vec<_> = buttons.into_iter().filter(|b| b.3).collect();
    assert_eq!(
        marked,
        [(
            cells[1],
            "⇄ ordre · conseillé".to_owned(),
            "Te donne le n° 4, le meilleur échange pour l'équipe".to_owned(),
            true
        )]
    );
}

#[test]
fn sans_echange_utile_la_ligne_dit_de_garder_sa_place() {
    let swaps: Vec<(i64, &str)> = allies().iter().map(|&cell| (cell, "AVAILABLE")).collect();
    let stage = stage(&swaps, &advice("top", 8, &Value::Null, &json!({})));
    assert_eq!(line(&stage), "Top côté bleu, n° 8 : garde ta place");
    assert!(buttons(&stage).iter().all(|b| !b.3 && b.1 == "⇄ ordre"));
}

#[test]
fn la_ligne_suit_l_echange_en_cours_et_accorde_le_poste() {
    let cell = allies()[0];
    let text = |lane, state| {
        let chosen = best(cell, lane, 4, state);
        let stage = stage(&[(cell, state)], &advice("bottom", 1, &chosen, &json!({})));
        assert!(
            buttons(&stage)
                .iter()
                .all(|b| b.3 == (state == "AVAILABLE"))
        );
        line(&stage).to_owned()
    };
    for (lane, state, end) in [
        ("bottom", "SENT", "échange demandé à l'ADC (n° 4)"),
        ("bottom", "RECEIVED", "accepte l'échange de l'ADC (n° 4)"),
        ("jungle", "AVAILABLE", "demande l'échange au Jungle (n° 4)"),
        ("middle", "SENT", "échange demandé au Mid (n° 4)"),
        ("support", "RECEIVED", "accepte l'échange du Support (n° 4)"),
    ] {
        assert_eq!(text(lane, state), format!("ADC côté bleu, n° 1 : {end}"));
    }
}

#[test]
fn une_demande_recue_dit_son_effet_sur_l_equipe() {
    let cell = allies()[0];
    let request = |effects: Value| {
        let stage = stage(
            &[(cell, "RECEIVED")],
            &advice("top", 8, &Value::Null, &effects),
        );
        stage.swap_requests[0].text.clone()
    };
    let plain = request(json!({}));
    for (effect, end) in [
        ("gain", " · profite à l'équipe"),
        ("loss", " · dessert l'équipe"),
        ("same_turn", " · vous choisissez au même tour"),
    ] {
        let key = cell.to_string();
        assert_eq!(request(json!({key: effect})), format!("{plain}{end}"));
    }
}

#[test]
fn sans_conseil_pas_de_ligne() {
    assert!(stage(&[], &Value::Null).pick_advice.is_none());
}
