//! Accueil du coaching (`accueil.html`, `partials/accueil_axes.html`) : le rang, l'écran Résultats, puis
//! les axes de travail. Mêmes éléments, mêmes classes et mêmes attributs `data-*` que le gabarit Python,
//! pour que `style.css` et `motion.js` s'appliquent sans retouche.
//!
//! La vue se lit une fois à l'ouverture de l'écran (le Python ne la recharge pas non plus) ; fixer ou
//! clore un axe ne remplace que les places d'axe, comme le fragment `htmx` du Python. Les liens vers les
//! écrans de la phase 6b (carte de rang, partie) n'ont pas de `href` jusqu'à eux.

use leptos::html::{Main, Section};
use leptos::leptos_dom::helpers::request_animation_frame;
use leptos::prelude::*;
use ls_domain::view::{
    AxesView, FreeCard, GoalCard, GoalOption, GoalSlot, HomeView, LastGame, RankCard, Refusal,
    ResultTable,
};
use web_sys::Element;

use super::ErrorPage;
use crate::{api, motion};

/// Les animations d'entrée et sans fin d'un fragment qui vient d'arriver (`htmx:load` de `shell.js`).
fn replay(element: &Element) {
    motion::intro(element);
    motion::ambient(element);
}

/// Écrit sur les axes puis, si la base a accepté, remplace les places d'axe ; sinon le refus s'affiche
/// à la place du message.
fn apply(
    axes: RwSignal<Option<AxesView>>,
    section: NodeRef<Section>,
    call: impl Future<Output = Result<AxesView, Refusal>> + 'static,
) {
    leptos::task::spawn_local(async move {
        match call.await {
            Ok(fresh) => {
                axes.set(Some(fresh));
                request_animation_frame(move || {
                    if let Some(section) = section.get_untracked() {
                        replay(&section);
                    }
                });
            }
            Err(refusal) => axes.update(|current| {
                if let Some(current) = current {
                    current.notice = Some(refusal.message);
                }
            }),
        }
    });
}

/// La teinte d'une carte : variable `--hue` du thème.
fn hue(value: u32) -> String {
    format!("--hue: {value}")
}

/// Carte de rang de la colonne (sans lien jusqu'à l'écran Rang).
#[component]
fn Rank(rank: RankCard) -> impl IntoView {
    let tail = if rank.note.is_empty() {
        " LP".to_owned()
    } else {
        format!(" LP · {}", rank.note)
    };
    view! {
        <a class="rank-card queue-card" style=hue(rank.hue) data-rise="1" data-tilt="1" data-delay="200">
            <div class="queue-name">{rank.name}</div>
            <div class="queue-rank">
                <svg viewBox="-30 -30 60 60" aria-hidden="true">
                    <circle data-trace="1200" data-delay="300" r="27" />
                    <path data-trace="1400" data-delay="600" d="M0,-20 L17,0 L0,20 L-17,0 Z" />
                    <circle class="queue-core" r="4" />
                </svg>
                <div>
                    <span class="queue-tier">{rank.tier}</span>
                    <span class="queue-lp">
                        <span data-count=rank.lp.to_string()>{rank.lp}</span>
                        {tail}
                    </span>
                </div>
            </div>
            // Le SVG de la courbe est posé tel quel ; `display: contents` : l'enveloppe n'a pas de boîte.
            {rank.spark.map(|svg| view! { <div style="display: contents" inner_html=svg></div> })}
            <div class="rank-link">"Voir le rang ›"</div>
        </a>
    }
}

/// Une des dernières parties (sans lien jusqu'à l'écran Parties).
#[component]
fn Game(game: LastGame, index: usize) -> impl IntoView {
    let title = format!(
        "{} · {} · {}",
        game.champion,
        game.outcome.to_lowercase(),
        game.duration
    );
    let result = if game.win { "win" } else { "loss" };
    let champion = game.champion;
    view! {
        <a class="results-game" title=title data-pop="1" data-delay=(300 + index * 30).to_string()>
            <span class=format!("portrait {result}")>
                {game.portrait.map(|src| view! { <img src=api::image_url(&src) alt=champion /> })}
            </span>
            <span>{game.duration}</span>
        </a>
    }
}

