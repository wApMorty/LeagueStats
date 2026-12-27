//! Écran Stratégies (`strategies.html`, `partials/strategies_body.html`) : la stratégie active, la liste des
//! stratégies, les poids de celle qui est ouverte. Mêmes éléments et mêmes classes que le gabarit Python.
//!
//! La stratégie ouverte vient de `?nom=` ; chaque action remplace le corps de l'écran par la réponse de la
//! commande, qui porte la note ou le refus (comme le fragment `htmx` du Python) : champs remis à l'état
//! enregistré, copie vidée.

use std::collections::HashMap;

use leptos::html::{Input, Main};
use leptos::prelude::*;
use leptos_router::hooks::use_query_map;
use ls_domain::view::{StrategiesView, StrategyItem, StrategyLimits, StrategyOpen};

use super::{ErrorPage, replay};
use crate::{api, transition};

/// L'écran et sa génération : chaque réponse en change, ce qui reconstruit le corps (le fragment du
/// Python est remplacé tel quel).
type Feed = RwSignal<Option<(u32, StrategiesView)>>;

/// L'état de l'écran : la réponse, la note, et le numéro de la dernière lecture de l'adresse (une réponse
/// d'action arrivée après une autre lecture est ignorée).
#[derive(Clone, Copy)]
struct Screen {
    feed: Feed,
    notice: RwSignal<Option<String>>,
    asked: StoredValue<u32>,
}

/// L'explication de l'arbre, qui n'a pas de poids.
const TREE_TEXT: &str = "Connu + exposition : la valeur sur la draft posée (duels, synergies, autres lanes), plus le pire counter attendu des lanes ennemies pas encore choisies. Matrices seules, sans maîtrise. Les % de victoire ne changent pas.";

impl Screen {
    /// Pose une réponse : la note, et un corps neuf.
    fn show(self, view: StrategiesView) {
        self.notice.set(view.notice.clone());
        self.feed.update(|feed| {
            let generation = feed.as_ref().map_or(0, |(generation, _)| generation + 1);
            *feed = Some((generation, view));
        });
    }

    /// Lance une action ; la réponse remplace l'écran, un refus de la commande s'affiche en note.
    fn edit(self, action: &'static str, name: String, form: HashMap<String, String>) {
        let ticket = self.asked.get_value();
        leptos::task::spawn_local(async move {
            let reply = api::strategy_edit(action, &name, &form).await;
            // L'écran peut avoir été quitté, ou une autre stratégie ouverte, pendant la commande.
            if self.feed.is_disposed() || self.asked.try_get_value() != Some(ticket) {
                return;
            }
            match reply {
                Ok(view) => self.show(view),
                Err(refusal) => self.notice.set(Some(refusal.message)),
            }
        });
    }
}

/// Adresse d'une stratégie : `/strategies?nom=…`.
fn path_of(name: &str) -> String {
    let name = String::from(js_sys::encode_uri_component(name));
    format!("/strategies?nom={name}")
}

/// Les boutons de la stratégie ouverte : la choisir, la supprimer, la dupliquer.
fn actions(screen: Screen, s: &StrategyOpen, limits: &StrategyLimits) -> impl IntoView + use<> {
    let name = s.name.clone();
    let choose = (!s.active).then(|| {
        let name = name.clone();
        view! {
            <button
                type="button"
                class="btn-primary"
                on:click=move |_| screen.edit("actif", name.clone(), HashMap::new())
            >
                "Utiliser en draft"
            </button>
        }
    });
    let delete = s.editable.then(|| {
        let name = name.clone();
        view! {
            <button
                type="button"
                class="btn-ghost btn-danger"
                on:click=move |_| {
                    let ask = format!("Supprimer la stratégie « {name} » ?");
                    let sure = web_sys::window()
                        .and_then(|window| window.confirm_with_message(&ask).ok())
                        .unwrap_or(false);
                    if sure {
                        screen.edit("supprimer", name.clone(), HashMap::new());
                    }
                }
            >
                "Supprimer"
            </button>
        }
    });
    let copy = (!s.tree).then(|| {
        let input = NodeRef::<Input>::new();
        let name = name.clone();
        view! {
            <form
                class="pool-new"
                on:submit=move |event| {
                    event.prevent_default();
                    let Some(field) = input.get_untracked() else { return };
                    let form = HashMap::from([("nom".to_owned(), field.value())]);
                    screen.edit("dupliquer", name.clone(), form);
                }
            >
                <input
                    node_ref=input
                    name="nom"
                    maxlength=limits.name_max.to_string()
                    placeholder="Nom de la copie"
                    aria-label="Nom de la copie"
                    required
                />
                <button type="submit" class="btn-ghost">
                    "Dupliquer"
                </button>
            </form>
        }
    });
    view! { <div class="pool-actions">{choose} {copy} {delete}</div> }
}

