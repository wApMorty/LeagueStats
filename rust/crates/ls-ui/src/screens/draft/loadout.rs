//! La colonne loadout (`runes.js`) : page de runes, sorts d'invocateur et objets du champion
//! sélectionné ou verrouillé. L'application donne la page prévue (`draft_loadout`) et les arbres de
//! Data Dragon (`draft_runes`) ; ce module tient la copie de travail, la page modifiée à la main (qui
//! prime sur l'import du lock-in) et « Envoyer au client ».
//!
//! Une réponse qui arrive pour un champion qui n'est plus le courant est ignorée (jeton `token`, comme
//! `lo !== mine` de `runes.js`), et tout rappel différé vérifie que l'écran est encore là.

use std::sync::Arc;

use leptos::html::{Aside, Div};
use leptos::leptos_dom::helpers::{request_animation_frame, window_event_listener};
use leptos::prelude::*;
use ls_domain::config::client::{LOADOUT_ENTER_DELAY_MS, LOADOUT_ENTER_MS, LOADOUT_ENTER_STEP_MS};
use ls_domain::view::{LoadoutPlan, PagesReady, PlanReady, PlanView, RunePage, RunesPayload};
use serde_json::json;
use wasm_bindgen::JsCast;
use web_sys::Element;

use super::{Local, actions, plan, query, runes};
use crate::{api, motion};

/// Les deux touches des sorts d'invocateur.
const SPELL_KEYS: [&str; 2] = ["D", "F"];

/// La copie de travail de la colonne.
#[derive(Clone, PartialEq)]
pub(super) struct Lo {
    /// Le champion montré.
    pub(super) champion: u32,
    /// Empreinte de la scène qui a demandé cette page (`state.loadout`).
    pub(super) key: String,
    /// Où en est la lecture.
    pub(super) status: Status,
    /// Page ou sorts modifiés à la main.
    pub(super) modified: bool,
    /// La page est partie dans le client.
    pub(super) pushed: bool,
    /// Le sort dont la liste est ouverte (0 : D, 1 : F).
    pub(super) picker: Option<usize>,
}

/// La lecture de la page prévue.
#[derive(Clone, PartialEq)]
pub(super) enum Status {
    /// En cours.
    Loading,
    /// Impossible, avec la raison.
    Unavailable(String),
    /// Lue.
    Ready(Box<Ready>),
}

/// Une page prévue et sa copie modifiable.
#[derive(Clone, PartialEq)]
pub(super) struct Ready {
    /// La page telle que l'application l'a donnée.
    pub(super) base: PlanReady,
    /// La copie de travail.
    pub(super) page: RunePage,
    /// Les sorts de la copie de travail.
    pub(super) spells: [i64; 2],
}

/// Les pages `OneTricks` au choix, ouvertes en recouvrement.
#[derive(Clone, PartialEq)]
pub(super) struct Pages {
    /// Le champion pour lequel elles ont été demandées.
    pub(super) champion: u32,
    /// Où en est la lecture.
    pub(super) view: PagesStatus,
}

/// La lecture des pages `OneTricks`.
#[derive(Clone, PartialEq)]
pub(super) enum PagesStatus {
    /// En cours.
    Loading,
    /// Indisponibles, avec la raison.
    Failed(String),
    /// Lues.
    Ready(Box<PagesReady>),
}

/// L'état de la colonne : des signaux copiables, créés avec l'écran.
#[derive(Clone, Copy)]
pub(super) struct Model {
    /// Arbres, fragments et sorts, lus une fois.
    pub(super) tree: RwSignal<Option<Arc<RunesPayload>>>,
    /// La copie de travail ; `None` sans champion.
    pub(super) lo: RwSignal<Option<Lo>>,
    /// Génération de la copie de travail : une réponse d'une génération passée est ignorée.
    token: StoredValue<u32>,
    /// Le dernier champion dont la colonne a joué son entrée.
    painted: StoredValue<u32>,
    /// La page ouverte dans l'éditeur.
    pub(super) editor: RwSignal<Option<RunePage>>,
    /// Les pages `OneTricks` ouvertes.
    pub(super) pages: RwSignal<Option<Pages>>,
    /// Le plan de jeu compact.
    pub(super) plan: RwSignal<Option<PlanView>>,
    /// Champion et empreinte du dernier plan demandé.
    pub(super) plan_key: StoredValue<String>,
    /// Génération du plan demandé.
    pub(super) plan_token: StoredValue<u32>,
}

