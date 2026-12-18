//! Écran Progression (`progression.html`) : la grille du poste (toi, norme, objectif, tendance, verdict), un
//! bandeau de postes, l'échantillon et les schémas. Mêmes éléments, classes et attributs `data-*` que le
//! gabarit Python ; le poste vient de `?role=`.

use leptos::html::Main;
use leptos::prelude::*;
use leptos_router::hooks::use_query_map;
use ls_domain::view::{PatternLine, ProgressRow, ProgressionView, RoleChip};

use super::{ErrorPage, replay};
use crate::{api, transition};

/// Le poids d'une métrique principale, d'après le gabarit.
const MAIN_WEIGHT: &str = "●●";

/// Les postes du bandeau.
fn chips(chips: Vec<RoleChip>) -> impl IntoView {
    chips
        .into_iter()
        .map(|chip| {
            let path = format!("/progression?role={}", chip.key);
            view! {
                <a
                    class="role-chip"
                    style=format!("--hue: {}", chip.hue)
                    href=path.clone()
                    aria-current=chip.on.then_some("true")
                    on:click=transition::on_click(path)
                >
                    {chip.label}
                    <span>{chip.n}</span>
                </a>
            }
        })
        .collect_view()
}

/// Une ligne de la grille.
#[component]
fn Row(row: ProgressRow) -> impl IntoView {
    let title = if row.weight == MAIN_WEIGHT {
        "métrique principale"
    } else {
        "métrique secondaire"
    };
    let diamond = format!(
        "background: {color}; box-shadow: 0 0 10px {color}",
        color = row.color
    );
    view! {
        <div class="grid-row" role="row" data-row="1" data-delay=row.delay.to_string()>
            <span class="metric" role="cell">
                <i class="diamond" style=diamond></i>
                {row.label}
            </span>
            <span class="weight" role="cell" title=title>
                {row.weight}
            </span>
            <span class="r you" role="cell">
                {row.you}
            </span>
            <span class="r ref" role="cell">
                {row.norm}
            </span>
            <span class="r ref" role="cell">
                {row.objective}
            </span>
            // Le SVG de la tendance est posé tel quel.
            <span role="cell" inner_html=row.spark></span>
            <span class="r" role="cell">
                <span class=format!("verdict verdict-{}", row.verdict.kind)>{row.verdict.text}</span>
            </span>
        </div>
    }
}

/// La grille, ou l'invite d'attendre une première partie.
fn grid(view: &mut ProgressionView) -> impl IntoView + use<> {
    if view.empty {
        let text = format!(
            "Aucune partie analysée en {} : la grille se remplit après chaque partie classée capturée par le Live Coach.",
            view.role_label
        );
        return view! { <p class="empty">{text}</p> }.into_any();
    }
    let label = format!("Grille du rôle {}", view.role_label);
    let rows = std::mem::take(&mut view.rows)
        .into_iter()
        .map(|row| view! { <Row row=row /> })
        .collect_view();
    view! {
        <div class="grid-table" role="table" aria-label=label>
            <div class="grid-row grid-head" role="row">
                <span role="columnheader">"Métrique"</span>
                <span role="columnheader">"Poids"</span>
                <span class="r" role="columnheader">
                    "Toi"
                </span>
                <span class="r" role="columnheader">
                    "Norme"
                </span>
                <span class="r" role="columnheader">
                    "Objectif"
                </span>
                <span class="c" role="columnheader">
                    "Tendance (z glissant)"
                </span>
                <span class="r" role="columnheader">
                    "Verdict"
                </span>
            </div>
            {rows}
        </div>
    }
    .into_any()
}

/// Un schéma : son ton, son étoile et son texte.
fn pattern(line: PatternLine) -> impl IntoView {
    view! {
        <div class=format!("pattern pattern-{}", line.tone)>
            <svg viewBox="-10 -10 20 20" aria-hidden="true">
                <circle r="8" />
                <path d="M0,-6 L3.5,4.85 L-5.7,-1.85 L5.7,-1.85 L-3.5,4.85 Z" />
            </svg>
            {line.text}
        </div>
    }
}

/// La colonne de droite : échantillon, schémas, légende.
fn side(view: &mut ProgressionView) -> impl IntoView + use<> {
    let patterns = std::mem::take(&mut view.patterns)
        .into_iter()
        .map(pattern)
        .collect_view();
    view! {
        <aside class="side">
            <section class="sample" data-rise="1" data-delay="200">
                <div class="queue-name">{format!("Échantillon · {}", view.role_label)}</div>
                <div class="sample-line">
                    <b>{view.games}</b>
                    <span>"parties analysées"</span>
                </div>
                <div class="sample-note">{view.sample_note.clone()}</div>
            </section>
            <section class="patterns" data-rise="1" data-delay="320">
                <h2>"Schémas"</h2>
                {patterns}
            </section>
            <section class="legend-notes" data-rise="1" data-delay="440">
                <span>
                    <i class="key-solid"></i>
                    "z face à la norme (pairs du même poste)"
                </span>
                <span>
                    <i class="key-dashed"></i>
                    "z face à l'objectif (OneTricks, si publié)"
                </span>
                <span>"Poids : ●● métrique principale, ● secondaire."</span>
            </section>
        </aside>
    }
}

/// La page d'un poste (`#prog` : le fragment que le Python échange au clic d'un poste).
fn content(mut view: ProgressionView) -> impl IntoView {
    let bar = chips(std::mem::take(&mut view.chips));
    let body = grid(&mut view);
    let aside = side(&mut view);
    view! {
        <div id="prog">
            <header class="page-head" data-rise="1">
                <div class="page-titles">
                    <div class="kicker">"Coaching · grille du rôle"</div>
                    <h1 data-spell="1">"Progression"</h1>
                </div>
                <nav class="chips" aria-label="Poste">
                    {bar}
                </nav>
            </header>
            <div class="cols">
                <div class="main">{body}</div>
                {aside}
            </div>
        </div>
    }
}

/// L'écran Progression.
#[component]
pub(crate) fn Progression() -> impl IntoView {
    let query = use_query_map();
    let feed = RwSignal::new(None::<ProgressionView>);
    let failure = RwSignal::new(None::<String>);
    let page = NodeRef::<Main>::new();
    // Chaque adresse relit l'écran ; une réponse qui arrive après une autre adresse est ignorée.
    let asked = StoredValue::new(0_u32);
    Effect::new(move |_| {
        transition::track_revisits();
        let role = query.with(|query| query.get("role"));
        let ticket = asked.get_value() + 1;
        asked.set_value(ticket);
        leptos::task::spawn_local(async move {
            let reply = api::progression_view(role.as_deref()).await;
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
        Some(detail) => view! { <ErrorPage title="Progression" detail=detail /> }.into_any(),
        None => view! {
            <main class="page page-coaching page-progression" node_ref=page>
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
        let scene: Value =
            serde_json::from_str(include_str!("../../demo/progression.json")).unwrap();
        let view: ProgressionView =
            serde_json::from_value(scene["commands"]["progression_view"].clone()).unwrap();
        assert_eq!(view.chips.iter().filter(|chip| chip.on).count(), 1);
        assert!(!view.empty && !view.rows.is_empty());
    }
}
