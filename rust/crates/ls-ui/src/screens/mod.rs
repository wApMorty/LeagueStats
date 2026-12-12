//! Les écrans, par route. Ceux de la phase 6b n'ont pas de route : leur entrée de navigation est grisée.

mod error;
mod status;

use leptos::prelude::*;
use leptos_router::components::{Route, Routes};
use leptos_router::path;

pub(crate) use status::{ClientChip, PhasePill, closed};

use error::ErrorPage;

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
            <Route path=path!("/") view=|| view! { <Pending title="Accueil" /> } />
            <Route path=path!("/draft") view=|| view! { <Pending title="Draft" /> } />
            <Route path=path!("/en-partie") view=|| view! { <Pending title="En partie" /> } />
        </Routes>
    }
}
