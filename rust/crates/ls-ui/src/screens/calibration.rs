//! Écran Calibration (`calibration.html`) : le diagramme de fiabilité d'une version du modèle, son score de
//! Brier, son facteur d'échelle et le réglage proposé, que « Appliquer » écrit. Mêmes éléments, classes et
//! attributs `data-*` que le gabarit Python ; la version vient de `?version=`.
//!
//! « Appliquer » rend la vue relue : refusé (phase, issues, intervalle), elle dit pourquoi ; appliqué, elle
//! garde la version affichée et porte le message. Dans les deux cas elle remplace l'écran, comme le fragment
//! que le Python échange.

use crate::theme_logic::themed;
use leptos::html::Main;
use leptos::prelude::*;
use leptos_router::hooks::use_query_map;
use ls_domain::view::{CalibrationRow, CalibrationView, VersionChip};

use super::{ErrorPage, replay};
use crate::{api, transition};

const EMPTY: &str = "Aucune prédiction avec une issue connue : les issues sont enregistrées automatiquement après chaque partie classée (SPEC-08), ou à la main avec « outcome win » et « outcome loss » dans le Live Coach.";

/// Les versions du bandeau (au moins deux).
fn chips(versions: Vec<VersionChip>) -> impl IntoView {
    versions
        .into_iter()
        .map(|item| {
            let name = String::from(js_sys::encode_uri_component(&item.name));
            let path = format!("/calibration?version={name}");
            view! {
                <a
                    class="role-chip"
                    style="--hue: 55"
                    href=path.clone()
                    aria-current=item.on.then_some("true")
                    on:click=transition::on_click(path)
                >
                    {item.name}
                    <span>{item.count}</span>
                </a>
            }
        })
        .collect_view()
}

/// Une ligne du tableau prédit / observé.
fn table_row(row: CalibrationRow) -> impl IntoView {
    view! {
        <tr>
            <td>{row.range}</td>
            <td class="r tab">{row.n}</td>
            <td class="r tab">{row.predicted}</td>
            <td class="r tab">{row.observed}</td>
        </tr>
    }
}

/// Le texte d'une version pas encore assez fournie.
fn not_enough(view: &CalibrationView) -> String {
    let plural = if view.n > 1 { "s" } else { "" };
    format!(
        "Pas assez de données pour l'instant : {} prédiction{plural} sur {} nécessaires pour la version {}. Joue encore quelques parties classées avant de te fier à ce diagramme ; les versions du modèle ne sont jamais mélangées.",
        view.n,
        view.minimum,
        view.version.clone().unwrap_or_default()
    )
}

/// Le bouton « Appliquer » et ses motifs de refus.
fn apply_button<F: Fn() + 'static>(view: &CalibrationView, apply: F) -> impl IntoView + use<F> {
    let reason = view.apply_reason.clone().filter(|_| !view.can_apply);
    let enabled = view.can_apply;
    view! {
        <button
            type="button"
            class="btn-primary calib-apply"
            disabled=!enabled
            title=reason.clone()
            on:click=move |_| apply()
        >
            "Appliquer"
        </button>
        {reason.map(|reason| view! { <p class="fine">{reason}</p> })}
    }
}

/// La colonne de droite : Brier, facteur d'échelle avec le bouton, tableau.
fn side(mut view: CalibrationView, apply: impl Fn() + Clone + 'static) -> impl IntoView {
    let note = format!(
        "intervalle à {} : {} · {}",
        view.confidence.clone().unwrap_or_default(),
        view.interval.clone().unwrap_or_default(),
        view.verdict.clone().unwrap_or_default()
    );
    let suggested = view.suggested.take().map(|s| {
        let text = format!(
            "K_MATCHUP {} · K_SYNERGY {} · K_INTRINSIC {} · {}",
            s.k_matchup, s.k_synergy, s.k_intrinsic, s.version
        );
        view! { <div class="sample-note">{text}</div> }
    });
    let button = apply_button(&view, apply);
    let rows = std::mem::take(&mut view.table)
        .into_iter()
        .map(table_row)
        .collect_view();
    view! {
        <aside class="side">
            <section class="sample" data-rise="1" data-delay="200">
                <div class="queue-name">"Score de Brier"</div>
                <div class="sample-line">
                    <b>{view.brier.clone().unwrap_or_default()}</b>
                </div>
                <div class="sample-note">
                    {format!("{} prédictions · 0 = parfait, 0,25 = toujours 50 %", view.n)}
                </div>
            </section>
            <section class="sample" data-rise="1" data-delay="260">
                <div class="queue-name">"Facteur d'échelle"</div>
                <div class="sample-line">
                    <b>{view.scale.clone().unwrap_or_default()}</b>
                </div>
                <div class="sample-note">{note}</div>
                {suggested} {button}
            </section>
            <table class="calib-table" data-rise="1" data-delay="320">
                <caption class="sr-only">"Prédit et observé par classe"</caption>
                <thead>
                    <tr>
                        <th>"Classe"</th>
                        <th class="r">"n"</th>
                        <th class="r">"Prédit"</th>
                        <th class="r">"Observé"</th>
                    </tr>
                </thead>
                <tbody>{rows}</tbody>
            </table>
            <p class="fine" data-rise="1" data-delay="440">
                "La diagonale pointillée est un modèle parfaitement calibré ; le rayon d'un point suit le nombre de parties de sa classe."
            </p>
        </aside>
    }
}