/// Un tableau de l'écran Résultats.
#[component]
fn Table(table: ResultTable, #[prop(optional)] id: Option<&'static str>) -> impl IntoView {
    view! {
        <div class="results-block results-table" id=id>
            <div class="results-row results-cols">
                <span class="queue-name">{table.title}</span>
                <span>"V–D"</span>
                <span>"% vict."</span>
            </div>
            {table
                .rows
                .into_iter()
                .map(|row| {
                    let class = format!(
                        "results-row{}{}",
                        if row.reliable { "" } else { " thin" },
                        if row.games > 0 { "" } else { " none" },
                    );
                    view! {
                        <div class=class title=row.hint>
                            <span>{row.label}</span>
                            <span class="muted">{row.record}</span>
                            <b>{row.rate}</b>
                            <i class="results-bar" style=format!("--w: {}%", row.win_pct)></i>
                        </div>
                    }
                })
                .collect_view()}
        </div>
    }
}

/// Les métriques qu'on peut encore choisir au poste.
#[component]
fn Choose(
    options: Vec<GoalOption>,
    role: String,
    axes: RwSignal<Option<AxesView>>,
    section: NodeRef<Section>,
) -> impl IntoView {
    (!options.is_empty()).then(|| {
        view! {
            <details class="goal-choose">
                <summary class="btn-ghost">"Choisir une autre métrique"</summary>
                <div class="goal-options">
                    {options
                        .into_iter()
                        .map(|option| {
                            let role = role.clone();
                            let label = option.label.clone();
                            view! {
                                <button
                                    type="button"
                                    class="chip-btn"
                                    on:click=move |_| {
                                        let (metric, role) = (option.metric.clone(), role.clone());
                                        apply(
                                            axes,
                                            section,
                                            async move { api::goal_set(&metric, &role, Some("player"), None).await },
                                        );
                                    }
                                >
                                    {label}
                                </button>
                            }
                        })
                        .collect_view()}
                </div>
            </details>
        }
    })
}

/// Un axe actif.
#[component]
fn Goal(
    card: GoalCard,
    index: usize,
    axes: RwSignal<Option<AxesView>>,
    section: NodeRef<Section>,
) -> impl IntoView {
    let id = card.id;
    view! {
        <article
            class="goal-card"
            style=hue(card.hue)
            data-rise="1"
            data-tilt="1"
            data-delay=(180 + index * 100).to_string()
        >
            <svg
                class="goal-orbit"
                data-spin={if index == 0 { "90" } else { "-90" }}
                viewBox="-60 -60 120 120"
                aria-hidden="true"
            >
                <circle r="56" />
                <path d="M0,-56 L32.9,45.3 L-53.3,-17.3 L53.3,-17.3 L-32.9,45.3 Z" />
            </svg>
            <div class="queue-name">{card.tag}</div>
            <div class="goal-label">{card.label}</div>
            <div class="goal-sub">{format!("{} · cible {}", card.role, card.target)}</div>
            <div class="goal-marks">
                {card
                    .marks
                    .into_iter()
                    .enumerate()
                    .map(|(i, mark)| {
                        let (class, text) = match mark {
                            Some(true) => ("held", "tenu"),
                            Some(false) => ("miss", "non tenu"),
                            None => ("todo", "pas encore jugé"),
                        };
                        view! {
                            <span
                                class=format!("goal-mark {class}")
                                data-pop="1"
                                data-delay=(600 + i * 70).to_string()
                            >
                                {(mark == Some(true)).then_some("✓")}
                                <span class="sr-only">{text}</span>
                            </span>
                        }
                    })
                    .collect_view()}
                <span class="goal-hold">{card.hold}</span>
            </div>
            <div class="goal-foot">
                <span class="muted-2">{card.since}</span>
                <button
                    type="button"
                    class="btn-ghost"
                    on:click=move |_| apply(axes, section, async move { api::goal_drop(id).await })
                >
                    "Clore l'axe"
                </button>
            </div>
        </article>
    }
}

