//! Les runes de la colonne loadout (`runes.js`) : la carte d'une page, l'éditeur de runes (SPEC-21
//! tâche 92) et les pages `OneTricks` au choix (SPEC-38). Les règles de l'éditeur sont dans
//! `rune_logic.rs`.

use std::collections::HashSet;
use std::sync::Arc;

use leptos::html::Div;
use leptos::leptos_dom::helpers::{request_animation_frame, window_event_listener};
use leptos::prelude::*;
use ls_domain::config::client::{
    EDITOR_OPEN_MS, EDITOR_RUNE_DELAY_MS, EDITOR_RUNE_MS, EDITOR_RUNE_STEP_MS,
};
use ls_domain::view::{LoadoutPages, PagesReady, Rune, RunePage, RuneStyle, RunesPayload};
use serde_json::json;
use wasm_bindgen::JsCast;
use web_sys::Element;

use super::loadout::{Pages, PagesStatus, Status};
use super::{Local, loadout, query};
use crate::{api, motion, rune_logic};

/// Teinte d'un disque non choisi dans l'éditeur.
const OFF: &str = "oklch(from var(--copper) l c h / 0.25)";
/// Teinte des fragments choisis.
const SHARD_COLOR: &str = "oklch(0.86 0.13 85)";

fn perk(icon: &str) -> String {
    api::image_url(&format!("/assets/perk/{icon}"))
}

/// Une couleur `oklch(...)` avec transparence.
fn tint(color: &str, alpha: &str) -> String {
    color.replacen(')', &format!(" / {alpha})"), 1)
}

/// Les initiales d'une rune (affichées sous l'icône tant qu'elle charge).
fn initials(name: &str) -> String {
    name.split(|c: char| c.is_whitespace() || matches!(c, ':' | '\'' | '’' | '-'))
        .filter(|word| word.chars().count() > 2)
        .take(2)
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_uppercase)
        .collect()
}

/// Une part en pourcentage français : `55,3 %`, `100 %`.
fn pct(share: f64) -> String {
    let tenths = (share * 1000.0).round();
    let whole = (tenths / 10.0).trunc();
    #[allow(
        clippy::cast_possible_truncation,
        reason = "un pourcentage tient dans un i64"
    )]
    let (whole, tenth) = (whole as i64, (tenths % 10.0).abs() as i64);
    if tenth == 0 {
        format!("{whole} %")
    } else {
        format!("{whole},{tenth} %")
    }
}

fn style_of(tree: &RunesPayload, id: i64) -> Option<&RuneStyle> {
    tree.styles.iter().find(|style| style.id == id)
}

fn rune_of(style: &RuneStyle, id: i64) -> Option<&Rune> {
    style.slots.iter().flatten().find(|rune| rune.id == id)
}

fn shard_of(tree: &RunesPayload, id: i64) -> Option<&Rune> {
    tree.shards
        .iter()
        .flat_map(|row| &row.options)
        .find(|option| option.id == id)
}

/// Un disque de rune : initiales sous l'icône, contour de l'arbre.
fn rune_disc(rune: Option<&Rune>, size: u32, color: &str, glow: bool, diff: bool) -> impl IntoView {
    let shadow = if glow {
        format!("box-shadow:0 0 20px {color}")
    } else {
        String::new()
    };
    let style = format!("--s:{size}px;--c:{color};{shadow}");
    let content = rune.map(|rune| {
        view! {
            {initials(&rune.name)}
            <img src=perk(&rune.icon) alt="" />
        }
    });
    view! {
        <div class=if diff { "lo-rune is-diff" } else { "lo-rune" } style=style>
            {content}
        </div>
    }
}

