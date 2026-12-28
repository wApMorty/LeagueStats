//! Coque du client (`base.html`, `shell.js`) : barre de titre, boutons de la fenêtre, poignées de
//! redimensionnement, réglage Motion appliqué à la page, braises, animations d'entrée de chaque page.

use leptos::ev::{self, MouseEvent};
use leptos::html::Dialog;
use leptos::leptos_dom::helpers::{request_animation_frame, window_event_listener};
use leptos::prelude::*;
use leptos_router::hooks::use_location;
use ls_domain::config::client::{EMBER_RATE, THEME_KEY};
use ls_domain::view::{ClientStatus, Refusal};
use wasm_bindgen::JsCast as _;
use wasm_bindgen::prelude::Closure;

use crate::nav::{self, Nav};
use crate::screens::{CenterPill, ClientChip, Found, PhasePill, QueueChips, ScrapeFeed, Screens};
use crate::{api, motion, theme_logic, transition};

/// Les huit bords et coins redimensionnables, dans l'ordre du gabarit.
const EDGES: [&str; 8] = ["n", "s", "e", "w", "ne", "nw", "se", "sw"];

/// Réglage Motion de la page (`systeme`, `complet`, `reduit`).
#[derive(Clone, Copy)]
pub(crate) struct MotionMode(pub(crate) RwSignal<String>);

/// Thème de la page (`THEMES`).
#[derive(Clone, Copy)]
pub(crate) struct ThemeMode(pub(crate) RwSignal<String>);

/// Le thème que la page porte à son ouverture, posé par `theme.js`.
pub(crate) fn page_theme() -> &'static str {
    let theme = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.document_element())
        .and_then(|root| root.get_attribute("data-theme"));
    theme_logic::known(theme.as_deref().unwrap_or_default())
}

/// Le thème s'applique sans recharger, et se garde pour le prochain affichage.
fn apply_theme(theme: &str, changed: bool) {
    let Some(window) = web_sys::window() else {
        return;
    };
    if let Some(root) = window
        .document()
        .and_then(|document| document.document_element())
    {
        let _ = root.set_attribute("data-theme", theme);
    }
    // Seul un choix s'enregistre : sans lui, l'application suit son défaut.
    if changed {
        let stored = window
            .local_storage()
            .ok()
            .flatten()
            .map(|storage| storage.set_item(THEME_KEY, theme));
        if !matches!(stored, Some(Ok(()))) {
            leptos::logging::error!("Thème non enregistré");
        }
    }
    motion::repaint();
}

/// Phase de jeu et état du client `LoL`, tenus à jour par les événements.
#[derive(Clone, Copy)]
pub(crate) struct Status(pub(crate) RwSignal<ClientStatus>);

/// Un geste de fenêtre : un refus s'écrit dans la console de la page, sans autre effet.
fn gesture(call: impl Future<Output = Result<(), Refusal>> + 'static) {
    leptos::task::spawn_local(async move {
        if let Err(refusal) = call.await {
            leptos::logging::error!("{}", refusal.message);
        }
    });
}

/// Braises et animations sans fin : coupées en mode Réduit, et sans focus (en pleine partie, le client
/// ne dépense rien pour une fenêtre qu'on ne regarde pas).
pub(crate) fn sync_embers() {
    let idle = web_sys::window()
        .and_then(|window| window.document())
        .is_some_and(|document| !document.has_focus().unwrap_or(true));
    motion::embers(if motion::reduced() || idle {
        0.0
    } else {
        EMBER_RATE
    });
    motion::idle(idle);
}

/// La page vient de changer : elle joue ses animations d'entrée (comme `shell.js`).
fn page_loaded() {
    let view = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("view"));
    if let Some(view) = view {
        motion::intro(&view);
        motion::ambient(&view);
    }
}

/// Retire `no-chrome` : la fenêtre n'a pas de cadre du système, la page dessine le sien. Dans un
/// navigateur (captures, `demo`), le cadre reste masqué.
fn show_chrome() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let in_app = js_sys::Reflect::has(&window, &"__TAURI__".into()).unwrap_or(false);
    let root = window
        .document()
        .and_then(|document| document.document_element());
    if let (true, Some(root)) = (in_app, root) {
        let _ = root.class_list().remove_1("no-chrome");
    }
}

/// Appui dans la barre de titre : déplacement natif, ou « Agrandir » au double clic (la boucle de
/// déplacement avale le relâché : le double clic se lit au second appui).
fn drag_or_maximize(event: &MouseEvent) {
    if event.button() != 0 {
        return;
    }
    if event.detail() == 2 {
        gesture(api::toggle_maximize());
    } else {
        gesture(api::start_dragging());
    }
}