/// Une place libre, avec la proposition du coach.
#[component]
fn Free(
    card: FreeCard,
    index: usize,
    axes: AxesView,
    signal: RwSignal<Option<AxesView>>,
    section: NodeRef<Section>,
) -> impl IntoView {
    let delay = (180 + index * 100).to_string();
    let role = axes.role.clone();
    let body = match (card.proposal, role) {
        (Some(proposal), Some(role)) => view! {
            <div class="goal-quote">{proposal.text}</div>
            <div class="goal-actions">
                <button
                    type="button"
                    class="btn-primary"
                    on:click={
                        let role = role.clone();
                        move |_| {
                            let (metric, role, reference) =
                                (proposal.metric.clone(), role.clone(), proposal.reference.clone());
                            apply(
                                signal,
                                section,
                                async move {
                                    api::goal_set(&metric, &role, Some("proposed"), Some(&reference)).await
                                },
                            );
                        }
                    }
                >
                    "Fixer cet axe"
                </button>
                <Choose options=axes.options role=role axes=signal section=section />
            </div>
        }
        .into_any(),
        (None, Some(role)) => view! {
            <div class="goal-quote">
                {format!(
                    "Pas de proposition pour l'instant : ni schéma négatif net ni écart à l'objectif OneTricks (au moins {} parties analysées en {}).",
                    axes.minimum,
                    axes.role_label.clone().unwrap_or_default(),
                )}
            </div>
            <div class="goal-actions">
                <Choose options=axes.options role=role axes=signal section=section />
            </div>
        }
        .into_any(),
        (_, None) => view! {
            <div class="goal-quote">
                "Aucune partie analysée : un axe se fixe à partir de ton poste principal."
            </div>
        }
        .into_any(),
    };
    view! {
        <article class="goal-card goal-free" style=hue(card.hue) data-rise="1" data-delay=delay>
            <div class="queue-name muted-2">"Place libre"</div>
            {body}
        </article>
    }
}

/// Les places d'axe ; remplacées seules après chaque écriture.
#[component]
fn Axes(axes: RwSignal<Option<AxesView>>, section: NodeRef<Section>) -> impl IntoView {
    move || {
        axes.get().map(|current| {
            let cards = current
                .cards
                .iter()
                .cloned()
                .enumerate()
                .map(|(index, slot)| match slot {
                    GoalSlot::Goal(card) => {
                        view! { <Goal card=card index=index axes=axes section=section /> }
                            .into_any()
                    }
                    GoalSlot::Free(card) => view! {
                        <Free
                            card=card
                            index=index
                            axes=current.clone()
                            signal=axes
                            section=section
                        />
                    }
                    .into_any(),
                })
                .collect_view();
            view! {
                <section id="axes" class="axes" node_ref=section>
                    <div class="section-head" data-rise="1" data-delay="120">
                        <h2 class="grad-title grad-violet">"Axes de travail"</h2>
                        <span class="muted">{current.note}</span>
                    </div>
                    {current
                        .notice
                        .map(|notice| view! { <p class="notice" role="status">{notice}</p> })}
                    <div class="goal-grid">{cards}</div>
                </section>
            }
        })
    }
}

