//! Écran Rang (`rang.html`) : la courbe de LP de chaque file, les variations par partie et une carte par file.
//! Mêmes éléments, classes et attributs `data-*` que le gabarit Python.

use crate::theme_logic::themed;
use leptos::html::Main;
use leptos::prelude::*;
use ls_domain::view::{QueueCard, RankView};

use super::{ErrorPage, replay};
use crate::{api, transition};

/// Retard d'entrée de la première carte, et le pas entre deux cartes, en ms (comme le gabarit).
const CARD_DELAY_MS: usize = 200;
const CARD_STEP_MS: usize = 120;
/// Retard du tracé du losange sur celui du cercle, en ms.
const DIAMOND_LAG_MS: usize = 300;

const EMPTY: &str = "Aucune photo de rang pour l'instant : le Live Coach en prend une à son démarrage et une après chaque partie classée.";
const NO_CURVE: &str =
    "Pas assez de photos pour tracer une courbe : il en faut au moins 2 par file.";
const NO_BARS: &str =
    "Aucune variation de LP enregistrée : elle n'est lisible qu'après une partie classée.";
const SCALE_NOTE: &str = "Échelle continue : 100 LP par division, 400 par palier. Une photo par fin de partie classée ; sous deux photos, une file n'a pas de courbe.";

/// Un SVG posé tel quel ; `display: contents` : l'enveloppe n'a pas de boîte.
fn svg(markup: &str) -> impl IntoView + use<> {
    view! { <div style="display: contents" inner_html=themed(markup)></div> }
}

/// La carte d'une file : son rang, ses victoires et défaites, sa variation.
#[component]
fn Card(card: QueueCard, index: usize) -> impl IntoView {
    let delay = CARD_DELAY_MS + index * CARD_STEP_MS;
    let body = if card.empty {
        view! { <p class="muted">"Pas encore de photo de rang dans cette file."</p> }.into_any()
    } else {
        let stats = card.stats.filter(|stats| !stats.is_empty()).map(|stats| {
            let cells = stats
                .into_iter()
                .map(|(value, label)| view! { <div><b>{value}</b><span>{label}</span></div> })
                .collect_view();
            view! { <div class="queue-stats">{cells}</div> }
        });
        let lp = card.lp.unwrap_or_default();
        let curve = if card.curve {
            ""
        } else {
            " · pas assez de photos pour une courbe"
        };
        let note = format!("{}{curve}", card.note.unwrap_or_default());
        view! {
            <div class="queue-rank">
                <svg viewBox="-30 -30 60 60" aria-hidden="true">
                    <circle data-trace="1200" data-delay=delay.to_string() r="27" />
                    <path
                        data-trace="1400"
                        data-delay=(delay + DIAMOND_LAG_MS).to_string()
                        d="M0,-20 L17,0 L0,20 L-17,0 Z"
                    />
                    <circle class="queue-core" r="4" />
                </svg>
                <div>
                    <span class="queue-tier">{card.tier.unwrap_or_default()}</span>
                    <span class="queue-lp">
                        <span data-count=lp.to_string() data-delay=delay.to_string()>
                            {lp}
                        </span>
                        " LP"
                    </span>
                </div>
            </div>
            {stats}
            <div class="queue-note">{note}</div>
        }
        .into_any()
    };
    view! {
        <article
            class="queue-card"
            data-rise="1"
            data-tilt="1"
            data-delay=delay.to_string()
            style=format!("--hue: {}", card.hue)
        >
            <svg
                class="queue-orbit"
                data-spin=card.spin.to_string()
                viewBox="-60 -60 120 120"
                aria-hidden="true"
            >
                <circle r="56" />
                <path d="M0,-56 L32.9,45.3 L-53.3,-17.3 L53.3,-17.3 L-32.9,45.3 Z" />
            </svg>
            <div class="queue-name">{card.name}</div>
            {body}
        </article>
    }
}

/// L'en-tête : le titre et la légende des files.
fn head(view: &RankView) -> impl IntoView + use<> {
    let legend = view
        .cards
        .iter()
        .map(|card| {
            // Les mêmes couleurs que la courbe.
            let gradient = themed(&format!(
                "background: linear-gradient(90deg, {})",
                card.stops.join(", ")
            ));
            view! {
                <span>
                    <i class="legend-line" style=gradient></i>
                    {card.name.clone()}
                </span>
            }
        })
        .collect_view();
    view! {
        <header class="page-head" data-rise="1">
            <div class="page-titles">
                <div class="kicker">{format!("Coaching · {}", view.kicker)}</div>
                <h1 data-spell="1">"Rang"</h1>
            </div>
            <div class="legend">{legend}</div>
        </header>
    }
}

/// Les deux panneaux : la courbe, puis les variations de LP par partie.
fn main_column(chart: Option<String>, bars: Option<ls_domain::view::RankBars>) -> impl IntoView {
    let chart = match chart {
        Some(markup) => svg(&markup).into_any(),
        None => view! { <p class="empty">{NO_CURVE}</p> }.into_any(),
    };
    let bars = match bars {
        Some(bars) => view! {
            <div class="panel-head">
                <h2>{bars.title}</h2>
                <span class="muted">{bars.mean}</span>
            </div>
            {svg(&bars.svg)}
        }
        .into_any(),
        None => view! {
            <div class="panel-head">
                <h2>"LP par partie"</h2>
            </div>
            <p class="empty">{NO_BARS}</p>
        }
        .into_any(),
    };
    view! {
        <div class="main">
            <section class="panel panel-chart" data-fade="1" data-delay="100">
                {chart}
            </section>
            <section class="panel panel-bars" data-rise="1" data-delay="600">
                {bars}
            </section>
        </div>
    }
}

/// La page : l'en-tête, puis soit l'invite d'attendre une photo, soit les deux colonnes.
fn content(view: RankView) -> impl IntoView {
    let header = head(&view);
    let body = if view.empty {
        view! { <p class="empty">{EMPTY}</p> }.into_any()
    } else {
        let cards = view
            .cards
            .into_iter()
            .enumerate()
            .map(|(index, card)| view! { <Card card=card index=index /> })
            .collect_view();
        view! {
            <div class="cols">
                {main_column(view.chart, view.bars)} <aside class="side">
                    {cards} <p class="fine" data-rise="1" data-delay="500">
                        {SCALE_NOTE}
                    </p>
                </aside>
            </div>
        }
        .into_any()
    };
    view! {
        {header}
        {body}
    }
}

/// L'écran Rang.
#[component]
pub(crate) fn Rank() -> impl IntoView {
    let feed = RwSignal::new(None::<RankView>);
    let failure = RwSignal::new(None::<String>);
    let page = NodeRef::<Main>::new();
    Effect::new(move |_| {
        transition::track_revisits();
        leptos::task::spawn_local(async move {
            let reply = api::rank_view().await;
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
        Some(detail) => view! { <ErrorPage title="Rang" detail=detail /> }.into_any(),
        None => view! {
            <main class="page page-coaching page-rang" node_ref=page>
                {move || feed.get().map(content)}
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
        let scene: Value = serde_json::from_str(include_str!("../../demo/rang.json")).unwrap();
        let view: RankView =
            serde_json::from_value(scene["commands"]["rank_view"].clone()).unwrap();
        assert!(!view.empty && view.chart.is_some() && view.bars.is_some());
        assert!(
            view.cards
                .iter()
                .any(|card| card.curve && card.stats.is_some())
        );
    }
}
