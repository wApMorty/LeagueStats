//! Écrans du groupe Client : Profil, Historique, Collection, Lobby et Social (`profil.html`, `historique.html`,
//! `historique_partie.html`, `collection.html`, `lobby.html`, `social.html`). Ils lisent le client `LoL` : fermé ou muet,
//! ils disent pourquoi (`partials/lcu_state.html`) au lieu de leur contenu. Mêmes éléments et mêmes classes
//! que les gabarits Python.

mod collection;
mod history;
mod lobby;
mod profile;
mod social;

use std::future::Future;

use leptos::html::Main;
use leptos::prelude::*;
use ls_domain::view::{LcuState, Refusal, Screen};

pub(super) use collection::Collection;
pub(super) use history::{History, HistoryGame};
pub(super) use lobby::Lobby;
pub(super) use profile::Profile;
pub(super) use social::Social;

use super::{ErrorPage, replay};
use crate::transition;

const CLOSED: &str = "Client LoL fermé : cet écran lit ses données dans le client. Ouvre-le, la page se remplira à la prochaine actualisation.";
const UNAVAILABLE: &str = "Le client LoL ne répond pas à cette lecture (un patch a pu changer ses réponses). Réessaie dans un instant.";

/// Pourquoi l'écran n'a rien à montrer (`lcu.message`).
fn message(state: LcuState) -> impl IntoView {
    match state {
        LcuState::Closed => view! {
            <p class="empty lcu-closed" role="status">
                {CLOSED}
            </p>
        }
        .into_any(),
        LcuState::Unavailable => view! {
            <p class="empty lcu-unavailable" role="status">
                {UNAVAILABLE}
            </p>
        }
        .into_any(),
    }
}

/// L'en-tête d'un écran : surtitre, titre, et ce qui vient à droite (onglets, bouton).
fn head(kicker: impl IntoView, title: String, extra: impl IntoView) -> impl IntoView {
    view! {
        <header class="page-head" data-rise="1">
            <div class="page-titles">
                <div class="kicker">{kicker}</div>
                <h1 data-spell="1">{title}</h1>
            </div>
            {extra}
        </header>
    }
}

/// Le surtitre « Client », suivi de `detail` quand il y en a un.
fn kicker(detail: Option<String>) -> String {
    match detail.filter(|detail| !detail.is_empty()) {
        Some(detail) => format!("Client · {detail}"),
        None => "Client".to_owned(),
    }
}

/// Le squelette d'un écran du client : relit l'écran à chaque adresse (`args` lit l'adresse, `fetch` la
/// commande), ignore une réponse arrivée après une autre adresse, et dessine `body`.
pub(super) fn screen<A, T, Fut>(
    title: &'static str,
    class: &'static str,
    args: impl Fn() -> A + 'static,
    fetch: impl Fn(A) -> Fut + 'static,
    body: fn(Screen<T>) -> AnyView,
) -> impl IntoView
where
    A: 'static,
    T: Clone + Send + Sync + 'static,
    Fut: Future<Output = Result<Screen<T>, Refusal>> + 'static,
{
    let feed = RwSignal::new(None::<Screen<T>>);
    let failure = RwSignal::new(None::<String>);
    let page = NodeRef::<Main>::new();
    let asked = StoredValue::new(0_u32);
    Effect::new(move |_| {
        transition::track_revisits();
        let wanted = args();
        let ticket = asked.get_value() + 1;
        asked.set_value(ticket);
        let reply = fetch(wanted);
        leptos::task::spawn_local(async move {
            let reply = reply.await;
            if feed.is_disposed() || asked.try_get_value() != Some(ticket) {
                return;
            }
            match reply {
                Ok(read) => {
                    if failure.with_untracked(Option::is_some) {
                        failure.set(None);
                    }
                    feed.set(Some(read));
                    // Le contenu arrive après la première image : il joue ses animations d'entrée.
                    replay(page);
                }
                Err(refusal) => failure.set(Some(refusal.message)),
            }
        });
    });

    move || match failure.get() {
        Some(detail) => view! { <ErrorPage title=title detail=detail /> }.into_any(),
        None => view! {
            <main class=class node_ref=page>
                {move || feed.get().map(body)}
            </main>
        }
        .into_any(),
    }
}
