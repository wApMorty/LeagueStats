//! Écran Pool (`pool.html`, `partials/pool_body.html`) : le pool par défaut, le pool de chaque poste, la
//! liste des pools, la grille de champions du pool ouvert et son arbre de décision. Mêmes éléments et mêmes
//! classes que le gabarit Python.
//!
//! Le pool ouvert vient de `?nom=` ; chaque action remplace le corps de l'écran par la réponse de la
//! commande, qui porte la note ou le refus (comme le fragment `htmx` du Python). Le lien « Méta du poste »
//! mène à l'écran Méta, au poste du pool.

pub(super) mod tree;

use super::{ErrorPage, replay};
use crate::{api, transition};
use leptos::html::{Input, Main};
use leptos::prelude::*;
use leptos_router::hooks::use_query_map;
use ls_domain::view::{PoolChampion, PoolDetail, PoolRole, PoolView};
use tree::Tree;

type Feed = RwSignal<Option<PoolView>>;

/// « 3 champions » : le pluriel de l'écran (`"s" if size > 1`).
fn count(size: usize) -> String {
    format!("{size} champion{}", if size > 1 { "s" } else { "" })
}

/// Adresse d'un pool : `/pool?nom=…`.
fn path_of(name: &str) -> String {
    let name = String::from(js_sys::encode_uri_component(name));
    format!("/pool?nom={name}")
}

/// Lance une édition ; la réponse remplace l'écran, un refus de la commande s'affiche en note.
fn edit(feed: Feed, action: &'static str, name: String, arg: String) {
    leptos::task::spawn_local(async move {
        let reply = api::pool_edit(action, &name, &arg).await;
        // L'écran peut avoir été quitté pendant la commande.
        if feed.is_disposed() {
            return;
        }
        match reply {
            Ok(fresh) => feed.set(Some(fresh)),
            Err(refusal) => feed.update(|view| {
                if let Some(view) = view {
                    view.notice = Some(refusal.message);
                }
            }),
        }
    });
}

/// La ligne « Par défaut : … · Top : … ».
fn summary(view: &PoolView) -> impl IntoView + use<> {
    let roles = view
        .roles
        .iter()
        .map(|role| {
            let pool = match &role.pool {
                None => view! { <b>"aucun"</b> }.into_any(),
                Some(name) => {
                    let note = match role.source.as_str() {
                        "défaut" => " (défaut)",
                        "système" => " (pool système)",
                        _ => "",
                    };
                    view! {
                        <b>{name.clone()}</b>
                        {note}
                    }
                    .into_any()
                }
            };
            view! { {format!(" · {} : ", role.label)}{pool} }
        })
        .collect_view();
    let active = view.active.clone().unwrap_or_else(|| "aucun".to_owned());
    view! {
        <p class="fine">"Par défaut : "<b>{active}</b>{roles}</p>
    }
}

/// Une saisie de nom (créer, dupliquer) : le formulaire envoie sa valeur à `action`.
#[component]
fn NameForm(
    feed: Feed,
    action: &'static str,
    name: String,
    placeholder: &'static str,
    submit: &'static str,
) -> impl IntoView {
    let input = NodeRef::<Input>::new();
    view! {
        <form
            class="pool-new"
            on:submit=move |event| {
                event.prevent_default();
                let Some(field) = input.get_untracked() else { return };
                let typed = field.value();
                // Leptos garde le champ d'une réponse à l'autre : il se vide ici, comme le fragment du Python.
                field.set_value("");
                edit(feed, action, name.clone(), typed);
            }
        >
            <input node_ref=input name="arg" placeholder=placeholder aria-label=placeholder required />
            <button type="submit" class="btn-ghost">
                {submit}
            </button>
        </form>
    }
}

/// Des puces de champions : cliquables dans un pool à soi, seulement les membres dans un pool système.
fn grid(
    feed: Feed,
    name: &str,
    editable: bool,
    champions: Vec<PoolChampion>,
) -> impl IntoView + use<> {
    champions
        .into_iter()
        .filter_map(|champion| {
            if editable {
                let (name, action, arg) = (
                    name.to_owned(),
                    if champion.on { "retirer" } else { "ajouter" },
                    champion.name.clone(),
                );
                Some(
                    view! {
                        <button
                            type="button"
                            role="listitem"
                            class="chip-btn"
                            class:is-on=champion.on
                            aria-pressed=champion.on.to_string()
                            on:click=move |_| edit(feed, action, name.clone(), arg.clone())
                        >
                            {champion.name}
                        </button>
                    }
                    .into_any(),
                )
            } else {
                champion.on.then(|| {
                    view! {
                        <span role="listitem" class="chip-btn is-on">
                            {champion.name}
                        </span>
                    }
                    .into_any()
                })
            }
        })
        .collect_view()
}