/// La carte d'une page. `open` : un clic ouvre l'éditeur (absent pour les pages `OneTricks`). `same` :
/// les identifiants de la page 1, les runes qui n'y sont pas sont marquées.
pub(super) fn page_card(
    tree: &RunesPayload,
    page: &RunePage,
    open: Option<Local>,
    same: Option<&HashSet<i64>>,
) -> Option<AnyView> {
    let primary = style_of(tree, page.primary)?;
    let secondary = style_of(tree, page.sub)?;
    let color = primary.color.clone();
    let keystone = rune_of(primary, page.keystone);
    let diff = |rune: Option<&Rune>| {
        same.is_some_and(|same| rune.is_some_and(|rune| !same.contains(&rune.id)))
    };
    let style = format!(
        "--tc:{color};background:linear-gradient(155deg, {} 0%, oklch(from var(--bg) 0.205 c h) 45%, {} 100%);border-color:{color}",
        tint(&color, "0.16"),
        tint(&secondary.color, "0.12"),
    );
    let rows = page
        .rows
        .iter()
        .map(|id| {
            let rune = rune_of(primary, *id);
            view! {
                <div class="lo-row">
                    {rune_disc(rune, 44, &color, false, diff(rune))}
                    <div class="lo-rune-name">{rune.map_or("—".to_owned(), |rune| rune.name.clone())}</div>
                </div>
            }
        })
        .collect_view();
    let subs = page
        .subs
        .iter()
        .map(|id| {
            let rune = rune_of(secondary, *id);
            view! {
                <div class="lo-sub">
                    {rune_disc(rune, 36, &secondary.color, false, diff(rune))}
                    <span>{rune.map_or("—".to_owned(), |rune| rune.name.clone())}</span>
                </div>
            }
        })
        .collect_view();
    let shards: Vec<Option<&Rune>> = page.shards.iter().map(|id| shard_of(tree, *id)).collect();
    let shard_icons = shards
        .iter()
        .map(|shard| {
            let img = shard.map(|shard| view! { <img src=perk(&shard.icon) alt="" /> });
            view! { <div class="lo-shard">{img}</div> }
        })
        .collect_view();
    let shard_names = shards
        .iter()
        .map(|shard| shard.map_or("—".to_owned(), |shard| shard.name.clone()))
        .collect::<Vec<_>>()
        .join(" · ");
    let edit = open.map(|_| view! { <span class="lo-edit">"Modifier ›"</span> });
    let click = move |_| {
        if let Some(local) = open {
            open_editor(local);
        }
    };
    let (role, tabindex, editor) = if open.is_some() {
        (Some("button"), Some("0"), Some(""))
    } else {
        (None, None, None)
    };
    Some(
        view! {
            <div
                class="lo-page"
                style=style
                role=role
                tabindex=tabindex
                data-open-editor=editor
                on:click=click
            >
                <div class="lo-tree">
                    <img src=perk(&primary.icon) alt="" />
                    {primary.name.clone()}
                    {edit}
                </div>
                <div class="lo-key">
                    <div data-keystone="">{rune_disc(keystone, 72, &color, true, diff(keystone))}</div>
                    <div class="lo-key-name">
                        {keystone.map_or("—".to_owned(), |rune| rune.name.clone())}
                    </div>
                </div>
                <div class="lo-rows">{rows}</div>
                <div class="lo-tree lo-tree-sub" style=format!("color:{}", secondary.color)>
                    <img src=perk(&secondary.icon) alt="" />
                    {secondary.name.clone()}
                </div>
                <div class="lo-subs">{subs}</div>
                <div class="lo-shards">{shard_icons} <span>{shard_names}</span></div>
            </div>
        }
        .into_any(),
    )
}

// ---------- éditeur de runes ----------

/// Ouvre l'éditeur sur la copie de travail ; sans effet s'il est déjà ouvert ou si la page n'est pas là.
fn open_editor(local: Local) {
    let model = local.loadout;
    if model.editor.get_untracked().is_some() || model.tree.get_untracked().is_none() {
        return;
    }
    if let Some(ready) = model
        .lo
        .with_untracked(|lo| match lo.as_ref().map(|lo| &lo.status) {
            Some(Status::Ready(ready)) => Some(ready.page.clone()),
            _ => None,
        })
    {
        model.editor.set(Some(ready));
    }
}