/// Le formulaire des poids d'une stratégie perso : un curseur par terme, le mode, « Enregistrer ».
fn weights_form(
    screen: Screen,
    s: &StrategyOpen,
    limits: &StrategyLimits,
) -> impl IntoView + use<> {
    let fields: Vec<(String, RwSignal<String>)> = s
        .weights
        .iter()
        .map(|w| (w.key.clone(), RwSignal::new(w.value.to_string())))
        .collect();
    let search = RwSignal::new(s.search);
    let sliders = s
        .weights
        .iter()
        .zip(&fields)
        .map(|(w, (_, value))| {
            let (value, shown) = (*value, RwSignal::new(w.text.clone()));
            view! {
                <label class="strat-weight">
                    <span>{w.label.clone()}</span>
                    <input
                        type="range"
                        name=w.key.clone()
                        min="0"
                        max=limits.weight_max.to_string()
                        step=limits.weight_step.to_string()
                        on:input=move |event| {
                            let text = event_target_value(&event);
                            value.set(text.clone());
                            shown.set(text);
                        }
                        value=w.value.to_string()
                    />
                    <output>{move || shown.get()}</output>
                </label>
            }
        })
        .collect_view();
    let name = s.name.clone();
    view! {
        <form
            class="strat-form"
            on:submit=move |event| {
                event.prevent_default();
                let mut form: HashMap<String, String> = fields
                    .iter()
                    .map(|(key, value)| (key.clone(), value.get_untracked()))
                    .collect();
                if search.get_untracked() {
                    form.insert("search".to_owned(), "1".to_owned());
                }
                screen.edit("modifier", name.clone(), form);
            }
        >
            {sliders} <label class="strat-search">
                <input
                    type="checkbox"
                    name="search"
                    value="1"
                    prop:checked=s.search
                    on:change=move |event| search.set(event_target_checked(&event))
                />
                " Anticiper le vis-à-vis"
            </label> <button type="submit" class="btn-primary">
                "Enregistrer"
            </button>
        </form>
    }
}

/// Le panneau de la stratégie ouverte : en-tête, actions, poids.
fn detail(
    screen: Screen,
    help: &str,
    limits: &StrategyLimits,
    s: &StrategyOpen,
) -> impl IntoView + use<> {
    let active = s
        .active
        .then(|| view! { " · "<span class="badge">"Active"</span> });
    let system = s
        .system
        .then(|| view! { " · "<span class="badge">"Système"</span> });
    let buttons = actions(screen, s, limits);
    let body = if s.tree {
        view! { <p class="fine">{TREE_TEXT}</p> }.into_any()
    } else if s.editable {
        weights_form(screen, s, limits).into_any()
    } else {
        let rows = s
            .weights
            .iter()
            .map(|w| {
                view! {
                    <p class="strat-weight">
                        <span>{w.label.clone()}</span>
                        <output>{w.text.clone()}</output>
                    </p>
                }
            })
            .collect_view();
        let mode = if s.search {
            "Anticipe le vis-à-vis."
        } else {
            "Calcul immédiat."
        };
        view! {
            <div class="strat-weights">{rows}</div>
            <p class="fine">{format!("Stratégie système, en lecture seule. {mode}")}</p>
        }
        .into_any()
    };
    view! {
        <section class="panel">
            <div class="panel-head">
                <h2>{s.name.clone()}</h2>
                <span class="muted">{s.mode.clone()}{active}{system}</span>
            </div>
            <p class="fine">{help.to_owned()}</p>
            {buttons} {body}
        </section>
    }
}

