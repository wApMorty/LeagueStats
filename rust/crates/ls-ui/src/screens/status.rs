//! Pastilles de la barre de titre : phase de jeu (`tb-phase`) et client `LoL` (`partials/client_state.html`).
//! Elles suivent les événements `phase` : plus de sonde du client toutes les quelques secondes.

use leptos::prelude::*;
use ls_domain::config::client::PHASE_LABELS;
use ls_domain::view::ClientStatus;

use crate::shell::Status;
use crate::transition;

/// Client supposé fermé, avant la première lecture.
pub(crate) fn closed() -> ClientStatus {
    let label = PHASE_LABELS.iter().find(|(kind, _)| *kind == "closed");
    ClientStatus {
        kind: "closed".to_owned(),
        label: label.map_or("closed", |(_, label)| label).to_owned(),
        open: false,
    }
}

/// Classe de la pastille : verte tant que le client répond.
fn tone(open: bool) -> &'static str {
    if open { "chip-ok" } else { "chip-closed" }
}

/// Phase de jeu ; ouvre l'écran « En partie ».
#[component]
pub(crate) fn PhasePill() -> impl IntoView {
    let status = expect_context::<Status>().0;
    view! {
        <a
            class=move || format!("chip tb-pill {}", tone(status.read().kind != "closed"))
            id="tb-phase"
            href="/en-partie"
            title="Phase de jeu du client LoL : ouvrir l'écran En partie"
            on:click=transition::on_click("/en-partie".to_owned())
        >
            <span class="dot"></span>
            <span id="tb-phase-text">{move || status.read().label.clone()}</span>
        </a>
    }
}

/// Le client `LoL` répond-il ?
#[component]
pub(crate) fn ClientChip() -> impl IntoView {
    let status = expect_context::<Status>().0;
    view! {
        <span
            id="client-state"
            class=move || format!("chip {}", tone(status.read().open))
            role="status"
        >
            <span class="dot"></span>
            {move || if status.read().open { "Client LoL connecté" } else { "Client LoL fermé" }}
        </span>
    }
}