/// Un disque cliquable de l'éditeur : bordure et lueur de l'arbre quand il est choisi, grisé sinon.
/// `width` : avec un libellé sous le disque, le tout cliquable.
fn pick(
    rune: &Rune,
    (size, color, selected): (u32, &str, bool),
    key: String,
    (ring, width): (f64, u32),
    on_pick: impl Fn() + Clone + 'static,
) -> AnyView {
    let ink = if selected { color } else { OFF };
    let glow = if selected {
        format!("box-shadow:0 0 18px {color}, 0 0 4px {color}")
    } else {
        String::new()
    };
    let style = format!("--s:{size}px;--c:{ink};{glow};border-width:{ring}px");
    let class = if selected { "ed-rune is-on" } else { "ed-rune" };
    let click = on_pick.clone();
    let disc = view! {
        <div
            class=class
            data-rk=key
            role="button"
            tabindex="0"
            title=rune.name.clone()
            style=style
            on:click=move |_| {
                if width == 0 {
                    click();
                }
            }
        >
            {initials(&rune.name)}
            <img src=perk(&rune.icon) alt="" />
        </div>
    };
    if width == 0 {
        return disc.into_any();
    }
    view! {
        <div
            class=if selected { "ed-cell is-on" } else { "ed-cell" }
            style=format!("--w:{width}px")
            on:click=move |_| on_pick()
        >
            {disc}
            <span class="ed-rune-name">{rune.name.clone()}</span>
        </div>
    }
    .into_any()
}

fn tree_button(
    style: &RuneStyle,
    selected: bool,
    size: u32,
    on_pick: impl Fn() + 'static,
) -> impl IntoView {
    let ink = if selected { style.color.as_str() } else { OFF };
    view! {
        <div
            class=if selected { "ed-tree is-on" } else { "ed-tree" }
            role="button"
            tabindex="0"
            on:click=move |_| on_pick()
        >
            <div class="ed-tree-disc" style=format!("--s:{size}px;border-color:{ink}")>
                <img src=perk(&style.icon) alt="" />
            </div>
            <span>{style.name.clone()}</span>
        </div>
    }
}

