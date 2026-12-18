//! Animations des écrans du coaching (`coaching.js`, SPEC-21) qui n'ont pas de primitive dans `motion.js` :
//! `data-bar="y|x"` (une barre qui pousse depuis son pied), `data-row` (une ligne qui entre par la gauche),
//! `data-stack` (un événement qui tombe sur la pile), et le sceau de la revue de partie.
//!
//! `data-delay` en ms. En mode Réduit, rien ne joue : les éléments restent à leur place finale, et le
//! sceau est posé tout de suite, sans particules ni secousse.

use std::time::Duration;

use leptos::leptos_dom::helpers::set_timeout;
use ls_domain::config::client::{
    COACHING_BAR_MS, COACHING_ROW_MS, COACHING_STACK_MS, GAME_SEAL_DELAY_MS,
    GAME_SEAL_SHAKE_DELAY_MS,
};
use serde_json::json;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::Element;

use crate::motion;

/// Le ressort des barres et de la pile.
const SPRING: &str = "cubic-bezier(.2,.8,.2,1)";
/// Marque posée sur un sceau déjà apposé : l'élément survit à un second passage.
const STAGED: &str = "__staged";

/// Les options d'une animation : `fill: backwards` tient l'état de départ pendant le délai.
fn options(duration: f64, delay: f64, easing: &str) -> String {
    json!({"duration": duration, "delay": delay, "easing": easing, "fill": "backwards"}).to_string()
}

/// Le `data-delay` de `el`, en ms ; 0 s'il manque ou ne se lit pas.
fn delay(el: &Element) -> f64 {
    el.get_attribute("data-delay")
        .and_then(|text| text.trim().parse::<f64>().ok())
        .unwrap_or(0.0)
}

/// Appelle `each` sur les descendants de `root` qui répondent à `selector`.
fn for_each(root: &Element, selector: &str, mut each: impl FnMut(&Element)) {
    let Ok(list) = root.query_selector_all(selector) else {
        return;
    };
    for index in 0..list.length() {
        if let Some(element) = list.item(index).and_then(|n| n.dyn_into::<Element>().ok()) {
            each(&element);
        }
    }
}

/// Joue les barres, lignes et événements de la pile du fragment `root`.
pub(crate) fn play(root: &Element) {
    if motion::reduced() {
        return;
    }
    for_each(root, "[data-bar]", |el| {
        let scale = if el.get_attribute("data-bar").as_deref() == Some("x") {
            "scaleX"
        } else {
            "scaleY"
        };
        let frames = json!([
            {"transform": format!("{scale}(0)")},
            {"transform": format!("{scale}(1)")},
        ]);
        let options = options(COACHING_BAR_MS, delay(el), SPRING);
        motion::animate(el, &frames.to_string(), &options);
    });
    let enter = motion::ease("entree");
    for_each(root, "[data-row]", |el| {
        let frames = json!([
            {"opacity": 0, "transform": "translateX(-14px)"},
            {"opacity": 1, "transform": "none"},
        ]);
        let options = options(COACHING_ROW_MS, delay(el), &enter);
        motion::animate(el, &frames.to_string(), &options);
    });
    for_each(root, "[data-stack]", |el| {
        let frames = json!([
            {"opacity": 0, "transform": "translateY(-26px)"},
            {"opacity": 1, "transform": "translateY(2px)", "offset": 0.75},
            {"opacity": 1, "transform": "none"},
        ]);
        let options = options(COACHING_STACK_MS, delay(el), SPRING);
        motion::animate(el, &frames.to_string(), &options);
    });
}

/// Appose le sceau de la revue de partie, une seule fois par élément : mint et or pour une victoire, rose
/// et cuivre pour une défaite.
pub(crate) fn stage(root: &Element) {
    let Ok(Some(seal)) = root.query_selector(".game-seal [data-seal]") else {
        return;
    };
    let staged = js_sys::Reflect::get(&seal, &STAGED.into()).is_ok_and(|mark| mark.is_truthy());
    if staged || js_sys::Reflect::set(&seal, &STAGED.into(), &JsValue::TRUE).is_err() {
        return;
    }
    let Some(holder) = seal.parent_element() else {
        return;
    };
    let colors: &'static [&'static str] = if seal.class_list().contains("loss") {
        &["rose", "copper", "white"]
    } else {
        &["mint", "gold", "white"]
    };
    let page = seal.closest(".page").ok().flatten();
    set_timeout(
        move || {
            // La page a pu être quittée pendant le délai.
            if !holder.is_connected() {
                return;
            }
            motion::seal_with(&holder, page.as_ref(), colors);
            if let (false, Some(page)) = (motion::reduced(), page) {
                let shake = move || motion::shake(&page, 9.0, 460.0);
                set_timeout(
                    shake,
                    Duration::from_millis(u64::from(GAME_SEAL_SHAKE_DELAY_MS)),
                );
            }
        },
        Duration::from_millis(u64::from(GAME_SEAL_DELAY_MS)),
    );
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn les_options_tiennent_l_etat_de_depart_pendant_le_delai() {
        let parsed: Value =
            serde_json::from_str(&options(700.0, 120.0, SPRING)).unwrap_or_default();
        assert_eq!(parsed["duration"], 700.0);
        assert_eq!(parsed["delay"], 120.0);
        assert_eq!(parsed["easing"], SPRING);
        assert_eq!(parsed["fill"], "backwards");
    }
}
