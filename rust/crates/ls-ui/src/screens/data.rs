//! Écran Données (`donnees.html`, `partials/donnees_etat.html`) : « Actualiser », l'ELO du scrape, la
//! progression du run, le dernier passage. Mêmes éléments et mêmes classes que le gabarit Python.
//!
//! La vue vient de la racine, qui écoute l'événement `scrape` une seule fois ([`ScrapeFeed`]) ; l'écran la
//! lit à l'ouverture et chaque commande la remplace par sa réponse. « Arrêter » n'existe pas dans l'écran
//! Python (il n'arrête que sur fermeture) : seul ajout visible de la phase 6b. Le lien « Voir la méta du
//! poste » mène à l'écran Méta.

use super::{ErrorPage, replay};
use crate::{api, transition};
use leptos::html::Main;
use leptos::prelude::*;
use ls_domain::view::{DataLane, DataView, Refusal};

/// La dernière vue de la mise à jour : la racine l'écoute, l'écran Données, le bandeau de la draft et la
/// fermeture de la fenêtre la lisent.
#[derive(Clone, Copy)]
pub(crate) struct ScrapeFeed(pub(crate) RwSignal<Option<DataView>>);

/// Une réponse de commande remplace la vue, sauf si un événement est arrivé pendant qu'elle voyageait :
/// il est plus récent qu'elle.
fn settle(feed: RwSignal<Option<DataView>>, before: Option<&DataView>, view: DataView) {
    if feed.with_untracked(|current| current.as_ref() == before) {
        feed.set(Some(view));
    }
}

/// Lance une commande de l'écran ; sa réponse remplace la vue, son refus s'affiche dans le corps.
fn command(
    feed: RwSignal<Option<DataView>>,
    notice: RwSignal<Option<String>>,
    call: impl Future<Output = Result<DataView, Refusal>> + 'static,
) {
    let before = feed.get_untracked();
    notice.set(None);
    leptos::task::spawn_local(async move {
        let reply = call.await;
        // L'écran peut avoir été quitté pendant la commande.
        if notice.is_disposed() {
            return;
        }
        match reply {
            Ok(view) => settle(feed, before.as_ref(), view),
            Err(refusal) => notice.set(Some(refusal.message)),
        }
    });
}

/// Un champ de la vue ; vide tant que la vue n'est pas arrivée.
fn field<T>(feed: RwSignal<Option<DataView>>, read: impl Fn(&DataView) -> T) -> Option<T> {
    feed.with(|view| view.as_ref().map(read))
}

/// Une barre de progression : un poste.
fn lane(lane: DataLane) -> impl IntoView {
    let failed = (lane.failed > 0).then(|| {
        view! {
            <span class="donnees-failed">
                {format!("{} échec{}", lane.failed, if lane.failed > 1 { "s" } else { "" })}
            </span>
        }
    });
    view! {
        <div class="donnees-lane">
            <span>{lane.label}</span>
            <progress value=lane.done max=lane.total></progress>
            <span class="tab">{format!("{}/{}", lane.done, lane.total)}</span>
            {failed}
            <span class="muted">{lane.current}</span>
        </div>
    }
}