impl Model {
    pub(super) fn new() -> Self {
        Self {
            tree: RwSignal::new(None),
            lo: RwSignal::new(None),
            token: StoredValue::new(0),
            painted: StoredValue::new(0),
            editor: RwSignal::new(None),
            pages: RwSignal::new(None),
            plan: RwSignal::new(None),
            plan_key: StoredValue::new(String::new()),
            plan_token: StoredValue::new(0),
        }
    }

    /// La copie de travail prête, s'il y en a une.
    fn ready(self) -> Option<Ready> {
        self.lo
            .with_untracked(|lo| match lo.as_ref().map(|lo| &lo.status) {
                Some(Status::Ready(ready)) => Some((**ready).clone()),
                _ => None,
            })
    }
}

/// Le nom du champion, d'après la scène.
fn name_of(local: Local, champion: u32) -> String {
    local
        .state
        .with(|state| {
            state
                .as_ref()
                .and_then(|state| state.names.get(&champion.to_string()).cloned())
        })
        .unwrap_or_default()
}

/// Un arbre, des fragments et des sorts : lus une fois. Faux si l'application ne les a pas.
async fn ensure_tree(local: Local) -> bool {
    if local.loadout.tree.get_untracked().is_some() {
        return true;
    }
    match api::draft_runes().await {
        Ok(payload) if !payload.styles.is_empty() => {
            if local.alive() {
                local.loadout.tree.set(Some(Arc::new(payload)));
            }
            true
        }
        _ => false,
    }
}

/// Suit le champion montré (sélectionné avant le lock, verrouillé ensuite ; la page écrite par le Live
/// Coach la remplace) : `follow` et `Draft.onSync` de `runes.js`, `refresh` de `draft_plan.js`.
pub(super) fn watch(local: Local) {
    let Some(state) = local.state.get() else {
        return;
    };
    let selected = local.sel.get();
    let champion = if state.locked_id == 0 {
        selected.unwrap_or(0)
    } else {
        state.locked_id
    };
    let model = local.loadout;
    // Le verrouillage ou un autre champion rend la page éditée caduque.
    let current = model.lo.get_untracked();
    if model.editor.get_untracked().is_some() && (current.is_none() || state.locked_id != 0) {
        model.editor.set(None);
    }
    plan::refresh(local, champion, &state.loadout);
    if champion == 0 {
        if current.is_some() {
            model.token.update_value(|token| *token += 1);
            model.lo.set(None);
        }
    } else {
        match current {
            Some(lo) if lo.champion == champion => {
                // Page (ré)écrite par le Live Coach, adversaire ou poste nouveau.
                if !lo.modified && lo.key != state.loadout {
                    load(local, champion, state.loadout);
                }
            }
            other => {
                if other.is_some_and(|lo| lo.modified) {
                    // La main ne vaut que pour ce champion.
                    set_manual(local, false);
                }
                load(local, champion, state.loadout);
            }
        }
    }
    // Les pages `OneTricks` ouvertes pour un autre champion se ferment (après la lecture ci-dessus).
    let shown = model.lo.get_untracked().map(|lo| lo.champion);
    if model.pages.with_untracked(|pages| {
        pages
            .as_ref()
            .is_some_and(|pages| Some(pages.champion) != shown)
    }) {
        model.pages.set(None);
    }
}

/// Dit au Live Coach que la page est modifiée à la main (son import du lock-in s'efface) ou rétablie.
fn set_manual(local: Local, on: bool) {
    leptos::task::spawn_local(async move {
        if let Err(refusal) = api::draft_loadout_manual(on).await {
            actions::toast(local, refusal.message);
        }
    });
}

