//! Grimoire des champions (`draft_grimoire.html`, `champions.js`) : la liste de tous les champions, en
//! recouvrement de l'écran de draft, pour choisir un pick ou un ban à la main.
//!
//! L'application trie et annote les tuiles ; ici on filtre (recherche sans accents, rôle, pool), on
//! pilote la sélection et la barre du bas, et on agit par les mêmes fonctions que les cartes de la
//! rangée (`hover_pick`, `aim_ban`, `confirm_lock`, `confirm_ban`).

use std::sync::Arc;

use js_sys::JsString;
use leptos::html::{Div, Input};
use leptos::leptos_dom::helpers::{request_animation_frame, window_event_listener};
use leptos::prelude::*;
use ls_domain::view::{Grimoire, GrimoireView, Tile};
use serde_json::json;
use wasm_bindgen::JsCast as _;
use web_sys::Element;

use super::Local;
use super::actions;
use crate::{api, motion};

/// Les tuiles qui jouent leur entrée à chaque filtre.
const ANIMATED_TILES: u32 = 48;

/// Texte sans accents ni majuscules, comme `plain` de `champions.js` et de l'application.
fn plain(text: &str) -> String {
    let decomposed = String::from(JsString::from(text).normalize("NFD"));
    decomposed
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect::<String>()
        .to_lowercase()
}

/// La tuile passe-t-elle les filtres (rôle, pool, recherche) ?
fn visible(tile: &Tile, role: &str, pool_only: bool, query: &str) -> bool {
    (role == "all" || tile.roles.split(' ').any(|known| known == role))
        && (!pool_only || tile.pool)
        && (query.is_empty() || tile.search.contains(query))
}