/// Les champions du pool, puis ceux à ajouter ; un pool système ne se modifie pas.
fn champions(
    feed: Feed,
    name: &str,
    editable: bool,
    champions: Vec<PoolChampion>,
) -> impl IntoView + use<> {
    let (members, others): (Vec<_>, Vec<_>) =
        champions.into_iter().partition(|champion| champion.on);
    let members = grid(feed, name, editable, members);
    let rest = if editable {
        let others = grid(feed, name, true, others);
        view! {
            <h3 class="gen-sous-titre">"Ajouter un champion"</h3>
            <div class="pool-grid pool-add" role="list" aria-label="Champions à ajouter">
                {others}
            </div>
        }
        .into_any()
    } else {
        view! { <p class="fine">"Pool système : duplique-le pour choisir tes champions."</p> }
            .into_any()
    };
    view! {
        <h3 class="gen-sous-titre">"Dans le pool"</h3>
        <div class="pool-grid" role="list" aria-label="Champions du pool">
            {members}
        </div>
        {rest}
    }
}

/// Le lien « Méta du poste » d'un pool à soi : au premier poste où le pool est désigné, sinon où il est
/// résolu.
fn meta_link(name: &str, roles: &[PoolRole], pool: &PoolDetail) -> Option<impl IntoView + use<>> {
    let lane = pool.roles_on.first().cloned().or_else(|| {
        roles
            .iter()
            .find(|role| role.pool.as_deref() == Some(name))
            .map(|role| role.lane.clone())
    });
    lane.filter(|_| pool.editable).map(|lane| {
        let path = format!("/meta?poste={lane}");
        view! {
            <a class="btn-ghost" href=path.clone() on:click=transition::on_click(path)>
                "Méta du poste"
            </a>
        }
    })
}

/// Le panneau du pool ouvert : en-tête, actions, postes et grille de champions.
fn detail(feed: Feed, roles: &[PoolRole], pool: PoolDetail) -> impl IntoView + use<> {
    let name = pool.name.clone();
    let badges = roles
        .iter()
        .filter(|role| pool.roles_on.contains(&role.lane))
        .map(|role| view! { " "<span class="badge">{role.label.clone()}</span> })
        .collect_view();
    let default_badge = pool
        .active
        .then(|| view! { " · "<span class="badge">"Défaut"</span> });
    let default_button = (!pool.active).then(|| {
        let name = name.clone();
        view! {
            <button
                type="button"
                class="btn-primary"
                on:click=move |_| edit(feed, "actif", name.clone(), String::new())
            >
                "Pool par défaut"
            </button>
        }
    });
    let meta = meta_link(&name, roles, &pool);
    let delete = pool.editable.then(|| {
        let name = name.clone();
        view! {
            <button
                type="button"
                class="btn-ghost btn-danger"
                on:click=move |_| {
                    let ask = format!("Supprimer le pool « {name} » ?");
                    let sure = web_sys::window()
                        .and_then(|window| window.confirm_with_message(&ask).ok())
                        .unwrap_or(false);
                    if sure {
                        edit(feed, "supprimer", name.clone(), String::new());
                    }
                }
            >
                "Supprimer"
            </button>
        }
    });
    let lanes = roles
        .iter()
        .map(|role| {
            let on = pool.roles_on.contains(&role.lane);
            let (name, lane) = (name.clone(), role.lane.clone());
            view! {
                <button
                    type="button"
                    class="chip-btn"
                    class:is-on=on
                    aria-pressed=on.to_string()
                    on:click=move |_| edit(feed, "role", name.clone(), lane.clone())
                >
                    {role.label.clone()}
                </button>
            }
        })
        .collect_view();
    let champions = champions(feed, &name, pool.editable, pool.champions);
    let description = (!pool.description.is_empty())
        .then(|| view! { <p class="muted">{pool.description.clone()}</p> });
    view! {
        <section class="panel">
            <div class="panel-head">
                <h2>{pool.name.clone()}</h2>
                <span class="muted">{count(pool.size)}{default_badge}{badges}</span>
            </div>
            {description}
            <div class="pool-actions">
                {default_button} {meta}
                <NameForm
                    feed=feed
                    action="dupliquer"
                    name=name.clone()
                    placeholder="Nom de la copie"
                    submit="Dupliquer"
                /> {delete}
            </div>
            <h3 class="gen-sous-titre" id="pool-roles-label">
                "Utiliser pour le poste"
            </h3>
            <div class="pool-grid" role="group" aria-labelledby="pool-roles-label">
                {lanes}
            </div>
            {champions}
        </section>
        <Tree name=name />
    }
}

