//! Racine de l'application.

use leptos::prelude::*;

use crate::api;

/// L'application entière.
#[component]
pub fn App() -> impl IntoView {
    let status = LocalResource::new(api::client_status);
    view! {
        <main class="page">
            {move || {
                status
                    .get()
                    .map(|read| match read {
                        Ok(status) => status.label,
                        Err(refusal) => refusal.message,
                    })
            }}
        </main>
    }
}