/// Le corps : l'invite d'attendre des issues, ou le diagramme et ses chiffres.
fn body(view: CalibrationView, apply: impl Fn() + Clone + 'static) -> AnyView {
    if view.empty {
        return view! { <p class="empty">{EMPTY}</p> }.into_any();
    }
    if !view.enough {
        return view! { <p class="empty">{not_enough(&view)}</p> }.into_any();
    }
    // Le SVG du diagramme est posé tel quel ; `display: contents` : l'enveloppe n'a pas de boîte.
    let chart = view.chart.clone().unwrap_or_default();
    view! {
        <div class="cols">
            <div class="main">
                <section class="panel" data-fade="1" data-delay="100">
                    <div class="panel-head">
                        <h2>"Diagramme de fiabilité"</h2>
                        <span class="muted">"prédit contre observé, par classe de 10 %"</span>
                    </div>
                    <div style="display: contents" inner_html=themed(&chart)></div>
                </section>
            </div>
            {side(view, apply)}
        </div>
    }
    .into_any()
}

/// La page (`#calib`).
fn content(mut view: CalibrationView, apply: impl Fn() + Clone + 'static) -> impl IntoView {
    let message = view
        .message
        .take()
        .map(|message| view! { <p class="fine" role="status">{message}</p> });
    let kicker = match &view.version {
        Some(version) => format!("Coaching · modèle de draft · {version}"),
        None => "Coaching · modèle de draft".to_owned(),
    };
    let versions = (view.versions.len() > 1).then(|| {
        view! {
            <nav class="chips" aria-label="Version du modèle">
                {chips(std::mem::take(&mut view.versions))}
            </nav>
        }
    });
    view! {
        <div id="calib">
            {message}
            <header class="page-head" data-rise="1">
                <div class="page-titles">
                    <div class="kicker">{kicker}</div>
                    <h1 data-spell="1">"Calibration"</h1>
                </div>
                {versions}
            </header>
            {body(view, apply)}
        </div>
    }
}

/// L'écran Calibration.
#[component]
pub(crate) fn Calibration() -> impl IntoView {
    let query = use_query_map();
    let feed = RwSignal::new(None::<CalibrationView>);
    let failure = RwSignal::new(None::<String>);
    let page = NodeRef::<Main>::new();
    // Chaque adresse relit l'écran ; une réponse qui arrive après une autre adresse ou après un « Appliquer »
    // est ignorée.
    let asked = StoredValue::new(0_u32);
    Effect::new(move |_| {
        transition::track_revisits();
        let version = query.with(|query| query.get("version"));
        let ticket = asked.get_value() + 1;
        asked.set_value(ticket);
        leptos::task::spawn_local(async move {
            let reply = api::calibration_view(version.as_deref()).await;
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
    // Un seul « Appliquer » à la fois : un clic de plus, tant que la réponse n'est pas arrivée, ne fait rien.
    let applying = RwSignal::new(false);
    let apply = move || {
        if applying.get_untracked() {
            return;
        }
        applying.set(true);
        let ticket = asked.get_value() + 1;
        asked.set_value(ticket);
        leptos::task::spawn_local(async move {
            let reply = api::calibration_apply().await;
            if feed.is_disposed() {
                return;
            }
            applying.set(false);
            if asked.try_get_value() != Some(ticket) {
                return;
            }
            match reply {
                Ok(view) => {
                    feed.set(Some(view));
                    replay(page);
                }
                Err(refusal) => failure.set(Some(refusal.message)),
            }
        });
    };

    move || match failure.get() {
        Some(detail) => view! { <ErrorPage title="Calibration" detail=detail /> }.into_any(),
        None => view! {
            <main class="page page-coaching page-calibration" node_ref=page>
                {move || feed.get().map(|view| content(view, apply))}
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
        let scene: Value = serde_json::from_str(include_str!("../../demo/calibrage.json")).unwrap();
        let commands = &scene["commands"];
        let view: CalibrationView =
            serde_json::from_value(commands["calibration_view"].clone()).unwrap();
        assert!(view.enough && view.chart.is_some() && !view.table.is_empty());
        // L'écriture est refusée en démo : absente de la scène.
        assert!(commands.get("calibration_apply").is_none());
    }

    #[test]
    fn le_texte_des_predictions_manquantes_accorde_le_pluriel() {
        let mut view: CalibrationView = serde_json::from_value(serde_json::json!({
            "empty": false, "version": "v1", "current": "v1", "versions": [], "minimum": 30,
            "n": 1, "enough": false, "chart": null, "table": [], "brier": null, "scale": null,
            "interval": null, "confidence": null, "verdict": null, "suggested": null,
            "can_apply": false, "apply_reason": null, "message": null
        }))
        .unwrap();
        assert!(not_enough(&view).contains("1 prédiction sur 30 nécessaires pour la version v1"));
        view.n = 12;
        assert!(not_enough(&view).contains("12 prédictions sur 30"));
    }
}