/// Le corps de l'écran, tel que le remplace chaque action.
fn body(feed: Feed, view: PoolView) -> impl IntoView {
    let notice = view
        .notice
        .clone()
        .map(|text| view! { <p class="notice" role="status">{text}</p> });
    let line = summary(&view);
    let main = match view.selected {
        Some(pool) => detail(feed, &view.roles, pool).into_any(),
        None => view! { <p class="empty">"Aucun pool."</p> }.into_any(),
    };
    let list = view
        .pools
        .into_iter()
        .map(|pool| {
            let path = path_of(&pool.name);
            let system = pool.system.then_some(" · système");
            let badge = pool
                .active
                .then(|| view! { <span class="badge">"Défaut"</span> });
            let labels = pool
                .roles
                .into_iter()
                .map(|label| view! { <span class="badge">{label}</span> })
                .collect_view();
            view! {
                <a
                    class="friend"
                    class:is-me=pool.open
                    role="listitem"
                    href=path.clone()
                    on:click=transition::on_click(path)
                >
                    <span class="friend-text">
                        <b>{pool.name}</b>
                        <span class="muted">{count(pool.size)}{system}</span>
                    </span>
                    {badge}
                    {labels}
                </a>
            }
        })
        .collect_view();
    view! {
        <div id="pool-body">
            {notice} {line} <div class="cols">
                <div class="main">{main}</div>
                <aside class="side">
                    <section class="panel">
                        <div class="panel-head">
                            <h2>"Mes pools"</h2>
                        </div>
                        <div role="list">{list}</div>
                        <NameForm
                            feed=feed
                            action="creer"
                            name=String::new()
                            placeholder="Nouveau pool"
                            submit="Créer"
                        />
                    </section>
                </aside>
            </div>
        </div>
    }
}

/// L'écran Pool.
#[component]
pub(crate) fn Pool() -> impl IntoView {
    let query = use_query_map();
    let feed: Feed = RwSignal::new(None);
    let failure = RwSignal::new(None::<String>);
    let page = NodeRef::<Main>::new();
    // Chaque adresse relit l'écran ; une réponse qui arrive après une autre adresse est ignorée.
    let asked = StoredValue::new(0_u32);
    Effect::new(move |_| {
        transition::track_revisits();
        let nom = query.with(|query| query.get("nom"));
        let ticket = asked.get_value() + 1;
        asked.set_value(ticket);
        leptos::task::spawn_local(async move {
            let reply = api::pool_view(nom.as_deref()).await;
            if feed.is_disposed() || asked.try_get_value() != Some(ticket) {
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
        Some(detail) => view! { <ErrorPage title="Pool" detail=detail /> }.into_any(),
        None => view! {
            <main class="page page-client page-pool" node_ref=page>
                <header class="page-head" data-rise="1">
                    <div class="page-titles">
                        <div class="kicker">"Partie · appliqué dès la prochaine draft"</div>
                        <h1 data-spell="1">"Pool"</h1>
                    </div>
                </header>
                <div data-fade="1" data-delay="100">
                    {move || feed.get().map(|view| body(feed, view))}
                </div>
            </main>
        }
        .into_any(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_domain::view::PoolTreeView;
    use serde_json::Value;

    use super::*;

    #[test]
    fn la_scene_de_demo_donne_a_l_ecran_ce_qu_il_lit() {
        let scene: Value = serde_json::from_str(include_str!("../../../demo/pool.json")).unwrap();
        let commands = &scene["commands"];
        let view: PoolView = serde_json::from_value(commands["pool_view"].clone()).unwrap();
        let open = view.selected.unwrap();
        assert!(open.editable && open.size > 1);
        assert_eq!(view.pools.iter().filter(|pool| pool.open).count(), 1);
        let tree: PoolTreeView = serde_json::from_value(commands["pool_tree"].clone()).unwrap();
        assert!(!tree.t.unwrap().blind.is_empty());
        // Les éditions sont refusées en démo : absentes de la scène.
        assert!(commands.get("pool_edit").is_none());
    }

    #[test]
    fn le_pluriel_et_l_adresse_suivent_le_gabarit() {
        assert_eq!(count(1), "1 champion");
        assert_eq!(count(0), "0 champion");
        assert_eq!(count(5), "5 champions");
    }
}
