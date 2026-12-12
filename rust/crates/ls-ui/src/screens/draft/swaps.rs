//! Les échanges de la draft (`data-swap` de `draft.js`) : les boutons de la légende d'un joueur, et le
//! bandeau des demandes reçues. L'identifiant de l'échange vient de la session du client `LoL`, jamais
//! de l'écran : celui-ci n'envoie que la sorte, l'action et la cellule de l'autre joueur.

use leptos::html::Div;
use leptos::prelude::*;
use ls_domain::view::{SwapButton, SwapRequest};

use super::view::{block, field, fresh};
use super::{Local, actions};
use crate::api;

/// Envoie l'échange ; un refus s'affiche en bandeau.
fn run(local: Local, kind: String, action: String, cell: Option<i64>) {
    let Some(cell) = cell else {
        return;
    };
    leptos::task::spawn_local(async move {
        if let Err(refusal) = api::draft_swap(&kind, &action, cell).await {
            actions::toast(local, refusal.message);
        }
    });
}

/// Les boutons de la légende d'un joueur.
pub(super) fn buttons(
    local: Local,
    cell: Option<i64>,
    swaps: &[SwapButton],
) -> impl IntoView + use<> {
    let buttons = swaps
        .iter()
        .map(|swap| {
            let class = format!(
                "d-swap d-swap-{}{}",
                swap.state,
                if swap.advised { " d-swap-advised" } else { "" }
            );
            let data = format!(
                "{}:{}:{}",
                swap.kind,
                swap.action,
                cell.map_or_else(|| "None".to_owned(), |cell| cell.to_string())
            );
            let (kind, action) = (swap.kind.clone(), swap.action.clone());
            view! {
                <button
                    type="button"
                    class=class
                    data-swap=data
                    title=swap.title.clone()
                    on:click=move |_| run(local, kind.clone(), action.clone(), cell)
                >
                    {swap.label.clone()}
                </button>
            }
        })
        .collect_view();
    view! { <div class="d-swaps">{buttons}</div> }
}

/// Une ligne du bandeau : la phrase, « Accepter » et « Refuser ».
fn request(local: Local, request: &SwapRequest) -> impl IntoView + use<> {
    let gain = request.gain.as_ref().map(|gain| {
        view! {
            " "
            <i class="muted">{format!("· {gain}")}</i>
        }
    });
    let (kind, cell) = (request.kind.clone(), request.cell_id);
    let (accept_kind, decline_kind) = (kind.clone(), kind.clone());
    let data = |action: &str| {
        format!(
            "{}:{action}:{}",
            request.kind,
            cell.map_or_else(|| "None".to_owned(), |cell| cell.to_string())
        )
    };
    view! {
        <div class="d-swap-request">
            <span>{request.text.clone()} {gain}</span>
            <button
                type="button"
                class="d-swap d-swap-accept"
                data-swap=data("accept")
                on:click=move |_| run(local, accept_kind.clone(), "accept".to_owned(), cell)
            >
                "Accepter"
            </button>
            <button
                type="button"
                class="d-swap d-swap-decline"
                data-swap=data("decline")
                on:click=move |_| run(local, decline_kind.clone(), "decline".to_owned(), cell)
            >
                "Refuser"
            </button>
        </div>
    }
}

/// Le bandeau des demandes d'échange reçues, entre le sceau allié et la jauge.
pub(super) fn banner(local: Local) -> impl IntoView {
    let requests = field(local, |stage| stage.swap_requests.clone());
    block(requests, move |requests: Vec<SwapRequest>| {
        (!requests.is_empty()).then(|| {
            let node = fresh::<Div>(local);
            let rows = requests
                .iter()
                .map(|item| request(local, item))
                .collect_view();
            view! {
                <div class="d-swap-banner" role="alert" node_ref=node>
                    {rows}
                </div>
            }
        })
    })
}
