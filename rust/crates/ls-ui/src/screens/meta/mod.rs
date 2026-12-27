//! Écran Méta du poste (`meta_poste.html`) : les matrices de dépendance entre postes, l'histogramme des
//! tirages, l'ordre de pick conseillé et, à côté, le panneau du pool du poste et du générateur
//! ([`aside`]). Mêmes éléments et mêmes classes que le gabarit Python.
//!
//! Le poste vient de `?poste=` (un poste valide est mémorisé par l'application) ; chaque action du
//! panneau le remplace par la réponse de sa commande, qui porte la note ou le refus.

mod aside;

use super::{ErrorPage, replay};
use crate::{api, transition};
use aside::{Aside, Panel};
use leptos::html::Main;
use leptos::prelude::*;
use leptos_router::components::Redirect;
use leptos_router::hooks::use_query_map;
use ls_domain::Role;
use ls_domain::view::{MetaColumn, MetaMatrix, MetaPick, MetaView};

type Feed = RwSignal<Option<MetaView>>;

/// Les anciennes adresses `/blindabilite` et `/pool/suggestions` : redirection vers `/meta`, avec le poste
/// s'il est valide.
fn redirect_target(poste: Option<&str>) -> String {
    match poste.filter(|poste| poste.parse::<Role>().is_ok()) {
        Some(poste) => format!("/meta?poste={poste}"),
        None => "/meta".to_owned(),
    }
}

/// Redirige vers l'écran Méta du poste.
#[component]
pub(crate) fn MetaRedirect() -> impl IntoView {
    let query = use_query_map();
    let target = query.with_untracked(|query| redirect_target(query.get("poste").as_deref()));
    view! { <Redirect path=target /> }
}

/// Une matrice de dépendance : une ligne et une colonne par poste.
fn matrix(matrix: MetaMatrix, caption: &'static str) -> impl IntoView {
    let heads = matrix
        .columns
        .into_iter()
        .map(|head| view! { <th scope="col" class:is-mine=head.mine>{head.label}</th> })
        .collect_view();
    let rows = matrix
        .rows
        .into_iter()
        .map(|row| {
            let cells = row
                .cells
                .into_iter()
                .map(|cell| match cell {
                    Some(cell) => {
                        let class = format!(
                            "tab {}{}",
                            cell.tone,
                            if cell.mine { " is-mine" } else { "" }
                        );
                        view! {
                            <td class=class style=format!("--a: {}", cell.alpha) title=cell.title>
                                {cell.text}
                            </td>
                        }
                        .into_any()
                    }
                    None => view! { <td class="off"></td> }.into_any(),
                })
                .collect_view();
            view! {
                <tr>
                    <th scope="row" class:is-mine=row.mine>{row.label}</th>
                    {cells}
                </tr>
            }
        })
        .collect_view();
    view! {
        <table class="role-matrix">
            <caption class="sr-only">{caption}</caption>
            <thead>
                <tr>
                    <th></th>
                    {heads}
                </tr>
            </thead>
            <tbody>{rows}</tbody>
        </table>
    }
}

/// Les deux lignes de l'ordre de pick conseillé, bleu puis rouge.
fn pick_lines(picks: &[MetaPick]) -> impl IntoView + use<> {
    [("blue", "Bleu"), ("red", "Rouge")]
        .into_iter()
        .map(|(side, label)| {
            let items = picks
                .iter()
                .filter(|pick| pick.side == side)
                .map(|pick| {
                    view! { <li class:is-mine=pick.mine>{format!("{}. {}", pick.slot, pick.label)}</li> }
                })
                .collect_view();
            view! {
                <div class="pick-line">
                    <span class="pick-side">{label}</span>
                    <ol class="pick-order">{items}</ol>
                </div>
            }
        })
        .collect_view()
}

/// Les colonnes de l'histogramme : les portraits des champions, empilés.
fn histogram(columns: Vec<MetaColumn>) -> impl IntoView {
    columns
        .into_iter()
        .map(|column| {
            let champions = column
                .champions
                .into_iter()
                .map(|champion| {
                    let title = format!("{} {} pp", champion.name, champion.value);
                    if let Some(src) = champion.img {
                        view! {
                            <img
                                class:is-mine=champion.mine
                                src=api::image_url(&src)
                                alt=champion.name
                                title=title
                                loading="lazy"
                            />
                        }
                        .into_any()
                    } else {
                        let short: String = champion.name.chars().take(2).collect();
                        view! { <span class:is-mine=champion.mine title=title>{short}</span> }
                            .into_any()
                    }
                })
                .collect_view();
            view! {
                <div class=format!("draw-col {}", column.tone)>
                    <div class="draw-stack">{champions}</div>
                    <div class="draw-tick tab">{column.label}</div>
                </div>
            }
        })
        .collect_view()
}