/// Le verbe de l'action, avec sa majuscule (« Bannir », « Verrouiller »).
fn capitalized(verb: &str) -> String {
    let mut chars = verb.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Les filtres du grimoire : rôle, pool seul, recherche (sans accents).
#[derive(Clone, Copy)]
struct Filters {
    role: RwSignal<String>,
    pool_only: RwSignal<bool>,
    query: RwSignal<String>,
}

impl Filters {
    /// La tuile passe-t-elle les filtres ?
    fn shows(self, tile: &Tile) -> bool {
        visible(
            tile,
            &self.role.get(),
            self.pool_only.get(),
            &self.query.get(),
        )
    }
}

/// Ouvre le grimoire si une draft est en cours ; sans effet s'il est déjà ouvert.
pub(super) fn open(local: Local) {
    if local.grid.get_untracked().is_some() || local.state.get_untracked().is_none() {
        return;
    }
    leptos::task::spawn_local(async move {
        let latest = api::draft_grimoire().await;
        if !local.alive() {
            return;
        }
        match latest {
            Ok(view) if local.grid.get_untracked().is_none() => local.grid.set(Some(view)),
            Ok(_) => {}
            Err(refusal) => leptos::logging::warn!("{}", refusal.message),
        }
    });
}

/// Choisit une tuile : sélection, aperçu, et même geste que la carte du classement.
fn choose(
    local: Local,
    ban: bool,
    selected: RwSignal<Option<Tile>>,
    tile: &Tile,
    disc: Option<Element>,
) {
    if !tile.gone.is_empty() {
        return;
    }
    selected.set(Some(tile.clone()));
    if ban {
        actions::aim_ban(local, tile.id, tile.name.clone());
    } else {
        actions::hover_pick(local, tile.id, tile.name.clone(), tile.img.clone());
    }
    if !motion::reduced()
        && let Some(disc) = disc
    {
        motion::bloom(&disc);
    }
}

/// L'action de la barre du bas ; le grimoire se referme quand le client l'accepte.
fn act(local: Local, ban: bool, selected: RwSignal<Option<Tile>>) {
    if selected.get_untracked().is_none() {
        return;
    }
    leptos::task::spawn_local(async move {
        let done = if ban {
            actions::confirm_ban(local).await
        } else {
            actions::confirm_lock(local).await
        };
        if done {
            local.grid.set(None);
        }
    });
}

/// Le disque du portrait de la tuile cliquée.
fn disc(event: &web_sys::Event) -> Option<Element> {
    event
        .current_target()?
        .dyn_into::<Element>()
        .ok()?
        .query_selector(".g-disc")
        .ok()
        .flatten()
}

/// Les tuiles visibles arrivent en tournant, l'une après l'autre (`applyFilters`).
fn animate_tiles(root: &Element, quick: bool) {
    if motion::reduced() {
        return;
    }
    let Ok(tiles) = root.query_selector_all(".g-tile:not([hidden])") else {
        return;
    };
    let (start, step) = if quick { (0, 6) } else { (220, 14) };
    for index in 0..tiles.length().min(ANIMATED_TILES) {
        let Some(tile) = tiles
            .item(index)
            .and_then(|node| node.dyn_into::<Element>().ok())
        else {
            continue;
        };
        let frames = json!([
            {"opacity": 0, "transform": "scale(.55) translateY(12px) rotate(-8deg)"},
            {"opacity": 1, "transform": "none"},
        ]);
        let options = json!({
            "duration": 420,
            "delay": start + index * step,
            "easing": motion::ease("ressort"),
            "fill": "backwards",
        });
        motion::animate(&tile, &frames.to_string(), &options.to_string());
    }
}

/// Le grimoire quand aucune draft n'est en cours.
fn none(local: Local) -> impl IntoView {
    view! {
        <div class="g-overlay g-pick" id="d-grid" role="dialog" aria-label="Grimoire des champions">
            <div class="g-none">"Pas de champ select en cours."</div>
            <button
                type="button"
                class="g-close"
                data-grid-close=""
                aria-label="Fermer"
                title="Fermer (Échap)"
                on:click=move |_| local.grid.set(None)
            >
                "×"
            </button>
        </div>
    }
}

/// Une tuile de champion.
fn tile_view(
    local: Local,
    ban: bool,
    selected: RwSignal<Option<Tile>>,
    tile: &Tile,
    filters: Filters,
) -> impl IntoView + use<> {
    let id = tile.id;
    let img = tile
        .img
        .as_deref()
        .map(api::image_url)
        .map(|src| view! { <img src=src alt="" loading="lazy" /> });
    let strike = (!tile.gone.is_empty())
        .then(|| view! { <span class="g-strike" aria-hidden="true"></span> });
    let pool = tile
        .pool
        .then(|| view! { <span class="g-pool" aria-hidden="true"></span> });
    let on_click = tile.clone();
    let on_double = tile.clone();
    let on_key = tile.clone();
    let hidden = tile.clone();
    view! {
        <div
            class=if tile.gone.is_empty() { "g-tile" } else { "g-tile is-gone" }
            class:is-sel=move || selected.get().is_some_and(|picked| picked.id == id)
            data-id=tile.id.to_string()
            data-search=tile.search.clone()
            data-roles=tile.roles.clone()
            data-pool=if tile.pool { "1" } else { "0" }
            data-gone=tile.gone.clone()
            data-name=tile.name.clone()
            data-info=tile.info.clone()
            title=tile.tip.clone()
            role="button"
            tabindex="0"
            hidden=move || !filters.shows(&hidden)
            on:click=move |event| choose(local, ban, selected, &on_click, disc(&event))
            on:dblclick=move |event| {
                if on_double.gone.is_empty() {
                    choose(local, ban, selected, &on_double, disc(&event));
                    act(local, ban, selected);
                }
            }
            on:keydown=move |event| {
                if event.key() == "Enter" || event.key() == " " {
                    event.prevent_default();
                    choose(local, ban, selected, &on_key, disc(&event));
                }
            }
        >
            <div class="g-portrait">
                <div class="g-disc">{img}</div>
                {strike}
                {pool}
            </div>
            <span class="g-name">{tile.name.clone()}</span>
            <span class=format!("g-meta g-tone-{}", tile.tone)>{tile.meta.clone()}</span>
        </div>
    }
}

/// Le grimoire d'une draft en cours.
#[component]
fn Grid(local: Local, grimoire: Grimoire) -> impl IntoView {
    let ban = grimoire.mode == "ban";
    let verb = capitalized(&grimoire.verb);
    let role = RwSignal::new(if grimoire.default_role.is_empty() {
        "all".to_owned()
    } else {
        grimoire.default_role.clone()
    });
    let pool_only = RwSignal::new(false);
    let query = RwSignal::new(String::new());
    // L'aperçu de départ : ma cible actuelle, sinon rien.
    let start = local.state.get_untracked().and_then(|state| {
        let current = if ban {
            local
                .ban_sel
                .get_untracked()
                .filter(|id| *id != 0)
                .or(Some(state.ban_hover_id))
        } else {
            local
                .sel
                .get_untracked()
                .filter(|id| *id != 0)
                .or(Some(state.hover_id))
        };
        current.filter(|id| *id != 0)
    });
    let selected = RwSignal::new(start.and_then(|id| {
        grimoire
            .tiles
            .iter()
            .find(|tile| tile.id == id && tile.gone.is_empty())
            .cloned()
    }));

    let tiles = Arc::new(grimoire.tiles.clone());
    let count = Memo::new({
        let tiles = Arc::clone(&tiles);
        move |_| {
            let (role, pool_only, query) = (role.get(), pool_only.get(), query.get());
            tiles
                .iter()
                .filter(|tile| visible(tile, &role, pool_only, &query))
                .count()
        }
    });
    let filters = Filters {
        role,
        pool_only,
        query,
    };

    let root = super::view::fresh::<Div>(local);
    root.on_load(|element| {
        if !motion::reduced() {
            let frames = json!([
                {"clipPath": "circle(0% at 78% 72%)"},
                {"clipPath": "circle(150% at 78% 72%)"},
            ]);
            let options = json!({"duration": 720, "easing": motion::ease("standard")});
            motion::animate(&element, &frames.to_string(), &options.to_string());
        }
    });
    let first = StoredValue::new(true);
    Effect::new(move |_| {
        role.track();
        pool_only.track();
        query.track();
        let quick = !first.get_value();
        first.set_value(false);
        request_animation_frame(move || {
            if let Some(root) = root.try_get_untracked().flatten() {
                animate_tiles(&root, quick);
            }
        });
    });
    let search = NodeRef::<Input>::new();
    search.on_load(|input| {
        let _ = input.focus();
    });

    let chips = grimoire
        .chips
        .iter()
        .map(|chip| {
            let key = chip.key.clone();
            let on = chip.key.clone();
            view! {
                <button
                    type="button"
                    class="g-chip"
                    class:is-on=move || role.get() == on
                    data-role-chip=chip.key.clone()
                    style=format!("--h: {}", chip.hue)
                    on:click=move |_| role.set(key.clone())
                >
                    {chip.label.clone()}
                </button>
            }
        })
        .collect_view();
    let cards = grimoire
        .tiles
        .iter()
        .map(|tile| tile_view(local, ban, selected, tile, filters))
        .collect_view();
    let name = move || selected.get().map(|tile| tile.name);
    view! {
        <div
            class=format!("g-overlay g-{}", grimoire.mode)
            id="d-grid"
            role="dialog"
            aria-label="Grimoire des champions"
            data-mode=grimoire.mode.clone()
            data-role=grimoire.default_role.clone()
            data-verb=grimoire.verb.clone()
            node_ref=root
        >
            <svg class="g-fx" data-spin="240" viewBox="-420 -420 840 840" aria-hidden="true">
                <circle data-ink="1500" r="410" />
                <path data-ink="2100" d="M0,-410 L241,331.7 L-389.9,-126.7 L389.9,-126.7 L-241,331.7 Z" />
            </svg>
            <div class="g-head">
                <div class="g-titles">
                    <span class="g-kicker">{grimoire.kicker.clone()}</span>
                    <span class="g-title">"Grimoire des champions"</span>
                </div>
                <div class="g-tools">
                    <label class="g-search">
                        <svg viewBox="0 0 16 16" aria-hidden="true">
                            <circle cx="7" cy="7" r="5" />
                            <path d="M11 11l3.5 3.5" />
                        </svg>
                        <input
                            type="search"
                            id="g-q"
                            placeholder="Rechercher un champion"
                            autocomplete="off"
                            aria-label="Rechercher un champion"
                            node_ref=search
                            on:input=move |event| query.set(plain(event_target_value(&event).trim()))
                        />
                    </label>
                    <button
                        type="button"
                        class="g-close"
                        data-grid-close=""
                        aria-label="Fermer"
                        title="Fermer (Échap)"
                        on:click=move |_| local.grid.set(None)
                    >
                        <svg viewBox="0 0 12 12" aria-hidden="true">
                            <path d="M2 2l8 8M10 2l-8 8" />
                        </svg>
                    </button>
                </div>
            </div>
            <div class="g-filters">
                {chips} <span class="g-sep" aria-hidden="true"></span>
                <button
                    type="button"
                    class="g-chip g-chip-pool"
                    class:is-on=move || pool_only.get()
                    data-pool-toggle=""
                    aria-pressed=move || pool_only.get().to_string()
                    on:click=move |_| pool_only.update(|on| *on = !*on)
                >
                    <span class="g-diamond" aria-hidden="true"></span>
                    {grimoire.pool_label.clone()}
                </button>
                <span class="g-count" id="g-count" aria-live="polite">
                    {move || {
                        let shown = count.get();
                        format!("{shown} champion{}", if shown > 1 { "s" } else { "" })
                    }}
                </span>
            </div>
            <div class="g-scroll">
                <div class="g-grid" id="g-grid">
                    {cards}
                </div>
                <div class="g-none" id="g-none" hidden=move || count.get() > 0>
                    "Aucun champion ne répond à cette recherche."
                </div>
            </div>
            <div class="g-bar">
                <div class="g-sel-portrait">
                    <img
                        id="g-sel-img"
                        alt=""
                        src=move || {
                            selected
                                .get()
                                .and_then(|tile| tile.img)
                                .map(|path| api::image_url(&path))
                        }
                    />
                </div>
                <div class="g-sel-text">
                    <span class="g-sel-name" id="g-sel-name">
                        {move || name().unwrap_or_else(|| "Choisis un champion".to_owned())}
                    </span>
                    <span class="g-sel-info" id="g-sel-info">
                        {move || selected.get().map(|tile| tile.info).unwrap_or_default()}
                    </span>
                </div>
                <span class="g-hint">{format!("Double-clic pour {}", grimoire.verb)}</span>
                <button
                    type="button"
                    class="g-secondary"
                    data-grid-close=""
                    on:click=move |_| local.grid.set(None)
                >
                    "Fermer"
                </button>
                <button
                    type="button"
                    class=if ban { "d-act d-act-ban" } else { "d-act d-act-lock" }
                    id="g-act"
                    disabled=move || selected.get().is_none()
                    on:click=move |_| act(local, ban, selected)
                >
                    {move || match name() {
                        Some(name) => format!("{verb} {name}"),
                        None => verb.clone(),
                    }}
                </button>
            </div>
        </div>
    }
}

/// Le recouvrement du grimoire : fermé par Échap, par ses boutons, ou quand la draft change de phase.
#[component]
pub(super) fn Overlay(local: Local) -> impl IntoView {
    let escape = window_event_listener(leptos::ev::keydown, move |event| {
        if event.key() == "Escape" && local.grid.get_untracked().is_some() {
            local.grid.set(None);
        }
    });
    on_cleanup(move || escape.remove());
    // Le passage des bans aux picks (ou le verrouillage) change ce que la liste permet : on referme.
    Effect::new(move |_| {
        let state = local.state.get();
        let banning = state
            .as_ref()
            .is_some_and(|state| state.kind.as_deref() == Some("ban"));
        let locked = state.is_some_and(|state| state.locked_id != 0);
        let open_in_ban = local.grid.with_untracked(|grid| match grid {
            Some(GrimoireView::Full(grimoire)) => Some(grimoire.mode == "ban"),
            _ => None,
        });
        if open_in_ban.is_some_and(|ban| ban != banning || locked) {
            local.grid.set(None);
        }
    });
    move || {
        local.grid.get().map(|grid| match grid {
            GrimoireView::Full(grimoire) => {
                view! { <Grid local=local grimoire=*grimoire /> }.into_any()
            }
            GrimoireView::Empty(_) => none(local).into_any(),
        })
    }
}
