//! Écran Parties (`parties.html`) : les parties capturées, de la plus récente à la plus ancienne, chacune
//! avec son lien vers sa page. Mêmes éléments et mêmes classes que le gabarit Python.
//!
//! La page d'une partie et la revue du post-game sont dans [`detail`].

mod detail;
mod review;

use leptos::html::Main;
use leptos::prelude::*;
use ls_domain::view::{GameListRow, GamesView};

use super::{ErrorPage, replay};
use crate::{api, transition};

pub(super) use detail::{Game, Postgame};
pub(crate) use review::{REVIEW_PATH, RankFeed, opens_review};

/// Retard d'entrée d'une ligne par rang, et son plafond, en ms (comme le gabarit).
const ROW_STEP_MS: usize = 30;
const ROW_DELAY_MAX_MS: usize = 600;

/// Le texte de l'écran vide.
const EMPTY: &str = "Aucune partie capturée pour l'instant : le Live Coach capture chaque partie classée (solo/duo et flexible) au démarrage et à sa fin.";

/// Une ligne de la liste : la partie, son résultat, son KDA, sa durée, sa file, ses LP et son impact.
#[component]
fn Row(row: GameListRow, index: usize) -> impl IntoView {
    let result = if row.win { "win" } else { "loss" };
    let delay = (index * ROW_STEP_MS).min(ROW_DELAY_MAX_MS);
    let against = row
        .opponent
        .map(|opponent| format!(" contre {opponent}"))
        .unwrap_or_default();
    let role = row.role.unwrap_or_else(|| "Poste inconnu".to_owned());
    let (outcome, dash) = (if row.win { "Victoire" } else { "Défaite" }, "—");
    let when = format!("{} · {}", row.date, row.ago);
    let href = row.href;
    view! {
        <a
            class="game-row game-link"
            href=href.clone()
            on:click=transition::on_click(href)
            role="row"
            data-row="1"
            data-delay=delay.to_string()
        >
            <span class="game-who" role="cell">
                <span class=format!("portrait {result}")>
                    {row.portrait.map(|src| view! { <img src=api::image_url(&src) alt="" /> })}
                </span>
                <span>
                    <b>{row.champion}</b>
                    <i>{format!("{role}{against}")}</i>
                </span>
            </span>
            <span class=format!("game-result {result}") role="cell">
                {outcome}<i>{when}</i>
            </span>
            <span class="tab" role="cell">
                {row.kda}
            </span>
            <span class="tab" role="cell">
                {row.duration}
            </span>
            <span role="cell">{row.queue}</span>
            <span class="r tab" role="cell">
                {row.lp.unwrap_or_else(|| dash.to_owned())}
            </span>
            <span class="r tab" role="cell">
                {row.impact.unwrap_or_else(|| dash.to_owned())}
            </span>
        </a>
    }
}

/// La table des parties, avec son en-tête de colonnes.
fn table(rows: Vec<GameListRow>) -> impl IntoView {
    let rows = rows
        .into_iter()
        .enumerate()
        .map(|(index, row)| view! { <Row row=row index=index /> })
        .collect_view();
    view! {
        <div class="games" role="table" aria-label="Parties capturées">
            <div class="game-row game-head" role="row">
                <span role="columnheader">"Partie"</span>
                <span role="columnheader">"Résultat"</span>
                <span role="columnheader">"KDA"</span>
                <span role="columnheader">"Durée"</span>
                <span role="columnheader">"File"</span>
                <span class="r" role="columnheader">
                    "LP"
                </span>
                <span class="r" role="columnheader">
                    "Impact"
                </span>
            </div>
            {rows}
        </div>
    }
}

/// L'écran Parties.
#[component]
pub(crate) fn Games() -> impl IntoView {
    let feed = RwSignal::new(None::<GamesView>);
    let failure = RwSignal::new(None::<String>);
    let page = NodeRef::<Main>::new();
    Effect::new(move |_| {
        transition::track_revisits();
        leptos::task::spawn_local(async move {
            let reply = api::games_view().await;
            if feed.is_disposed() {
                return;
            }
            match reply {
                Ok(view) => {
                    if failure.with_untracked(Option::is_some) {
                        failure.set(None);
                    }
                    feed.set(Some(view));
                    // Le contenu arrive après la première image : il joue ses animations d'entrée.
                    replay(page);
                }
                Err(refusal) => failure.set(Some(refusal.message)),
            }
        });
    });

    move || match failure.get() {
        Some(detail) => view! { <ErrorPage title="Parties" detail=detail /> }.into_any(),
        None => view! {
            <main class="page page-coaching page-parties" node_ref=page>
                {move || {
                    feed.get()
                        .map(|view| {
                            let kicker = if view.summary.is_empty() {
                                "Coaching".to_owned()
                            } else {
                                format!("Coaching · {}", view.summary)
                            };
                            let body = if view.empty {
                                view! { <p class="empty">{EMPTY}</p> }.into_any()
                            } else {
                                table(view.rows).into_any()
                            };
                            view! {
                                <header class="page-head" data-rise="1">
                                    <div class="page-titles">
                                        <div class="kicker">{kicker}</div>
                                        <h1 data-spell="1">"Parties"</h1>
                                    </div>
                                </header>
                                {body}
                            }
                        })
                }}
            </main>
        }
        .into_any(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn la_scene_de_demo_donne_a_l_ecran_ce_qu_il_lit() {
        let scene: Value =
            serde_json::from_str(include_str!("../../../demo/parties.json")).unwrap();
        let view: GamesView =
            serde_json::from_value(scene["commands"]["games_view"].clone()).unwrap();
        assert!(!view.empty && !view.rows.is_empty());
        assert!(
            view.rows
                .iter()
                .all(|row| row.href.starts_with("/parties/"))
        );
    }
}