/// Lit la page prévue de `champion` ; la copie de travail repart de zéro.
fn load(local: Local, champion: u32, key: String) {
    let model = local.loadout;
    let token = model.token.get_value() + 1;
    model.token.set_value(token);
    model.lo.set(Some(Lo {
        champion,
        key,
        status: Status::Loading,
        modified: false,
        pushed: false,
        picker: None,
    }));
    leptos::task::spawn_local(async move {
        let plan = api::draft_loadout(champion).await;
        if !local.alive() {
            return;
        }
        let tree = ensure_tree(local).await;
        // Écran quitté, champion changé ou page rechargée entre-temps.
        if !local.alive() || model.token.get_value() != token {
            return;
        }
        let status = match plan {
            Ok(LoadoutPlan::Ready(ready)) if tree => {
                match <[i64; 2]>::try_from(ready.spells.clone()) {
                    Ok(spells) => Status::Ready(Box::new(Ready {
                        page: ready.page.clone(),
                        spells,
                        base: *ready,
                    })),
                    Err(_) => Status::Unavailable("Page indisponible".to_owned()),
                }
            }
            Ok(LoadoutPlan::Unavailable(none)) => Status::Unavailable(none.reason),
            _ => Status::Unavailable("Page indisponible".to_owned()),
        };
        model.lo.update(|lo| {
            if let Some(lo) = lo {
                lo.status = status;
            }
        });
    });
}

/// La page ou les sorts changent : la main prime sur l'import du lock-in (dit une fois au Live Coach).
fn mark_modified(local: Local) {
    let first = local
        .loadout
        .lo
        .with_untracked(|lo| lo.as_ref().is_some_and(|lo| !lo.modified));
    local.loadout.lo.update(|lo| {
        if let Some(lo) = lo {
            lo.modified = true;
            lo.pushed = false;
        }
    });
    if first {
        set_manual(local, true);
    }
}

/// Éclot l'élément qui correspond à `selector` dans la colonne, une fois dessinée.
fn bloom_at(local: Local, selector: String) {
    if motion::reduced() {
        return;
    }
    request_animation_frame(move || {
        if local.alive()
            && let Some(node) = query(&format!(".d-loadout {selector}"))
        {
            motion::bloom(&node);
        }
    });
}