/// Remplace la page de l'éditeur ; le disque touché éclot.
fn set_page(local: Local, next: RunePage, key: String) {
    local.loadout.editor.set(Some(next));
    if motion::reduced() {
        return;
    }
    request_animation_frame(move || {
        if local.alive()
            && let Some(node) = query(&format!(r#".ed-overlay [data-rk="{key}"]"#))
        {
            motion::bloom(&node);
        }
    });
}

/// « Appliquer la page » : les runes secondaires dans l'ordre des rangées, puis la page part à la colonne.
fn apply_editor(local: Local) {
    let model = local.loadout;
    let (Some(page), Some(tree)) = (model.editor.get_untracked(), model.tree.get_untracked())
    else {
        return;
    };
    let subs = rune_logic::subs_by_row(&tree.styles, &page);
    model.editor.set(None);
    loadout::apply_page(local, RunePage { subs, ..page });
}

/// Un arbre à choisir : le principal (`main`) ou le secondaire (sans l'arbre principal).
fn trees(local: Local, tree: &Arc<RunesPayload>, page: &RunePage, main: bool) -> impl IntoView {
    let (size, selected) = if main {
        (50, page.primary)
    } else {
        (46, page.sub)
    };
    tree.styles
        .iter()
        .filter(|style| main || style.id != page.primary)
        .map(|style| {
            let (id, page, all) = (style.id, page.clone(), Arc::clone(tree));
            tree_button(style, id == selected, size, move || {
                let next = if main {
                    rune_logic::set_primary(&all.styles, &page, id)
                } else {
                    rune_logic::set_sub(&all.styles, &page, id)
                };
                set_page(local, next, format!("t{id}"));
            })
        })
        .collect_view()
}

/// La colonne de l'arbre principal : rune majeure et trois rangées.
fn primary_column(local: Local, tree: &Arc<RunesPayload>, page: &RunePage) -> Option<AnyView> {
    let primary = style_of(tree, page.primary)?;
    let keystones = primary.slots[0]
        .iter()
        .map(|rune| {
            let (id, page, all) = (rune.id, page.clone(), Arc::clone(tree));
            pick(
                rune,
                (74, &primary.color, rune.id == page.keystone),
                format!("k{id}"),
                (2.0, 110),
                move || {
                    let next = rune_logic::set_keystone(&all.styles, &page, id);
                    set_page(local, next, format!("k{id}"));
                },
            )
        })
        .collect_view();
    let rows = (1..=3)
        .map(|row| {
            let runes = primary.slots[row]
                .iter()
                .map(|rune| {
                    let (id, page, all) = (rune.id, page.clone(), Arc::clone(tree));
                    pick(
                        rune,
                        (52, &primary.color, page.rows.get(row - 1) == Some(&rune.id)),
                        format!("r{id}"),
                        (1.5, 110),
                        move || {
                            let next = rune_logic::set_row(&all.styles, &page, row - 1, id);
                            set_page(local, next, format!("r{id}"));
                        },
                    )
                })
                .collect_view();
            view! { <div class="ed-row">{runes}</div> }
        })
        .collect_view();
    Some(
        view! {
            <div class="ed-col">
                <div class="ed-label">"Arbre principal"</div>
                <div class="ed-trees">{trees(local, tree, page, true)}</div>
                <div class="ed-keys">{keystones}</div>
                {rows}
            </div>
        }
        .into_any(),
    )
}

/// La colonne de l'arbre secondaire : deux runes de rangées différentes.
fn secondary_column(local: Local, tree: &Arc<RunesPayload>, page: &RunePage) -> Option<AnyView> {
    let secondary = style_of(tree, page.sub)?;
    let rows = (1..=3)
        .map(|row| {
            let runes = secondary.slots[row]
                .iter()
                .map(|rune| {
                    let (id, page, all) = (rune.id, page.clone(), Arc::clone(tree));
                    pick(
                        rune,
                        (46, &secondary.color, page.subs.contains(&rune.id)),
                        format!("s{id}"),
                        (1.5, 100),
                        move || {
                            let next = rune_logic::set_sub_rune(&all.styles, &page, id);
                            set_page(local, next, format!("s{id}"));
                        },
                    )
                })
                .collect_view();
            view! { <div class="ed-row">{runes}</div> }
        })
        .collect_view();
    Some(
        view! {
            <div class="ed-col">
                <div class="ed-label">"Arbre secondaire · 2 runes de rangées différentes"</div>
                <div class="ed-trees">{trees(local, tree, page, false)}</div>
                <div class="ed-subrows">{rows}</div>
            </div>
        }
        .into_any(),
    )
}

/// La colonne des fragments.
fn shards_column(local: Local, tree: &RunesPayload, page: &RunePage) -> impl IntoView {
    let rows = tree
        .shards
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let options = row
                .options
                .iter()
                .enumerate()
                .map(|(i, option)| {
                    let (id, page) = (option.id, page.clone());
                    pick(
                        option,
                        (40, SHARD_COLOR, page.shards.get(index) == Some(&option.id)),
                        format!("f{index}-{i}"),
                        (1.5, 0),
                        move || {
                            let next = rune_logic::set_shard(&page, index, id);
                            set_page(local, next, format!("f{index}-{i}"));
                        },
                    )
                })
                .collect_view();
            let current = row
                .options
                .iter()
                .find(|option| page.shards.get(index) == Some(&option.id))
                .map_or("—".to_owned(), |option| option.name.clone());
            view! {
                <div class="ed-shard-row">
                    <span class="ed-shard-title">{row.title.clone()}</span>
                    <div class="ed-shard-options">{options}</div>
                    <span class="ed-shard-current">{current}</span>
                </div>
            }
        })
        .collect_view();
    view! {
        <div class="ed-col ed-col-shards">
            <div class="ed-label">"Fragments"</div>
            {rows}
            <div class="ed-note">
                "La page appliquée remplace l'import pour cette draft ; elle part dans le client au clic sur « Envoyer au client »."
            </div>
        </div>
    }
}

