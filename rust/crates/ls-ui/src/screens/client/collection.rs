//! Écran Collection (`collection.html`) : champions possédés, pages de runes ou sets d'objets du compte, un
//! onglet à la fois (`?vue=`), les champions filtrés par classe (`?role=`). Lecture seule.

use leptos::prelude::*;
use leptos_router::hooks::use_query_map;
use ls_domain::view::{
    CollectionChip, CollectionView, ItemSetCard, OwnedChampion, RunePageCard, Screen,
};

use super::{head, kicker, message, screen};
use crate::{api, transition};

/// Retard d'entrée d'une carte par rang, et son plafond, en ms (comme le gabarit).
const ROW_STEP_MS: usize = 40;
const ROW_DELAY_MAX_MS: usize = 500;
const NO_CHAMPIONS: &str = "Aucun champion possédé dans cette classe.";
const NO_PAGES: &str = "Aucune page de runes dans le client.";
const NO_SETS: &str = "Aucun set d'objets dans le client.";
const READ_ONLY: &str = "Lecture seule : l'import des pages de runes et des sets d'objets reste celui du Live Coach au verrouillage.";

fn delay(index: usize) -> String {
    (index * ROW_STEP_MS).min(ROW_DELAY_MAX_MS).to_string()
}

/// Un lien interne qui garde la transition d'écran.
fn link(path: String, class: &'static str, label: String, current: bool) -> impl IntoView {
    view! {
        <a
            class=class
            href=path.clone()
            aria-current=current.then_some("true")
            style=(class == "role-chip").then_some("--hue: 85")
            on:click=transition::on_click(path)
        >
            {label}
        </a>
    }
}

/// Les trois onglets, à droite de l'en-tête.
fn tab_bar(tabs: Vec<CollectionChip>) -> impl IntoView {
    let chips = tabs
        .into_iter()
        .map(|tab| {
            link(
                format!("/collection?vue={}", tab.key),
                "role-chip",
                tab.label,
                tab.active,
            )
        })
        .collect_view();
    view! {
        <nav class="chips" aria-label="Vues de la collection">
            {chips}
        </nav>
    }
}

/// Les champions possédés, filtrés par classe.
fn champions(
    filtered: bool,
    roles: Vec<CollectionChip>,
    owned: Vec<OwnedChampion>,
) -> impl IntoView {
    let all = if filtered {
        "chip-btn"
    } else {
        "chip-btn is-on"
    };
    let filters = roles
        .into_iter()
        .map(|r| {
            let class = if r.active {
                "chip-btn is-on"
            } else {
                "chip-btn"
            };
            let path = format!("/collection?vue=champions&role={}", r.key);
            view! {
                <a class=class href=path.clone() on:click=transition::on_click(path)>
                    {r.label}
                </a>
            }
        })
        .collect_view();
    let grid = if owned.is_empty() {
        view! { <p class="empty">{NO_CHAMPIONS}</p> }.into_any()
    } else {
        let tiles = owned
            .into_iter()
            .map(|c| {
                view! {
                    <article class="champ-tile" title=c.roles.join(", ")>
                        <span class="champ-face">
                            {c
                                .portrait
                                .map(|src| {
                                    view! { <img src=api::image_url(&src) alt="" loading="lazy" /> }
                                })}
                        </span>
                        <b>{c.name}</b>
                        {c.free.then(|| view! { <span class="badge badge-warn">"Rotation"</span> })}
                    </article>
                }
            })
            .collect_view();
        view! { <div class="champ-grid">{tiles}</div> }.into_any()
    };
    view! {
        <nav class="chips filter-chips" aria-label="Filtrer par classe" data-fade="1" data-delay="100">
            <a
                class=all
                href="/collection?vue=champions"
                on:click=transition::on_click("/collection?vue=champions".to_owned())
            >
                "Tous"
            </a>
            {filters}
        </nav>
        {grid}
    }
}

/// Les pages de runes, la page active d'abord.
fn runes(pages: Vec<RunePageCard>) -> impl IntoView {
    if pages.is_empty() {
        return view! { <p class="empty">{NO_PAGES}</p> }.into_any();
    }
    let cards = pages
        .into_iter()
        .enumerate()
        .map(|(index, p)| {
            view! {
                <article
                    class=if p.active { "panel rune-page is-active" } else { "panel rune-page" }
                    data-rise="1"
                    data-delay=delay(index)
                >
                    <span class="rune-key">
                        {p.icon.map(|src| view! { <img src=api::image_url(&src) alt="" /> })}
                    </span>
                    <div class="rune-text">
                        <b>{p.name}</b>
                        <span class="muted">
                            {format!(
                                "{} · {} + {} · modifiée le {}",
                                p.keystone,
                                p.primary,
                                p.secondary,
                                p.modified,
                            )}
                        </span>
                    </div>
                    {p.active.then(|| view! { <span class="badge">"Active"</span> })}
                    {(!p.valid).then(|| view! { <span class="badge badge-warn">"Invalide"</span> })}
                </article>
            }
        })
        .collect_view();
    view! { <div class="collection-list">{cards}</div> }.into_any()
}