/// Choisit le sort `id` pour l'emplacement `slot` ; l'autre emplacement prend l'ancien s'il avait `id`.
fn pick_spell(local: Local, slot: usize, id: i64) {
    local.loadout.lo.update(|lo| {
        if let Some(Lo {
            status: Status::Ready(ready),
            picker,
            ..
        }) = lo
        {
            let other = 1 - slot;
            if ready.spells[other] == id {
                ready.spells[other] = ready.spells[slot];
            }
            ready.spells[slot] = id;
            *picker = None;
        }
    });
    mark_modified(local);
    bloom_at(local, format!(r#"[data-spell-slot="{slot}"]"#));
}

/// « Échanger D ⇄ F ».
fn swap_spells(local: Local) {
    local.loadout.lo.update(|lo| {
        if let Some(Lo {
            status: Status::Ready(ready),
            ..
        }) = lo
        {
            ready.spells.swap(0, 1);
        }
    });
    mark_modified(local);
    bloom_at(local, r#"[data-spell-slot="0"]"#.to_owned());
}

/// La page appliquée (éditeur ou page `OneTricks`) : copie de travail, éclosion de la rune majeure.
pub(super) fn apply_page(local: Local, page: RunePage) {
    let primary = page.primary;
    local.loadout.lo.update(|lo| {
        if let Some(Lo {
            status: Status::Ready(ready),
            ..
        }) = lo
        {
            ready.page = page;
        }
    });
    mark_modified(local);
    if motion::reduced() {
        return;
    }
    request_animation_frame(move || {
        if !local.alive() {
            return;
        }
        let Some(key) = query(".d-loadout [data-keystone]") else {
            return;
        };
        motion::bloom(&key);
        let (x, y) = motion::center(&key);
        let color = local.loadout.tree.with_untracked(|tree| {
            tree.as_ref()
                .and_then(|tree| tree.styles.iter().find(|style| style.id == primary))
                .map(|style| style.color.clone())
        });
        let options = json!({
            "n": 60,
            "speed": 8,
            "glyphs": 8,
            "ringR": 140,
            "colors": [color.unwrap_or_else(|| motion::color("mint"))],
        });
        motion::burst(x, y, &options.to_string());
        motion::flash(&motion::color("magenta"), 0.2, 380.0);
    });
}

/// « Rétablir » : la copie de travail revient à la page prévue, et l'import du lock-in reprend.
fn restore(local: Local) {
    local.loadout.lo.update(|lo| {
        if let Some(Lo {
            status: Status::Ready(ready),
            modified,
            pushed,
            picker,
            ..
        }) = lo
        {
            ready.page = ready.base.page.clone();
            ready.spells = <[i64; 2]>::try_from(ready.base.spells.clone()).unwrap_or(ready.spells);
            *modified = false;
            *pushed = false;
            *picker = None;
        }
    });
    set_manual(local, false);
}

/// « Envoyer au client » : la page et les sorts de la copie de travail partent dans le client `LoL`.
pub(super) fn push(local: Local) {
    let model = local.loadout;
    let Some(ready) = model.ready() else {
        return;
    };
    let token = model.token.get_value();
    leptos::task::spawn_local(async move {
        let sent = api::draft_loadout_send(&ready.page, ready.spells).await;
        if !local.alive() {
            return;
        }
        match sent {
            Ok(_) if model.token.get_value() == token => model.lo.update(|lo| {
                if let Some(lo) = lo {
                    lo.pushed = true;
                }
            }),
            Ok(_) => {}
            Err(refusal) => actions::toast(local, refusal.message),
        }
    });
}

/// Un clic hors de la liste des sorts la ferme (`document.addEventListener("click")` de `runes.js`).
fn close_picker_on_outside_click(local: Local, event: &web_sys::MouseEvent) {
    let open = local.loadout.lo.with_untracked(|lo| {
        lo.as_ref()
            .is_some_and(|lo| lo.picker.is_some() && matches!(lo.status, Status::Ready(_)))
    });
    if !open {
        return;
    }
    let inside = event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .is_some_and(|target| target.closest(".lo-spells").ok().flatten().is_some());
    if !inside {
        local.loadout.lo.update(|lo| {
            if let Some(lo) = lo {
                lo.picker = None;
            }
        });
    }
}

/// Le champion et le poste de l'en-tête de la colonne.
fn head(local: Local, role: &str) -> impl IntoView + use<> {
    let role = role.to_owned();
    let kicker = {
        let role = role.clone();
        move || {
            let champion = local
                .loadout
                .lo
                .with(|lo| lo.as_ref().map(|lo| lo.champion));
            let name = champion.map(|champion| name_of(local, champion));
            let name = name
                .filter(|name| !name.is_empty())
                .map(|name| format!(" · {name}"))
                .unwrap_or_default();
            let role = if role.is_empty() {
                String::new()
            } else {
                format!(" {role}")
            };
            format!("Loadout{name}{role}")
        }
    };
    let tag = move || {
        local
            .loadout
            .lo
            .with(|lo| match lo.as_ref().map(|lo| (lo.modified, &lo.status)) {
                Some((true, Status::Ready(_))) => {
                    Some(view! { <span class="lo-pill">"Modifiée à la main"</span> }.into_any())
                }
                Some((false, Status::Ready(ready))) => {
                    let text = source_text(&ready.base);
                    Some(view! { <span class="lo-meta">{text}</span> }.into_any())
                }
                _ => None,
            })
    };
    view! {
        <div class="lo-head">
            <div class="d-kicker">{kicker}</div>
            <div class="lo-title-row">
                <span class="lo-title">"Runes & sorts"</span>
                {tag}
            </div>
        </div>
    }
}

/// Le nom du site d'où vient la page, s'il est connu.
fn site(base: &PlanReady) -> Option<&'static str> {
    match base.origin.as_deref().unwrap_or(&base.source) {
        "onetricks" => Some("OneTricks"),
        "lolalytics" => Some("LoLalytics"),
        _ => None,
    }
}

/// Le site et ses parties (« 2 534 parties »), ou « Page du client » et son site une fois écrite.
fn source_text(base: &PlanReady) -> String {
    let site = site(base);
    if base.source == "client" {
        return site.map_or("Page du client".to_owned(), |site| {
            format!("Page du client · {site}")
        });
    }
    let games = base.games;
    let games = if games < 1000 {
        games.to_string()
    } else {
        format!("{}\u{202f}{:03}", games / 1000, games % 1000)
    };
    format!("{} · {games} parties", site.unwrap_or(&base.source))
}

/// Les deux emplacements de sorts, la liste ouverte, et « Échanger D ⇄ F ».
fn spells_block(local: Local, ready: &Ready, picker: Option<usize>) -> impl IntoView + use<> {
    let tree = local.loadout.tree.get_untracked();
    let spell_of = {
        let tree = tree.clone();
        move |id: i64| {
            tree.as_ref()
                .and_then(|tree| tree.spells.iter().find(|spell| spell.id == id).cloned())
        }
    };
    let slots = ready
        .spells
        .iter()
        .enumerate()
        .map(|(slot, id)| {
            let spell = spell_of(*id);
            let image = spell.as_ref().map(|spell| {
                view! { <img src=api::image_url(&format!("/assets/spell/{}.png", spell.key)) alt="" /> }
            });
            let name = spell.map_or_else(|| id.to_string(), |spell| spell.name);
            view! {
                <div
                    class=if picker == Some(slot) { "lo-spell is-open" } else { "lo-spell" }
                    data-spell-slot=slot.to_string()
                    role="button"
                    tabindex="0"
                    on:click=move |_| {
                        local
                            .loadout
                            .lo
                            .update(|lo| {
                                if let Some(lo) = lo {
                                    lo.picker = if lo.picker == Some(slot) { None } else { Some(slot) };
                                }
                            });
                    }
                >
                    {image}
                    <div class="lo-spell-id">
                        <span class="lo-spell-name">{name}</span>
                        <span class="lo-spell-key">{format!("Touche {}", SPELL_KEYS[slot])}</span>
                    </div>
                </div>
            }
        })
        .collect_view();
    let picker_view = picker.and_then(|slot| {
        let tree = tree.as_ref()?;
        let choices = tree
            .spells
            .iter()
            .map(|spell| {
                let id = spell.id;
                let mine = ready.spells[slot] == id;
                view! {
                    <div
                        class=if mine { "lo-choice is-mine" } else { "lo-choice" }
                        role="button"
                        tabindex="0"
                        on:click=move |_| pick_spell(local, slot, id)
                    >
                        <img src=api::image_url(&format!("/assets/spell/{}.png", spell.key)) alt="" />
                        <span>{spell.name.clone()}</span>
                    </div>
                }
            })
            .collect_view();
        Some(view! {
            <div class="lo-picker" data-picker="">
                <div class="lo-picker-title">{format!("Choisir le sort {}", SPELL_KEYS[slot])}</div>
                <div class="lo-picker-grid">{choices}</div>
            </div>
        })
    });
    view! {
        <div class="lo-spells">
            <div class="lo-label">
                <span>"Sorts d'invocateur"</span>
                <a class="lo-swap" role="button" tabindex="0" on:click=move |_| swap_spells(local)>
                    "Échanger D ⇄ F"
                </a>
            </div>
            <div class="lo-spell-grid">{slots}</div>
            {picker_view}
        </div>
    }
}

/// Les objets, en lecture seule.
fn items_block(ready: &Ready) -> impl IntoView + use<> {
    let rows = ready
        .base
        .items
        .iter()
        .map(|block| {
            let images = block
                .ids
                .iter()
                .take(6)
                .map(|id| view! { <img src=api::image_url(&format!("/assets/item/{id}.png")) alt="" /> })
                .collect_view();
            view! {
                <div class="lo-item-row">
                    <span>{block.title.clone()}</span>
                    {images}
                </div>
            }
        })
        .collect_view();
    view! {
        <div class="lo-items">
            <div class="lo-label">"Objets · lecture seule"</div>
            {rows}
        </div>
    }
}

/// La note et les boutons du bas.
fn footer(local: Local, lo: &Lo, ready: &Ready) -> impl IntoView + use<> {
    let name = name_of(local, lo.champion);
    let note = if lo.pushed {
        "Page et sorts écrits dans le client LoL.".to_owned()
    } else if lo.modified {
        "Tes modifications partiront dans le client à l'envoi ; l'import au verrouillage ne les écrasera pas.".to_owned()
    } else if ready.base.source == "client" {
        "Page écrite dans le client au verrouillage (SPEC-15).".to_owned()
    } else {
        let of = if name.is_empty() {
            String::new()
        } else {
            format!(" de {name}")
        };
        format!("Import automatique au verrouillage{of} (SPEC-15).")
    };
    let restore_button = lo.modified.then(|| {
        view! {
            <button type="button" class="lo-restore" on:click=move |_| restore(local)>
                {format!("Rétablir {}", site(&ready.base).unwrap_or("la page prévue"))}
            </button>
        }
    });
    view! {
        <div class="lo-foot">
            <div class="lo-note">{note}</div>
            <div class="lo-buttons">
                <button type="button" class="lo-push" on:click=move |_| push(local)>
                    {if lo.pushed { "Envoyé au client ✓" } else { "Envoyer au client" }}
                </button>
                {restore_button}
            </div>
        </div>
    }
}

/// Les blocs de la colonne entrent l'un après l'autre, une fois par champion (`root.dataset.painted`).
fn enter(local: Local, body: &Element, champion: u32) {
    let model = local.loadout;
    if motion::reduced() || model.painted.get_value() == champion {
        return;
    }
    model.painted.set_value(champion);
    let body = body.clone();
    request_animation_frame(move || {
        let Ok(children) = body.query_selector_all(":scope > *") else {
            return;
        };
        let frames = json!([
            {"opacity": 0, "transform": "translateY(18px)"},
            {"opacity": 1, "transform": "none"},
        ])
        .to_string();
        for index in 0..children.length() {
            let Some(child) = children
                .item(index)
                .and_then(|node| node.dyn_into::<Element>().ok())
            else {
                continue;
            };
            let options = json!({
                "duration": LOADOUT_ENTER_MS,
                "delay": LOADOUT_ENTER_DELAY_MS + f64::from(index) * LOADOUT_ENTER_STEP_MS,
                "easing": motion::ease("entree"),
                "fill": "backwards",
            });
            motion::animate(&child, &frames, &options.to_string());
        }
    });
}

/// Le corps de la colonne, selon la copie de travail.
fn body(local: Local) -> impl IntoView {
    move || {
        let Some(lo) = local.loadout.lo.get() else {
            return view! {
                <div class="lo-empty">
                    "Survole ou verrouille un champion : sa page de runes apparaît ici."
                </div>
            }
            .into_any();
        };
        match &lo.status {
            Status::Loading => {
                view! { <div class="lo-empty">"Lecture du grimoire de runes…"</div> }.into_any()
            }
            Status::Unavailable(reason) => {
                view! { <div class="lo-empty">{reason.clone()}</div> }.into_any()
            }
            Status::Ready(ready) => {
                let node = NodeRef::<Div>::new();
                let champion = lo.champion;
                node.on_load(move |element| enter(local, &element, champion));
                let tree = local.loadout.tree.get();
                let card = tree
                    .as_deref()
                    .and_then(|tree| runes::page_card(tree, &ready.page, Some(local), None));
                view! {
                    <div class="lo-body" node_ref=node>
                        <button
                            type="button"
                            class="g-secondary lo-pages"
                            on:click=move |_| runes::open_pages(local)
                        >
                            "3 pages OneTricks ›"
                        </button>
                        {card}
                        {spells_block(local, ready, lo.picker)}
                        {items_block(ready)}
                        {footer(local, &lo, ready)}
                    </div>
                }
                .into_any()
            }
        }
    }
}

/// La colonne du loadout : son en-tête, son corps et le plan de jeu.
pub(super) fn column(local: Local, role: &str) -> impl IntoView + use<> {
    let node = super::view::fresh::<Aside>(local);
    let click = window_event_listener(leptos::ev::click, move |event| {
        if local.alive() {
            close_picker_on_outside_click(local, &event);
        }
    });
    on_cleanup(move || click.remove());
    let head = head(local, role);
    view! {
        <aside class="d-loadout" data-role=role.to_owned() node_ref=node>
            {head}
            {body(local)}
            <plan::Section local=local />
        </aside>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_source_de_la_page_est_dite_avant_et_apres_l_ecriture() {
        let page = RunePage {
            primary: 8000,
            sub: 8400,
            keystone: 8437,
            rows: vec![],
            subs: vec![],
            shards: vec![],
        };
        let base = |source: &str, origin: Option<&str>, games| PlanReady {
            available: true,
            source: source.to_owned(),
            origin: origin.map(str::to_owned),
            champion_id: 83,
            games,
            opponent: None,
            page: page.clone(),
            spells: vec![],
            items: vec![],
        };
        let text = |source, origin, games| source_text(&base(source, origin, games));
        assert_eq!(
            text("lolalytics", None, 2534),
            "LoLalytics · 2\u{202f}534 parties"
        );
        assert_eq!(text("onetricks", None, 500), "OneTricks · 500 parties");
        assert_eq!(text("client", None, 500), "Page du client");
        assert_eq!(
            text("client", Some("lolalytics"), 2534),
            "Page du client · LoLalytics"
        );
    }
}