/// Les deux panneaux de la page : les matrices et l'histogramme.
fn panels(view: MetaView) -> impl IntoView {
    if view.empty {
        return view! {
            <p class="empty">
                "Pas encore assez de matchups : lance une mise à jour depuis l'écran Données."
            </p>
        }
        .into_any();
    }
    let matchups = view.matchups.map(|m| {
        matrix(
            m,
            "Dépendance de chaque poste aux adversaires de chaque poste",
        )
    });
    let synergies = view.synergies.map(|m| {
        let table = matrix(m, "Dépendance de chaque poste aux alliés de chaque poste");
        view! {
            <div>
                <h3>"Alliés"</h3>
                {table}
            </div>
        }
    });
    view! {
        <section class="panel" data-fade="1" data-delay="100">
            <div class="panel-head">
                <h2>"Qui dépend de qui"</h2>
                <span class="muted">"écart à la moyenne de la ligne"</span>
            </div>
            <div class="role-matrices">
                <div>
                    <h3>"Adversaires"</h3>
                    {matchups}
                </div>
                {synergies}
            </div>
            <p class="fine">
                "Ligne : ton poste. Colonne : l'autre poste. Une case verte compte plus que la moyenne de ta ligne. Sa dispersion en points de winrate s'affiche au survol. Le signal des alliés est faible : n'y lis que les grandes cases, comme bot-support ou jungle-mid."
            </p>
            <p class="fine">"Cases entourées : ton poste."</p>
        </section>
        <section class="panel" data-fade="1" data-delay="180">
            <div class="panel-head">
                <h2>"Contre-piqué ou contre-pick"</h2>
            </div>
            <div
                class="draw-chart"
                role="img"
                aria-label="Distribution des champions selon le winrate gagné ou perdu sur les adversaires rencontrés"
            >
                {histogram(view.histogram)}
            </div>
            <p class="fine">
                "Points de winrate gagnés ou perdus sur les adversaires réellement rencontrés, par rapport à ceux de la méta. À gauche, le champion se fait plutôt contrer ; à droite, il est plutôt pris en contre-pick."
            </p>
            <p class="fine">"Anneau : ton pool."</p>
        </section>
    }
    .into_any()
}

/// Le corps de l'écran : en-tête, ordre de pick, matrices et panneau.
fn body(view: MetaView, panel: Panel) -> impl IntoView {
    let chips = view
        .lanes
        .iter()
        .map(|lane| {
            let path = format!("/meta?poste={}", lane.key);
            view! {
                <a
                    class="role-chip"
                    style="--hue: 55"
                    href=path.clone()
                    aria-current=lane.on.then_some("true")
                    on:click=transition::on_click(path)
                >
                    {lane.label.clone()}
                </a>
            }
        })
        .collect_view();
    let picks = (!view.picks.is_empty()).then(|| {
        view! {
            <section class="pick-seq" aria-label="Ordre de pick conseillé" data-fade="1" data-delay="60">
                {pick_lines(&view.picks)}
                <p class="fine">
                    "Ordre calculé sur les matrices du scrape actuel, sans bans. Pick en surbrillance : ton poste."
                </p>
            </section>
        }
    });
    view! {
        <header class="page-head" data-rise="1">
            <div class="page-titles">
                <div class="kicker">"Coaching · matrices et pool"</div>
                <h1 data-spell="1">"Méta du poste"</h1>
            </div>
            <nav class="chips" aria-label="Poste">
                {chips}
            </nav>
        </header>
        {picks}
        <div class="meta-grid">
            <div class="meta-main">{panels(view)}</div>
            <aside id="meta-aside" aria-label="Pool du poste et générateur">
                <Aside panel=panel />
            </aside>
        </div>
    }
}

/// L'écran Méta du poste.
#[component]
pub(crate) fn Meta() -> impl IntoView {
    let query = use_query_map();
    let feed: Feed = RwSignal::new(None);
    let panel = Panel::new();
    let failure = RwSignal::new(None::<String>);
    let page = NodeRef::<Main>::new();
    // Chaque adresse relit l'écran ; une réponse qui arrive après une autre adresse est ignorée.
    let asked = StoredValue::new(0_u32);
    Effect::new(move |_| {
        transition::track_revisits();
        let poste = query.with(|query| query.get("poste"));
        let ticket = asked.get_value() + 1;
        asked.set_value(ticket);
        leptos::task::spawn_local(async move {
            let reply = api::meta_view(poste.as_deref()).await;
            if feed.is_disposed() || asked.try_get_value() != Some(ticket) {
                return;
            }
            match reply {
                Ok(view) => {
                    if failure.with_untracked(Option::is_some) {
                        failure.set(None);
                    }
                    panel.put(view.aside.clone());
                    feed.set(Some(view));
                    // Le contenu arrive après la première image : il joue ses animations d'entrée.
                    replay(page);
                }
                Err(refusal) => failure.set(Some(refusal.message)),
            }
        });
    });

    move || match failure.get() {
        Some(detail) => view! { <ErrorPage title="Méta du poste" detail=detail /> }.into_any(),
        None => view! {
            <main class="page page-client page-coaching page-meta" node_ref=page>
                {move || feed.get().map(|view| body(view, panel))}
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
        let scene: Value = serde_json::from_str(include_str!("../../../demo/meta.json")).unwrap();
        let commands = &scene["commands"];
        let view: MetaView = serde_json::from_value(commands["meta_view"].clone()).unwrap();
        assert!(!view.empty && view.matchups.is_some());
        assert_eq!(view.lanes.iter().filter(|lane| lane.on).count(), 1);
        assert_eq!(view.picks.len(), 10);
        assert!(view.histogram.len() > 3);
        // Le panneau montre le pool du poste, sa carte à glisser et le pool généré.
        assert!(view.aside.pool.is_some() && view.aside.card.is_some());
        assert!(view.aside.generated.is_some());
        // Les actions sont refusées en démo : absentes de la scène.
        assert!(commands.get("meta_take").is_none());
    }

    #[test]
    fn les_anciennes_adresses_gardent_un_poste_valide() {
        assert_eq!(redirect_target(Some("middle")), "/meta?poste=middle");
        assert_eq!(redirect_target(Some("mid")), "/meta");
        assert_eq!(redirect_target(None), "/meta");
    }
}
