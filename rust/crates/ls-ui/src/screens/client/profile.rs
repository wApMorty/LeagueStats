//! Écran Profil (`profil.html`) : l'invocateur, ses défis, ses rangs et sa régalia.

use leptos::prelude::*;
use ls_domain::view::{Challenges, ProfileQueue, ProfileView, Screen};

use super::{head, kicker, message, screen};
use crate::{api, transition};

/// Retard d'entrée de la première carte de file, et le pas entre deux cartes, en ms (comme le gabarit).
const CARD_DELAY_MS: usize = 200;
const CARD_STEP_MS: usize = 120;
const NO_CHALLENGES: &str = "Défis indisponibles pour l'instant.";
const NO_QUEUES: &str = "Rangs indisponibles pour l'instant.";
const LP_NOTE: &str = " (le Live Coach prend une photo après chaque partie classée).";

/// Une jauge de progression (`.bar`).
fn bar(percent: i64, label: String) -> impl IntoView {
    view! {
        <div
            class="bar"
            role="progressbar"
            aria-valuenow=percent.to_string()
            aria-valuemin="0"
            aria-valuemax="100"
            aria-label=label
        >
            <i style=format!("width: {percent}%")></i>
        </div>
    }
}

/// Le panneau des défis.
fn challenges(challenges: Option<Challenges>) -> impl IntoView {
    let (title, body) = match challenges {
        None => (
            None,
            view! { <p class="empty">{NO_CHALLENGES}</p> }.into_any(),
        ),
        Some(c) => {
            let categories = c
                .categories
                .into_iter()
                .map(|cat| {
                    view! {
                        <div class="cat">
                            <span class="cat-name">{cat.name.clone()} <i>{cat.level}</i></span>
                            {bar(cat.percent, cat.name)}
                            <span class="tab muted">{format!("{} / {}", cat.current, cat.max)}</span>
                        </div>
                    }
                })
                .collect_view();
            let top = (!c.top.is_empty()).then(|| {
                let cards = c
                    .top
                    .into_iter()
                    .map(|t| {
                        let value = match t.next {
                            Some(next) => format!("{} / {next}", t.value),
                            None => t.value,
                        };
                        view! {
                            <article class="top-challenge">
                                <div class="queue-name">{t.level}</div>
                                <b>{t.name}</b>
                                <p class="fine">{t.text}</p>
                                <span class="tab">
                                    {format!("{value} · top {} %", t.percentile)}
                                </span>
                            </article>
                        }
                    })
                    .collect_view();
                view! { <div class="tops-3">{cards}</div> }
            });
            let body = view! {
                <div class="kv-row">
                    <div>
                        <b>{c.level}</b>
                        <span>"niveau global"</span>
                    </div>
                    <div>
                        <b>{c.score}</b>
                        <span>"points"</span>
                    </div>
                    <div>
                        <b>{format!("{} %", c.percentile)}</b>
                        <span>"meilleurs joueurs"</span>
                    </div>
                    <div>
                        <b>{c.missing}</b>
                        <span>"points avant le palier suivant"</span>
                    </div>
                </div>
                <div class="cats">{categories}</div>
                {top}
            }
            .into_any();
            (Some(c.title), body)
        }
    };
    view! {
        <section class="panel" data-rise="1" data-delay="250">
            <div class="panel-head">
                <h2>"Défis"</h2>
                {title.map(|title| view! { <span class="muted">{title}</span> })}
            </div>
            {body}
        </section>
    }
}