/// Le champion et le poste montrés, pour les titres des recouvrements.
fn shown(local: Local, champion: u32) -> (String, String) {
    let name = local.state.with_untracked(|state| {
        state
            .as_ref()
            .and_then(|state| state.names.get(&champion.to_string()).cloned())
            .unwrap_or_default()
    });
    let role = local
        .stage
        .with_untracked(|view| {
            view.as_ref()
                .and_then(|view| view.stage().map(|s| s.role.clone()))
        })
        .unwrap_or_default();
    (name, role)
}

/// Le contenu de l'éditeur pour la page `page`.
fn editor_body(local: Local, tree: &Arc<RunesPayload>, page: &RunePage) -> Option<AnyView> {
    let (left, middle) = (
        primary_column(local, tree, page)?,
        secondary_column(local, tree, page)?,
    );
    let champion = local
        .loadout
        .lo
        .with_untracked(|lo| lo.as_ref().map(|lo| lo.champion))
        .unwrap_or(0);
    let (name, role) = shown(local, champion);
    let role = if role.is_empty() {
        String::new()
    } else {
        format!(" · {role}")
    };
    Some(
        view! {
            <div class="ed-head">
                <div class="ed-titles">
                    <span class="ed-kicker">{format!("Page « {name}{role} »")}</span>
                    <span class="ed-title">"Grimoire de runes"</span>
                </div>
                <div class="ed-buttons">
                    <button
                        type="button"
                        class="g-secondary"
                        on:click=move |_| local.loadout.editor.set(None)
                    >
                        "Annuler"
                    </button>
                    <button type="button" class="lo-push ed-apply" on:click=move |_| apply_editor(local)>
                        "Appliquer la page"
                    </button>
                </div>
            </div>
            <div class="ed-grid">{left} {middle} {shards_column(local, tree, page)}</div>
        }
        .into_any(),
    )
}

/// Le recouvrement de l'éditeur : fermé par Échap, « Annuler » ou « Appliquer la page ».
#[component]
pub(super) fn Editor(local: Local) -> impl IntoView {
    let escape = window_event_listener(leptos::ev::keydown, move |event| {
        if local.alive()
            && event.key() == "Escape"
            && local.loadout.editor.get_untracked().is_some()
        {
            local.loadout.editor.set(None);
        }
    });
    on_cleanup(move || escape.remove());
    let open = Memo::new(move |_| local.loadout.editor.with(Option::is_some));
    move || {
        open.get().then(|| {
            let node = NodeRef::<Div>::new();
            node.on_load(move |element| {
                request_animation_frame(move || {
                    if element.is_connected() {
                        opened(&element);
                    }
                });
            });
            view! {
                <div class="ed-overlay" data-editor="" role="dialog" aria-label="Grimoire de runes" node_ref=node>
                    <svg class="ed-fx" viewBox="-400 -400 800 800" data-spin="220" aria-hidden="true">
                        <circle data-ink="1600" r="390" />
                        <path
                            data-ink="2200"
                            d="M0,-390 L229.2,315.5 L-370.9,-120.5 L370.9,-120.5 L-229.2,315.5 Z"
                        />
                    </svg>
                    {move || {
                        let tree = local.loadout.tree.get_untracked()?;
                        let page = local.loadout.editor.get()?;
                        editor_body(local, &tree, &page)
                    }}
                </div>
            }
        })
    }
}