/// La page, une fois la vue lue.
#[component]
fn Body(
    home: HomeView,
    axes: RwSignal<Option<AxesView>>,
    section: NodeRef<Section>,
) -> impl IntoView {
    let adherence = home.adherence;
    view! {
        <svg class="home-ring" data-spin="240" viewBox="-460 -460 920 920" aria-hidden="true">
            <circle data-trace="2200" r="450" class="ring-a" />
            <circle data-trace="2200" data-delay="200" r="410" class="ring-b" />
            <path
                data-trace="2600"
                data-delay="400"
                d="M0,-410 L241,331.7 L-389.9,-126.7 L389.9,-126.7 L-241,331.7 Z"
                class="ring-star"
            />
        </svg>
        <header class="page-head" data-rise="1">
            <div class="page-titles">
                <div class="kicker">{home.kicker}</div>
                <h1 data-spell="1">"Accueil"</h1>
            </div>
            <div class="base-status">
                <span class={if home.fresh { "dot-ok" } else { "dot-ok off" }} data-glow="2400"></span>
                {home.status}
            </div>
        </header>

        <section class="results-block home-results" id="results" data-rise="1" data-delay="260">
            // Placée à droite par la grille (`grid-area: side`) : la carte de rang reste la première du document.
            <aside class="home-side">{home.rank.map(|rank| view! { <Rank rank=rank /> })}</aside>

            <div class="section-head results-head">
                <h2 class="grad-title grad-mint">"Résultats"</h2>
                <span class="muted" id="results-session">{home.session}</span>
            </div>

            <div class="last-games" id="results-last">
                <div class="queue-name">{home.last.title}</div>
                <div class="results-games">
                    {if home.last.games.is_empty() {
                        view! { <span class="muted">"Aucune partie capturée."</span> }.into_any()
                    } else {
                        home.last
                            .games
                            .into_iter()
                            .enumerate()
                            .map(|(index, game)| view! { <Game game=game index=index /> })
                            .collect_view()
                            .into_any()
                    }}
                </div>
            </div>

            <p class="muted results-note">
                {format!(
                    "Chaque ligne a son bilan V–D et son taux de victoires (dès {} parties) ; le trait de la barre marque 50 %.",
                    home.rate_min,
                )}
            </p>
            <div class="results-tables" id="results-tables">
                {home
                    .tables
                    .into_iter()
                    .map(|table| view! { <Table table=table /> })
                    .collect_view()}
                {adherence
                    .map(|table| view! { <Table table=table id="results-adherence" /> })}
            </div>
        </section>

        <Axes axes=axes section=section />
    }
}

/// L'écran Accueil.
#[component]
pub(crate) fn Home() -> impl IntoView {
    let home = RwSignal::new(None::<HomeView>);
    let failure = RwSignal::new(None::<String>);
    let axes = RwSignal::new(None::<AxesView>);
    let page = NodeRef::<Main>::new();
    let section = NodeRef::<Section>::new();

    leptos::task::spawn_local(async move {
        match api::home().await {
            Ok(view) => {
                axes.set(view.axes.clone());
                home.set(Some(view));
                // Le contenu arrive après la première image : il joue ses animations d'entrée à son tour.
                request_animation_frame(move || {
                    if let Some(page) = page.get_untracked() {
                        replay(&page);
                    }
                });
            }
            Err(refusal) => failure.set(Some(refusal.message)),
        }
    });

    move || match failure.get() {
        Some(detail) => view! { <ErrorPage title="Accueil" detail=detail /> }.into_any(),
        None => view! {
            <main class="page page-coaching page-accueil" node_ref=page>
                {move || {
                    home.get().map(|home| view! { <Body home=home axes=axes section=section /> })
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
    fn la_scene_de_demo_donne_a_l_accueil_ce_qu_il_lit() {
        let scene: Value = serde_json::from_str(include_str!("../../demo/accueil.json")).unwrap();
        let commands = &scene["commands"];
        let view: HomeView = serde_json::from_value(commands["home"].clone()).unwrap();
        for command in ["goal_set", "goal_drop"] {
            let axes: AxesView = serde_json::from_value(commands[command].clone()).unwrap();
            assert_eq!(Some(axes), view.axes, "{command}");
        }
    }
}