/// Le panneau, monté une fois la vue arrivée : ses morceaux se mettent à jour seuls à chaque événement.
#[component]
fn Panel(feed: RwSignal<Option<DataView>>, notice: RwSignal<Option<String>>) -> impl IntoView {
    let running = move || field(feed, |view| view.running).unwrap_or(false);
    let stopping = RwSignal::new(false);
    // « Arrêter » reste grisé jusqu'à la fin du run, puis se réarme pour le suivant.
    Effect::new(move |_| {
        if !running() {
            stopping.set(false);
        }
    });
    let tiers = feed.with_untracked(|view| view.as_ref().map(|view| view.tiers.clone()));
    let chips = tiers
        .unwrap_or_default()
        .into_iter()
        .map(|(value, label)| {
            let tier = value.clone();
            view! {
                <button
                    type="button"
                    class="chip-btn"
                    class:is-on={
                        let value = value.clone();
                        move || field(feed, |view| view.tier == value).unwrap_or(false)
                    }
                    aria-pressed={
                        let value = value.clone();
                        move || field(feed, |view| view.tier == value).unwrap_or(false).to_string()
                    }
                    disabled=running
                    on:click=move |_| {
                        let tier = tier.clone();
                        command(feed, notice, async move { api::data_elo(&tier).await });
                    }
                >
                    {label}
                </button>
            }
        })
        .collect_view();

    view! {
        <section id="donnees-etat" class="panel donnees" data-rise="1">
            <div class="panel-head">
                <button
                    type="button"
                    class="btn-primary"
                    disabled=move || !field(feed, |view| view.can_start).unwrap_or(false)
                    title=move || field(feed, |view| view.reason.clone()).flatten()
                    on:click=move |_| command(feed, notice, async { api::data_refresh().await })
                >
                    "Actualiser"
                </button>
                {move || {
                    running()
                        .then(|| {
                            view! {
                                <button
                                    type="button"
                                    class="btn-ghost"
                                    disabled=move || stopping.get()
                                    on:click=move |_| {
                                        stopping.set(true);
                                        notice.set(None);
                                        leptos::task::spawn_local(async move {
                                            if let Err(refusal) = api::data_stop().await
                                                && !notice.is_disposed()
                                            {
                                                stopping.set(false);
                                                notice.set(Some(refusal.message));
                                            }
                                        });
                                    }
                                >
                                    "Arrêter"
                                </button>
                            }
                        })
                }}
            </div>
            <div class="donnees-tier" role="group" aria-label="ELO du scrape">
                <span class="muted">"ELO du scrape"</span>
                {chips}
            </div>
            {move || {
                field(feed, |view| view.reason.clone())
                    .flatten()
                    .map(|reason| view! { <p class="muted">{reason}</p> })
            }}
            {move || {
                notice
                    .get()
                    .map(|message| view! { <p class="notice" role="status">{message}</p> })
            }}
            {move || {
                field(feed, |view| view.outcome.clone())
                    .flatten()
                    .map(|outcome| {
                        let closed = matches!(outcome.kind.as_str(), "ok" | "partial");
                        view! {
                            <p class=format!("donnees-outcome donnees-{}", outcome.kind)>{outcome.text}</p>
                            {closed
                                .then(|| {
                                    view! {
                                        <p>
                                            <a
                                                class="btn-ghost"
                                                href="/meta"
                                                on:click=transition::on_click("/meta".to_owned())
                                            >
                                                "Voir la méta du poste"
                                            </a>
                                        </p>
                                    }
                                })}
                        }
                    })
            }}
            {move || {
                running()
                    .then(|| {
                        let line = field(
                                feed,
                                |view| {
                                    [Some(view.step.clone()), view.elapsed.clone(), view.eta.clone()]
                                        .into_iter()
                                        .flatten()
                                        .collect::<Vec<_>>()
                                        .join(" · ")
                                },
                            )
                            .unwrap_or_default();
                        let lanes = field(feed, |view| view.lanes.clone()).unwrap_or_default();
                        view! {
                            <p class="donnees-step">{line}</p>
                            {lanes.into_iter().map(lane).collect_view()}
                        }
                    })
            }}
            <div class="donnees-last">
                <h2>"Dernier passage"</h2>
                <p>
                    {move || {
                        field(feed, |view| format!("{} · statut {}", view.last.when, view.last.status))
                    }}
                </p>
                <p class="muted">
                    {move || {
                        field(
                            feed,
                            |view| {
                                format!(
                                    "{} matchups · {} synergies",
                                    view.last.matchups,
                                    view.last.synergies,
                                )
                            },
                        )
                    }}
                </p>
                {move || {
                    field(feed, |view| view.last.lanes.clone())
                        .unwrap_or_default()
                        .into_iter()
                        .map(|row| view! { <p class="muted">{format!("{} : {}", row.label, row.text)}</p> })
                        .collect_view()
                }}
            </div>
        </section>
    }
}

/// L'écran Données.
#[component]
pub(crate) fn Data() -> impl IntoView {
    let feed = expect_context::<ScrapeFeed>().0;
    let failure = RwSignal::new(None::<String>);
    let notice = RwSignal::new(None::<String>);
    let page = NodeRef::<Main>::new();

    let before = feed.get_untracked();
    leptos::task::spawn_local(async move {
        let reply = api::data_status().await;
        if failure.is_disposed() {
            return;
        }
        match reply {
            Ok(view) => {
                settle(feed, before.as_ref(), view);
                // Le contenu arrive après la première image : il joue ses animations d'entrée à son tour.
                replay(page);
            }
            Err(refusal) => failure.set(Some(refusal.message)),
        }
    });
    // Monté une fois la vue arrivée (la première lecture ou un événement) ; jamais remonté ensuite.
    let ready = Memo::new(move |_| feed.with(Option::is_some));

    move || match failure.get() {
        Some(detail) => view! { <ErrorPage title="Données" detail=detail /> }.into_any(),
        None => view! {
            <main class="page page-coaching page-donnees" node_ref=page>
                <header class="page-head" data-rise="1">
                    <div class="page-titles">
                        <div class="kicker">"Client · base de données"</div>
                        <h1 data-spell="1">"Données"</h1>
                    </div>
                </header>
                {move || ready.get().then(|| view! { <Panel feed=feed notice=notice /> })}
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
    fn les_scenes_de_demo_donnent_a_l_ecran_ce_qu_il_lit() {
        let scenes = [
            (include_str!("../../demo/donnees.json"), false),
            (include_str!("../../demo/donnees-en-cours.json"), true),
        ];
        for (text, running) in scenes {
            let scene: Value = serde_json::from_str(text).unwrap();
            let view: DataView =
                serde_json::from_value(scene["commands"]["data_status"].clone()).unwrap();
            assert_eq!(view.running, running);
            assert_eq!(view.tiers.len(), 9);
            assert_eq!(view.lanes.is_empty(), !running);
            // Lancer, arrêter et choisir l'ELO sont refusés en démo : absents de la scène.
            for command in ["data_refresh", "data_stop", "data_elo"] {
                assert!(scene["commands"].get(command).is_none(), "{command}");
            }
        }
    }
}