/// L'éditeur vient de s'ouvrir : animations d'entrée, révélation circulaire, runes qui apparaissent.
fn opened(overlay: &Element) {
    motion::animate_node(overlay);
    if motion::reduced() {
        return;
    }
    let reveal = json!([
        {"clipPath": "circle(0% at 100% 34%)"},
        {"clipPath": "circle(160% at 100% 34%)"},
    ]);
    let options = json!({"duration": EDITOR_OPEN_MS, "easing": motion::ease("standard")});
    motion::animate(overlay, &reveal.to_string(), &options.to_string());
    let Ok(nodes) = overlay.query_selector_all("[data-rk]") else {
        return;
    };
    for index in 0..nodes.length() {
        let Some(node) = nodes
            .item(index)
            .and_then(|node| node.dyn_into::<Element>().ok())
        else {
            continue;
        };
        let rest = if node.class_list().contains("is-on") {
            1.0
        } else {
            0.45
        };
        let frames = json!([
            {"opacity": 0, "transform": "scale(.5)"},
            {"opacity": rest, "transform": "scale(1)"},
        ]);
        let options = json!({
            "duration": EDITOR_RUNE_MS,
            "delay": EDITOR_RUNE_DELAY_MS + f64::from(index) * EDITOR_RUNE_STEP_MS,
            "easing": motion::ease("ressort"),
            "fill": "backwards",
        });
        motion::animate(&node, &frames.to_string(), &options.to_string());
    }
}

// ---------- pages OneTricks au choix ----------

/// Ouvre les pages `OneTricks` du champion montré ; sans effet si elles le sont déjà.
pub(super) fn open_pages(local: Local) {
    let model = local.loadout;
    let Some(champion) = model.lo.with_untracked(|lo| {
        lo.as_ref()
            .filter(|lo| matches!(lo.status, Status::Ready(_)))
            .map(|lo| lo.champion)
    }) else {
        return;
    };
    if model.pages.get_untracked().is_some() || model.tree.get_untracked().is_none() {
        return;
    }
    model.pages.set(Some(Pages {
        champion,
        view: PagesStatus::Loading,
    }));
    leptos::task::spawn_local(async move {
        let data = api::draft_loadout_pages(champion).await;
        // Fermées, ou champion changé entre-temps.
        let current = local.alive()
            && model.pages.with_untracked(|pages| {
                pages
                    .as_ref()
                    .is_some_and(|pages| pages.champion == champion)
            })
            && model
                .lo
                .with_untracked(|lo| lo.as_ref().is_some_and(|lo| lo.champion == champion));
        if !current {
            return;
        }
        let view = match data {
            Ok(LoadoutPages::Ready(ready)) if !ready.pages.is_empty() => PagesStatus::Ready(ready),
            Ok(LoadoutPages::Unavailable(none)) => PagesStatus::Failed(none.reason),
            _ => PagesStatus::Failed("Pages indisponibles".to_owned()),
        };
        model.pages.set(Some(Pages { champion, view }));
    });
}

/// Choisir une page l'applique (« Modifiée à la main ») et l'envoie dans le client avec les sorts.
fn choose(local: Local, page: RunePage) {
    local.loadout.pages.set(None);
    let ready = local.loadout.lo.with_untracked(|lo| {
        lo.as_ref()
            .is_some_and(|lo| matches!(lo.status, Status::Ready(_)))
    });
    if !ready {
        // Rechargement en cours (verrouillage) : pas de sorts à envoyer.
        return;
    }
    loadout::apply_page(local, page);
    loadout::push(local);
}