/// La barre de titre, et la confirmation de fermeture pendant une mise à jour des données.
#[component]
fn Titlebar() -> impl IntoView {
    let scrape = expect_context::<ScrapeFeed>().0;
    let confirm = NodeRef::<Dialog>::new();
    // Une mise à jour en cours : fermer l'arrête (la base reste inchangée), donc on demande d'abord.
    let close = move |_| {
        let running = scrape.with_untracked(|view| view.as_ref().is_some_and(|view| view.running));
        match confirm.get_untracked() {
            Some(dialog) if running => {
                if dialog.show_modal().is_err() {
                    gesture(api::close());
                }
            }
            _ => gesture(api::close()),
        }
    };
    view! {
        <header class="titlebar">
            <div class="titlebar-drag" id="titlebar-drag" on:mousedown=|event| drag_or_maximize(&event)>
                <span class="brand">
                    <svg viewBox="-9 -9 18 18" aria-hidden="true">
                        <circle r="8" />
                        <path d="M0,-7 L4.11,5.66 L-6.66,-2.16 L6.66,-2.16 L-4.11,5.66 Z" />
                    </svg>
                    "LeagueStats"
                </span>
            </div>
            <CenterPill />
            <PhasePill />
            <QueueChips />
            <ClientChip />
            <div class="titlebar-buttons">
                <button
                    class="tb-btn"
                    id="tb-min"
                    type="button"
                    title="Réduire"
                    aria-label="Réduire"
                    on:click=|_| gesture(api::minimize())
                >
                    <svg viewBox="0 0 12 12" aria-hidden="true">
                        <path d="M2 6h8" />
                    </svg>
                </button>
                <button
                    class="tb-btn"
                    id="tb-max"
                    type="button"
                    title="Agrandir"
                    aria-label="Agrandir"
                    on:click=|_| gesture(api::toggle_maximize())
                >
                    <svg viewBox="0 0 12 12" aria-hidden="true">
                        <rect x="2.5" y="2.5" width="7" height="7" />
                    </svg>
                </button>
                <button
                    class="tb-btn tb-close"
                    id="tb-close"
                    type="button"
                    title="Fermer"
                    aria-label="Fermer"
                    on:click=close
                >
                    <svg viewBox="0 0 12 12" aria-hidden="true">
                        <path d="M2.5 2.5l7 7M9.5 2.5l-7 7" />
                    </svg>
                </button>
            </div>
        </header>
        <dialog
            id="close-confirm"
            node_ref=confirm
            style="background: var(--surface-pop); color: var(--ink); border: 1px solid var(--rule); border-radius: var(--r-card); padding: 18px 24px;"
        >
            <p>
                <b>"Mise à jour en cours"</b>
            </p>
            <p>"Fermer arrête la mise à jour, la base reste inchangée."</p>
            <form method="dialog">
                <button type="submit" class="btn-ghost">
                    "Annuler"
                </button>
                " "
                <button type="button" class="btn-primary" on:click=|_| gesture(api::close())>
                    "Fermer"
                </button>
            </form>
        </dialog>
    }
}

/// Le système tient le bord opposé fixe et gère le glissement, y compris hors de la fenêtre.
#[component]
fn ResizeHandles() -> impl IntoView {
    EDGES
        .map(|edge| {
            view! {
                <div
                    class="resize-handle"
                    data-edge=edge
                    on:mousedown=move |event| {
                        if event.button() == 0 {
                            gesture(api::start_resize_dragging(edge));
                        }
                    }
                ></div>
            }
        })
        .into_iter()
        .collect_view()
}

/// Barre de titre, navigation, écran courant. À monter sous le `Router`.
#[component]
pub fn Shell() -> impl IntoView {
    transition::install();
    show_chrome();
    let motion_mode = expect_context::<MotionMode>().0;
    let path = use_location().pathname;

    // Le réglage Motion s'applique tout de suite à la page, avant même d'être enregistré.
    Effect::new(move |_| {
        let mode = motion_mode.get();
        if let Some(root) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.document_element())
        {
            let _ = root.set_attribute("data-motion", &mode);
        }
        sync_embers();
    });

    let theme_mode = expect_context::<ThemeMode>().0;
    Effect::new(move |previous: Option<()>| {
        apply_theme(&theme_mode.get(), previous.is_some());
    });

    // Chaque page, une fois en place, joue ses animations d'entrée.
    Effect::new(move |_| {
        path.track();
        request_animation_frame(page_loaded);
    });

    // Une seule écoute pour toute la vie de la page, que le routeur ne démonte pas.
    window_event_listener(ev::focus, |_| sync_embers());
    window_event_listener(ev::blur, |_| sync_embers());
    let on_change = Closure::<dyn Fn()>::new(sync_embers).into_js_value();
    let reduce = web_sys::window().and_then(|window| {
        window
            .match_media("(prefers-reduced-motion: reduce)")
            .ok()
            .flatten()
    });
    if let Some(reduce) = reduce {
        let _ = reduce.add_event_listener_with_callback("change", on_change.unchecked_ref());
    }

    view! {
        <Titlebar />
        <div id="view" class="view">
            <Show when=move || nav::visible(&path.get())>
                <Nav />
            </Show>
            <Screens />
        </div>
        <ResizeHandles />
        <Found />
    }
}
