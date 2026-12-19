//! Les écrans, par route, et les éléments de la coque qui vivent hors du routeur (file, partie trouvée).
//! Ceux de la phase 6b n'ont pas tous leur route : leur entrée de navigation est alors grisée.

mod calibration;
mod client;
mod data;
mod draft;
mod error;
mod found;
mod games;
mod home;
mod ingame;
mod meta;
mod motion_bench;
mod overlay;
mod plans;
mod pool;
mod progression;
mod queue;
mod rank;
mod status;
mod strategies;

use leptos::html::ElementType;
use leptos::leptos_dom::helpers::request_animation_frame;
use leptos::prelude::*;
use leptos_router::components::{Route, Routes};
use leptos_router::path;
use wasm_bindgen::JsCast;
use web_sys::Element;

pub(crate) use data::ScrapeFeed;
pub(crate) use draft::{AlertFeed, AutoOpened, DraftFeed};
pub(crate) use found::{CenterPill, ChampSelect, Found};
pub(crate) use games::{REVIEW_PATH, RankFeed, opens_review};
pub(crate) use ingame::IngameFeed;
pub(crate) use overlay::Overlay;
pub(crate) use queue::QueueChips;
pub(crate) use status::{ClientChip, PhasePill, closed};

use calibration::Calibration;
use client::{Collection, History, HistoryGame, Lobby, Profile, Social};
use data::Data;
use draft::Draft;
use error::ErrorPage;
use games::{Game, Games, Postgame};
use home::Home;
use ingame::InGame;
use meta::{Meta, MetaRedirect};
use motion_bench::MotionBench;
use plans::Plans;
use pool::Pool;
use progression::Progression;
use rank::Rank;
use strategies::Strategies;

use crate::{coaching_motion, motion};

/// Joue, à l'image suivante, les animations d'entrée et sans fin d'un fragment qui vient d'arriver
/// (comme `shell.js`) ; sans effet si l'écran a été quitté entre-temps.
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
            coaching_motion::play(element);
            coaching_motion::stage(element);
        }
    });
}

/// L'adresse de la ressource du client `LoL` qui vient de changer, tenue par la racine : la file de la
/// barre de titre et la partie trouvée la lisent, elles ne s'abonnent pas elles-mêmes.
#[derive(Clone, Copy)]
pub(crate) struct LcuFeed(pub(crate) RwSignal<String>);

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
            <Route path=path!("/rang") view=Rank />
            <Route path=path!("/progression") view=Progression />
            <Route path=path!("/calibration") view=Calibration />
            <Route path=path!("/draft") view=Draft />
            <Route path=path!("/donnees") view=Data />
            <Route path=path!("/pool") view=Pool />
            <Route path=path!("/meta") view=Meta />
            <Route path=path!("/blindabilite") view=MetaRedirect />
            <Route path=path!("/pool/suggestions") view=MetaRedirect />
            <Route path=path!("/plans") view=Plans />
            <Route path=path!("/strategies") view=Strategies />
            <Route path=path!("/parties") view=Games />
            <Route path=path!("/parties/:id") view=Game />
            <Route path=path!("/postgame") view=Postgame />
            <Route path=path!("/en-partie") view=InGame />
            <Route path=path!("/profil") view=Profile />
            <Route path=path!("/historique") view=History />
            <Route path=path!("/historique/:id") view=HistoryGame />
            <Route path=path!("/collection") view=Collection />
            <Route path=path!("/social") view=Social />
            <Route path=path!("/lobby") view=Lobby />
            <Route path=path!("/_motion") view=MotionBench />
        </Routes>
    }
}