/// La liste « Mes stratégies ».
fn list(items: Vec<StrategyItem>) -> impl IntoView {
    items
        .into_iter()
        .map(|item| {
            let path = path_of(&item.name);
            let system = item.system.then_some(" · système");
            let badge = item
                .active
                .then(|| view! { <span class="badge">"Active"</span> });
            view! {
                <a
                    class="friend"
                    class:is-me=item.open
                    role="listitem"
                    href=path.clone()
                    on:click=transition::on_click(path)
                >
                    <span class="friend-text">
                        <b>{item.name}</b>
                        <span class="muted">{item.mode}{system}</span>
                    </span>
                    {badge}
                </a>
            }
        })
        .collect_view()
}

/// Le corps de l'écran, tel que le remplace chaque action.
fn body(screen: Screen, view: StrategiesView) -> impl IntoView {
    let line = format!("{} / {} stratégies", view.count, view.limits.max_count);
    let panel = detail(screen, &view.help, &view.limits, &view.selected);
    view! {
        <p class="fine">"Active : "<b>{view.active}</b>" · "{line}</p>
        <div class="cols">
            <div class="main">{panel}</div>
            <aside class="side">
                <section class="panel">
                    <div class="panel-head">
                        <h2>"Mes stratégies"</h2>
                    </div>
                    <div role="list">{list(view.strategies)}</div>
                </section>
            </aside>
        </div>
    }
}

/// L'écran Stratégies.
#[component]
pub(crate) fn Strategies() -> impl IntoView {
    let query = use_query_map();
    let screen = Screen {
        feed: RwSignal::new(None),
        notice: RwSignal::new(None),
        asked: StoredValue::new(0_u32),
    };
    let failure = RwSignal::new(None::<String>);
    let page = NodeRef::<Main>::new();
    // Chaque adresse relit l'écran ; une réponse qui arrive après une autre adresse est ignorée.
    Effect::new(move |_| {
        transition::track_revisits();
        let nom = query.with(|query| query.get("nom"));
        let ticket = screen.asked.get_value() + 1;
        screen.asked.set_value(ticket);
        leptos::task::spawn_local(async move {
            let reply = api::strategies_view(nom.as_deref()).await;
            if screen.feed.is_disposed() || screen.asked.try_get_value() != Some(ticket) {
                return;
            }
            match reply {
                Ok(view) => {
                    if failure.with_untracked(Option::is_some) {
                        failure.set(None);
                    }
                    screen.show(view);
                    // Le contenu arrive après la première image : il joue ses animations d'entrée.
                    replay(page);
                }
                Err(refusal) => failure.set(Some(refusal.message)),
            }
        });
    });

    move || match failure.get() {
        Some(detail) => view! { <ErrorPage title="Stratégies" detail=detail /> }.into_any(),
        None => view! {
            <main class="page page-client page-strategies" node_ref=page>
                <header class="page-head" data-rise="1">
                    <div class="page-titles">
                        <div class="kicker">"Partie · la stratégie active sert à la draft"</div>
                        <h1 data-spell="1">"Stratégies"</h1>
                    </div>
                </header>
                <div data-fade="1" data-delay="100">
                    <div id="strategies-body">
                        {move || {
                            screen
                                .notice
                                .get()
                                .map(|text| view! { <p class="notice" role="status">{text}</p> })
                        }}
                        <For
                            each=move || screen.feed.get()
                            key=|(generation, _)| *generation
                            children=move |(_, view)| body(screen, view)
                        />
                    </div>
                </div>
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
            serde_json::from_str(include_str!("../../demo/strategies.json")).unwrap();
        let commands = &scene["commands"];
        let view: StrategiesView =
            serde_json::from_value(commands["strategies_view"].clone()).unwrap();
        assert!(view.selected.editable && view.selected.active);
        assert_eq!(view.count, view.strategies.len());
        assert_eq!(view.strategies.iter().filter(|s| s.open).count(), 1);
        // Les actions sont refusées en démo : absentes de la scène.
        assert!(commands.get("strategy_edit").is_none());
    }
}