/// La carte d'une file classée.
fn queue_card(card: ProfileQueue, index: usize) -> impl IntoView {
    let delay = (CARD_DELAY_MS + index * CARD_STEP_MS).to_string();
    let body = if card.empty {
        view! { <p class="muted">{card.note}</p> }.into_any()
    } else {
        let lp = card.lp.unwrap_or_default();
        let stats = card
            .stats
            .unwrap_or_default()
            .into_iter()
            .map(|(value, label)| view! { <div><b>{value}</b><span>{label}</span></div> })
            .collect_view();
        view! {
            <div class="queue-rank">
                <svg viewBox="-30 -30 60 60" aria-hidden="true">
                    <circle data-trace="1200" r="27" />
                    <path data-trace="1400" d="M0,-20 L17,0 L0,20 L-17,0 Z" />
                    <circle class="queue-core" r="4" />
                </svg>
                <div>
                    <span class="queue-tier">{card.tier.unwrap_or_default()}</span>
                    <span class="queue-lp">
                        <span data-count=lp.to_string()>{lp}</span>
                        " LP"
                    </span>
                </div>
            </div>
            <div class="queue-stats">{stats}</div>
            <div class="queue-note">{card.note}</div>
        }
        .into_any()
    };
    view! {
        <article
            class="queue-card"
            data-rise="1"
            data-tilt="1"
            data-delay=delay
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

/// La colonne latérale : les rangs, puis la régalia.
fn side(
    queues: Option<Vec<ProfileQueue>>,
    regalia: Option<Vec<(String, String)>>,
) -> impl IntoView {
    let queues = match queues {
        None => view! { <p class="empty">{NO_QUEUES}</p> }.into_any(),
        Some(cards) => {
            let cards = cards
                .into_iter()
                .enumerate()
                .map(|(index, card)| queue_card(card, index))
                .collect_view();
            view! {
                {cards}
                <p class="fine">
                    <a href="/rang" on:click=transition::on_click("/rang".to_owned())>
                        "Voir la courbe de LP"
                    </a>
                    {LP_NOTE}
                </p>
            }
            .into_any()
        }
    };
    let regalia = regalia.map(|rows| {
        let rows = rows
            .into_iter()
            .map(|(label, value)| {
                view! {
                    <div class="kv">
                        <span class="muted">{label}</span>
                        <b>{value}</b>
                    </div>
                }
            })
            .collect_view();
        view! {
            <section class="panel" data-rise="1" data-delay="500">
                <div class="panel-head">
                    <h2>"Régalia"</h2>
                </div>
                {rows}
            </section>
        }
    });
    view! {
        <aside class="side">{queues} {regalia}</aside>
    }
}

/// Le profil lu, ou l'état du client.
fn body(read: Screen<ProfileView>) -> AnyView {
    match read {
        Screen::State { state } => view! {
            {head(kicker(None), "Profil".to_owned(), ())}
            {message(state)}
        }
        .into_any(),
        Screen::Ready(v) => {
            let hero = view! {
                <section class="panel hero" data-fade="1" data-delay="100">
                    <span class="hero-icon">
                        <img src=api::image_url(&v.icon) alt="" />
                        <b>{v.level}</b>
                    </span>
                    <div class="hero-text">
                        <div class="hero-name">
                            {v.name} <span class="hero-tag">{format!("#{}", v.tag)}</span>
                        </div>
                        <div class="muted">
                            {format!("{} · {} XP dans ce niveau", v.privacy, v.xp.since)}
                        </div>
                        {bar(v.xp.percent, "Progression vers le niveau suivant".to_owned())}
                        <div class="fine">
                            {format!(
                                "{} % du niveau suivant · encore {} XP",
                                v.xp.percent,
                                v.xp.until,
                            )}
                        </div>
                    </div>
                </section>
            };
            view! {
                {head(kicker(Some(format!("niveau {}", v.level))), "Profil".to_owned(), ())}
                <div class="cols">
                    <div class="main">{hero} {challenges(v.challenges)}</div>
                    {side(v.queues, v.regalia)}
                </div>
            }
            .into_any()
        }
    }
}

/// L'écran Profil.
#[component]
pub(crate) fn Profile() -> impl IntoView {
    screen(
        "Profil",
        "page page-client page-profil",
        || (),
        |()| api::profile(),
        body,
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn la_scene_de_demo_donne_a_l_ecran_ce_qu_il_lit() {
        let scene: Value = serde_json::from_str(include_str!("../../../demo/profil.json")).unwrap();
        let read: Screen<ProfileView> =
            serde_json::from_value(scene["commands"]["profile"].clone()).unwrap();
        let Screen::Ready(view) = read else {
            panic!("profil attendu");
        };
        assert!(view.challenges.is_some() && view.regalia.is_some());
        assert_eq!(view.queues.unwrap().len(), 2);
    }

    #[test]
    fn un_etat_se_lit_sans_vue() {
        let read: Screen<ProfileView> =
            serde_json::from_value(serde_json::json!({"state": "closed"})).unwrap();
        assert!(matches!(read, Screen::State { .. }));
    }
}
