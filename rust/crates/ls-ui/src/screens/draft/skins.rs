//! La rangée de skins du champion verrouillé (`paintSkins`, `revealSkins`, `pickSkin` de `draft.js`) :
//! le skin marqué est mon dernier clic tant que le client ne l'a pas confirmé (quelques secondes), sinon
//! celui du client.

use leptos::prelude::*;
use ls_domain::config::client::{
    DRAFT_HOLD_MS, SKIN_REVEAL_DELAY_MS, SKIN_REVEAL_MS, SKIN_REVEAL_STEP_MS, SKIN_SPLASH_MS,
};
use ls_domain::view::{SkinCard, SkinRow};
use serde_json::json;
use wasm_bindgen::JsCast;
use web_sys::Element;

use super::{Local, actions, now_ms, query};
use crate::{api, motion};

/// Mon dernier clic sur un skin.
#[derive(Clone, PartialEq)]
pub(super) struct Pick {
    /// Le skin choisi.
    id: i64,
    /// Jusqu'à cet instant (ms), il prime sur ce que le client annonce.
    until: f64,
    /// Son illustration, montrée tout de suite.
    splash: Option<String>,
}

/// Le skin marqué : mon dernier clic tant que le client ne l'a pas confirmé, sinon celui du client.
pub(super) fn chosen(local: Local) -> Memo<i64> {
    Memo::new(move |_| {
        let known = local
            .state
            .with(|state| state.as_ref().map_or(0, |state| state.skin_id));
        match local.skin_pick.get() {
            Some(pick) if pick.until > local.now.get() => pick.id,
            _ => known,
        }
    })
}

/// L'illustration du skin choisi : mon clic récent, sinon celle de la scène.
pub(super) fn splash(local: Local, scene: Option<String>) -> Option<String> {
    local
        .skin_pick
        .get()
        .filter(|pick| pick.until > local.now.get())
        .and_then(|pick| pick.splash)
        .or(scene)
}

/// Le titre de la rangée : « Skin · Nom » du skin marqué.
pub(super) fn title(skin: &SkinRow, chosen: i64) -> String {
    let name = skin
        .cards
        .iter()
        .find(|card| card.id == chosen)
        .map_or(skin.chosen_name.as_str(), |card| card.name.as_str());
    format!("Skin · {name}")
}

/// Une carte de skin.
pub(super) fn card(local: Local, card: &SkinCard, chosen: Memo<i64>) -> impl IntoView + use<> {
    let (id, owned) = (card.id, card.owned);
    let class = move || {
        format!(
            "d-skin{}{}",
            if owned { "" } else { " is-locked" },
            if chosen.get() == id { " is-sel" } else { "" }
        )
    };
    let image = card
        .img
        .as_deref()
        .map(|img| view! { <img src=api::image_url(img) alt="" loading="lazy" /> });
    let lock = (!owned).then(|| {
        view! {
            <span class="d-skin-lock" aria-hidden="true">
                <svg viewBox="0 0 12 12">
                    <rect x="2.5" y="5.5" width="7" height="5" rx="1" />
                    <path d="M4 5.5V4a2 2 0 0 1 4 0v1.5" />
                </svg>
            </span>
        }
    });
    let picked = card.clone();
    let title = format!("{}{}", card.name, if owned { "" } else { " · non possédé" });
    view! {
        <div
            class=class
            data-skin=id.to_string()
            data-owned=if owned { "1" } else { "0" }
            data-name=card.name.clone()
            title=title
            role="button"
            tabindex="0"
            on:click=move |event| {
                if let Some(element) = event
                    .current_target()
                    .and_then(|target| target.dyn_into::<Element>().ok())
                {
                    pick(local, &picked, &element);
                }
            }
        >
            {image}
            <div class="d-skin-name">{card.name.clone()}</div>
            {lock}
            <span class="d-skin-mark" aria-hidden="true"></span>
        </div>
    }
}

/// Les cartes arrivent en tournant, l'une après l'autre.
pub(super) fn reveal(row: &Element) {
    if motion::reduced() {
        return;
    }
    let row = row.clone();
    leptos::leptos_dom::helpers::request_animation_frame(move || {
        let Ok(cards) = row.query_selector_all(".d-skin") else {
            return;
        };
        let frames = json!([
            {"opacity": 0, "transform": "translateY(40px) rotateY(70deg)"},
            {"opacity": 1, "transform": "none"},
        ])
        .to_string();
        for index in 0..cards.length() {
            let Some(card) = cards
                .item(index)
                .and_then(|node| node.dyn_into::<Element>().ok())
            else {
                continue;
            };
            let options = json!({
                "duration": SKIN_REVEAL_MS,
                "delay": SKIN_REVEAL_DELAY_MS + f64::from(index) * SKIN_REVEAL_STEP_MS,
                "easing": motion::ease("entree"),
                "fill": "backwards",
            });
            motion::animate(&card, &frames, &options.to_string());
        }
    });
}

/// Choisit un skin possédé : aperçu et illustration tout de suite, écriture dans le champ select.
fn pick(local: Local, card: &SkinCard, element: &Element) {
    let locked = local
        .state
        .with_untracked(|state| state.as_ref().is_some_and(|state| state.locked_id != 0));
    if !card.owned || !locked {
        return;
    }
    let id = card.id;
    let splash = card
        .img
        .as_ref()
        .map(|img| img.replace("/loading/", "/splash/"));
    local.skin_pick.set(Some(Pick {
        id,
        until: now_ms() + DRAFT_HOLD_MS,
        splash: splash.clone(),
    }));
    if !motion::reduced() {
        if splash.is_some() {
            leptos::leptos_dom::helpers::request_animation_frame(move || {
                if local.alive()
                    && let Some(image) = query("#draft-stage .d-splash img")
                {
                    let frames = json!([
                        {"opacity": 0, "transform": "scale(1.12)", "filter": "brightness(2.2) saturate(1.6)"},
                        {"opacity": 1, "transform": "scale(1)", "filter": "none"},
                    ]);
                    let options =
                        json!({"duration": SKIN_SPLASH_MS, "easing": motion::ease("entree")});
                    motion::animate(&image, &frames.to_string(), &options.to_string());
                }
            });
        }
        let (x, y) = motion::center(element);
        let options = json!({
            "n": 50,
            "speed": 7,
            "glyphs": 6,
            "ringR": 120,
            "colors": [motion::color("gold"), motion::color("copper"), motion::color("violet")],
        });
        motion::burst(x, y, &options.to_string());
    }
    leptos::task::spawn_local(async move {
        if let Err(refusal) = api::draft_skin(id).await {
            actions::toast(local, refusal.message);
        }
    });
}
