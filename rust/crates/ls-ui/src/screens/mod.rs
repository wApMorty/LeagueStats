//! Les écrans, par route. Ceux de la phase 6b n'ont pas de route : leur entrée de navigation est grisée.

mod draft;
mod error;
mod home;
mod status;

use leptos::html::ElementType;
use leptos::leptos_dom::helpers::request_animation_frame;
use leptos::prelude::*;
use leptos_router::components::{Route, Routes};
use leptos_router::path;
use wasm_bindgen::JsCast;
use web_sys::Element;

pub(crate) use draft::DraftFeed;
pub(crate) use status::{ClientChip, PhasePill, closed};

use draft::Draft;
use error::ErrorPage;
use home::Home;

use crate::motion;

/// Joue, à l'image suivante, les animations d'entrée et sans fin d'un fragment qui vient d'arriver
/// (`htmx:load` de `shell.js`) ; sans effet si l'écran a été quitté entre-temps.
fn replay<E>(node: NodeRef<E>)
where
    E: ElementType + 'static,
    E::Output: JsCast + Clone + 'static,
{
    request_animation_frame(move || {
        if let Some(element) = node.try_get_untracked().flatten() {
            let element: &Element = element.unchecked_ref();
            motion::intro(element);
            motion::ambient(element);
        }
    });
}

/// Écran en attente de sa tâche : l'en-tête de la page, rien dessous.
#[component]
fn Pending(title: &'static str) -> impl IntoView {
    view! {
        <main class="page page-client">
            <header class="page-head" data-rise="1">
                <div class="page-titles">
                    <div class="kicker">"LeagueStats"</div>
                    <h1 data-spell="1">{title}</h1>
                </div>
            </header>
        </main>
    }
}

/// L'écran de la route courante.
#[component]
pub(crate) fn Screens() -> impl IntoView {
    view! {
        <Routes fallback=|| {
            view! {
                <ErrorPage
                    title="Page introuvable"
                    detail="Cet écran n'existe pas dans le client."
                />
            }
        }>
            <Route path=path!("/") view=Home />
            <Route path=path!("/draft") view=Draft />
            <Route path=path!("/en-partie") view=|| view! { <Pending title="En partie" /> } />
        </Routes>
    }
}