/// Les sets d'objets du compte.
fn sets(sets: Vec<ItemSetCard>) -> impl IntoView {
    if sets.is_empty() {
        return view! { <p class="empty">{NO_SETS}</p> }.into_any();
    }
    let cards = sets
        .into_iter()
        .enumerate()
        .map(|(index, s)| {
            let champions = (!s.champions.is_empty()).then(|| {
                let faces = s
                    .champions
                    .into_iter()
                    .map(|c| {
                        view! {
                            <span class="portrait" title=c.name.clone()>
                                {c
                                    .portrait
                                    .map(|src| {
                                        view! { <img src=api::image_url(&src) alt=c.name.clone() /> }
                                    })}
                            </span>
                        }
                    })
                    .collect_view();
                view! { <div class="set-champs">{faces}</div> }
            });
            let blocks = s
                .blocks
                .into_iter()
                .map(|b| {
                    let items = b
                        .items
                        .into_iter()
                        .map(|item| {
                            view! {
                                <img src=api::image_url(&format!("/assets/item/{item}.png")) alt="" />
                            }
                        })
                        .collect_view();
                    view! {
                        <div class="set-block">
                            <span class="muted">{b.kind}</span>
                            <span class="items">{items}</span>
                        </div>
                    }
                })
                .collect_view();
            let count = format!("{} objet{}", s.count, if s.count > 1 { "s" } else { "" });
            view! {
                <article class="panel item-set" data-rise="1" data-delay=delay(index)>
                    <div class="panel-head">
                        <h2>{s.title}</h2>
                        <span class="muted">{count}</span>
                    </div>
                    {champions} {blocks}
                </article>
            }
        })
        .collect_view();
    view! { <div class="collection-list">{cards}</div> }.into_any()
}

fn body(read: Screen<CollectionView>) -> AnyView {
    let title = "Collection".to_owned();
    let (summary, tabs, content) = match read {
        Screen::State { state } => {
            return view! {
                {head(kicker(None), title, ())}
                {message(state)}
            }
            .into_any();
        }
        Screen::Ready(CollectionView::Champions {
            tabs,
            role,
            roles,
            summary,
            champions: owned,
        }) => (
            summary,
            tabs,
            champions(role.is_some(), roles, owned).into_any(),
        ),
        Screen::Ready(CollectionView::Runes {
            tabs,
            summary,
            pages,
        }) => (summary, tabs, runes(pages).into_any()),
        Screen::Ready(CollectionView::Objets {
            tabs,
            summary,
            sets: cards,
        }) => (summary, tabs, sets(cards).into_any()),
    };
    view! {
        {head(kicker(Some(summary)), title, tab_bar(tabs))}
        {content}
        <p class="fine" data-rise="1" data-delay="300">
            {READ_ONLY}
        </p>
    }
    .into_any()
}

/// L'écran Collection.
#[component]
pub(crate) fn Collection() -> impl IntoView {
    let query = use_query_map();
    screen(
        "Collection",
        "page page-client page-collection",
        move || query.with(|query| (query.get("vue"), query.get("role"))),
        |(view, role): (Option<String>, Option<String>)| async move {
            api::collection(view.as_deref(), role.as_deref()).await
        },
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
        let scene: Value =
            serde_json::from_str(include_str!("../../../demo/collection.json")).unwrap();
        let Screen::Ready(CollectionView::Champions {
            tabs, champions, ..
        }) = serde_json::from_value(scene["commands"]["collection"].clone()).unwrap()
        else {
            panic!("champions attendus");
        };
        assert_eq!(tabs.iter().filter(|tab| tab.active).count(), 1);
        assert!(!champions.is_empty());
    }

    #[test]
    fn chaque_onglet_se_lit_par_sa_cle() {
        for (json, ok) in [
            (
                r#"{"view":"runes","tabs":[],"summary":"","pages":[]}"#,
                true,
            ),
            (
                r#"{"view":"objets","tabs":[],"summary":"","sets":[]}"#,
                true,
            ),
            (r#"{"view":"x","tabs":[],"summary":"","sets":[]}"#, false),
        ] {
            let read = serde_json::from_str::<Screen<CollectionView>>(json);
            assert_eq!(matches!(read, Ok(Screen::Ready(_))), ok, "{json}");
        }
    }
}