/// Les colonnes des pages.
fn pages_grid(local: Local, tree: &RunesPayload, data: &PagesReady) -> impl IntoView + use<> {
    let first = &data.pages[0].page;
    let same: HashSet<i64> = std::iter::once(first.keystone)
        .chain(first.rows.iter().copied())
        .chain(first.subs.iter().copied())
        .collect();
    let columns = data
        .pages
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let share = entry.share.map_or_else(
                || "Adaptée au duel".to_owned(),
                |share| format!("{} · {} parties", pct(share), entry.games.unwrap_or(0)),
            );
            let duel = data.opponent.as_ref().map(|opponent| {
                let text = match (entry.duel_share, entry.duel_games) {
                    (Some(share), games) => format!(
                        "{} contre {opponent} · {} parties",
                        pct(share),
                        games.unwrap_or(0)
                    ),
                    (None, _) => format!("non publiée contre {opponent}"),
                };
                view! { <div class="pg-duel">{text}</div> }
            });
            let card = page_card(tree, &entry.page, None, (index > 0).then_some(&same));
            let page = entry.page.clone();
            view! {
                <div class="pg-col">
                    <div class="pg-rank">{format!("Page {}", index + 1)}</div>
                    <div class="pg-share">{share}</div>
                    {duel}
                    {card}
                    <button type="button" class="lo-push" on:click=move |_| choose(local, page.clone())>
                        "Choisir"
                    </button>
                </div>
            }
        })
        .collect_view();
    view! { <div class="pg-grid">{columns}</div> }
}

/// Le recouvrement des pages `OneTricks` : fermé par Échap, « Annuler » ou le choix d'une page.
#[component]
pub(super) fn PagesOverlay(local: Local) -> impl IntoView {
    let escape = window_event_listener(leptos::ev::keydown, move |event| {
        if local.alive() && event.key() == "Escape" && local.loadout.pages.get_untracked().is_some()
        {
            local.loadout.pages.set(None);
        }
    });
    on_cleanup(move || escape.remove());
    let open = Memo::new(move |_| local.loadout.pages.with(Option::is_some));
    move || {
        open.get().then(|| {
            let node = NodeRef::<Div>::new();
            view! {
                <div class="ed-overlay pg-overlay" role="dialog" aria-label="Pages OneTricks" node_ref=node>
                    {move || {
                        let pages = local.loadout.pages.get()?;
                        let content = pages_content(local, &pages);
                        // Les animations d'entrée de ce qui vient d'être dessiné.
                        request_animation_frame(move || {
                            if local.alive()
                                && let Some(overlay) = node.get_untracked()
                            {
                                motion::animate_node(&overlay);
                            }
                        });
                        Some(content)
                    }}
                </div>
            }
        })
    }
}

fn pages_content(local: Local, pages: &Pages) -> AnyView {
    match &pages.view {
        PagesStatus::Loading => {
            view! { <div class="lo-empty">"Lecture des pages OneTricks…"</div> }.into_any()
        }
        PagesStatus::Failed(reason) => view! {
            {pages_head(local, pages.champion, "Pages indisponibles".to_owned())}
            <div class="lo-empty">{reason.clone()}</div>
        }
        .into_any(),
        PagesStatus::Ready(data) => {
            let duel = match (&data.opponent, data.duel_games) {
                (Some(opponent), Some(games)) => format!(" · contre {opponent} · {games} parties"),
                _ => String::new(),
            };
            let title = format!("{} parties{duel}", data.games);
            let grid = local
                .loadout
                .tree
                .get_untracked()
                .map(|tree| pages_grid(local, &tree, data));
            view! {
                {pages_head(local, pages.champion, title)}
                {grid}
            }
            .into_any()
        }
    }
}

fn pages_head(local: Local, champion: u32, title: String) -> impl IntoView {
    let (name, role) = shown(local, champion);
    let role = if role.is_empty() {
        String::new()
    } else {
        format!(" {role}")
    };
    view! {
        <div class="ed-head">
            <div class="ed-titles">
                <span class="ed-kicker">{format!("Pages OneTricks · {name}{role}")}</span>
                <span class="ed-title">{title}</span>
            </div>
            <div class="ed-buttons">
                <button
                    type="button"
                    class="g-secondary"
                    on:click=move |_| local.loadout.pages.set(None)
                >
                    "Annuler"
                </button>
            </div>
        </div>
    }
}
