//! L'arbre de décision du pool (`partials/pool_tree.html`), chargé après l'écran : « Calcul de l'arbre… »
//! tant que l'application calcule. Un pool inconnu (404 du Python) laisse la ligne d'attente.

use leptos::prelude::*;
use ls_domain::view::{Portrait, TreeBlind, TreeRow};

use crate::api;

/// Un portrait devant un nom, sans image si Data Dragon ne connaît pas le champion.
fn face(img: Option<String>) -> impl IntoView {
    img.map(|src| view! { <img src=api::image_url(&src) alt="" /> })
}

fn blind_row(champion: TreeBlind) -> impl IntoView {
    view! {
        <li>
            {face(champion.img)}
            <span>
                <b>{champion.name}</b>
                <span class="fine">{format!("blind {}", champion.value)}</span>
            </span>
        </li>
    }
}

fn counter_row(row: TreeRow) -> impl IntoView {
    let Portrait { name, img } = row.enemy;
    let fallback = match (row.fallback, row.fallback_value) {
        (Some(champion), Some(value)) => view! {
            {face(champion.img)}
            {champion.name}
            " "
            <span class="fine">{value}</span>
        }
        .into_any(),
        _ => "—".into_any(),
    };
    view! {
        <tr>
            <td>{face(img)}{name}</td>
            <td>{row.popularity}</td>
            <td>
                {face(row.choice.img)}{row.choice.name}" "<span class="fine">{row.value}</span>
            </td>
            <td>{fallback}</td>
        </tr>
    }
}

/// Le contenu du fragment : l'arbre, ou la raison de son absence, ou rien.
pub(in crate::screens) fn content(tree: ls_domain::view::PoolTreeView) -> AnyView {
    match (tree.t, tree.message) {
        (Some(payload), _) if !payload.blind.is_empty() => {
            let table = if payload.rows.is_empty() {
                view! { <p class="fine">"Aucun adversaire au-dessus du seuil de popularité."</p> }
                    .into_any()
            } else {
                view! {
                    <div class="tree-scroll" role="region" aria-label="Choix par vis-à-vis" tabindex="0">
                        <table class="gen-table">
                            <thead>
                                <tr>
                                    <th scope="col">"Vis-à-vis"</th>
                                    <th scope="col">"Popularité"</th>
                                    <th scope="col">"Choix"</th>
                                    <th scope="col">"Repli"</th>
                                </tr>
                            </thead>
                            <tbody>
                                {payload.rows.into_iter().map(counter_row).collect_view()}
                            </tbody>
                        </table>
                    </div>
                }
                .into_any()
            };
            view! {
                <div class="pool-tree panel">
                    <h2>"Arbre de décision"</h2>
                    <p class="fine">
                        "Connu + exposition aux picks à venir, en points. Matrices du scrape actuel, sans maîtrise."
                    </p>
                    <h3 class="gen-sous-titre">"Vis-à-vis inconnu, dans l'ordre du blind"</h3>
                    <ul class="gen-champs" aria-label="Ordre de pick vis-à-vis inconnu">
                        {payload.blind.into_iter().map(blind_row).collect_view()}
                    </ul>
                    {table}
                </div>
            }
            .into_any()
        }
        (_, Some(message)) => view! { <p class="empty">{message}</p> }.into_any(),
        _ => ().into_any(),
    }
}

/// L'arbre du pool `name` : il le demande à son montage, et ne dessine rien si l'écran a été
/// quitté entre-temps.
#[component]
pub(super) fn Tree(name: String) -> impl IntoView {
    let tree = RwSignal::new(None::<ls_domain::view::PoolTreeView>);
    leptos::task::spawn_local(async move {
        match api::pool_tree(&name).await {
            Ok(loaded) if !tree.is_disposed() => tree.set(Some(loaded)),
            Ok(_) => {}
            Err(refusal) => leptos::logging::error!("{}", refusal.message),
        }
    });
    // L'arbre remplace le panneau d'attente entier : `content` apporte son propre cadre.
    move || match tree.get() {
        Some(loaded) => content(loaded),
        None => view! {
            <section class="panel">
                <p class="fine" role="status">"Calcul de l'arbre…"</p>
            </section>
        }
        .into_any(),
    }
}
