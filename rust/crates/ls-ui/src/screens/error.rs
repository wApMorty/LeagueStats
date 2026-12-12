//! Page d'erreur (`erreur.html`) : un titre, un détail, et un lien pour réessayer.

use leptos::prelude::*;
use leptos_router::hooks::use_location;

use crate::transition;

/// Erreur affichée à la place de l'écran demandé.
#[component]
pub(crate) fn ErrorPage(
    #[prop(into)] title: String,
    #[prop(into)] detail: String,
) -> impl IntoView {
    let path = use_location().pathname;
    view! {
        <main class="page">
            <h1>{title}</h1>
            <p>{detail}</p>
            <p>
                <a
                    href=move || path.get()
                    on:click=move |event| {
                        event.prevent_default();
                        transition::go(&path.get_untracked());
                    }
                >
                    "Réessayer"
                </a>
            </p>
        </main>
    }
}
