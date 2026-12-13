//! Le plan de jeu compact sous la page de runes (`draft_plan.js`, `plan_compact.html`) : une ligne de
//! priorités et de vague, menaces et mid game repliés, indices, duel des one-tricks.
//!
//! Sans fiche à montrer, ou en cas d'erreur, le bloc est vide : jamais une colonne cassée. Une réponse
//! pour un champion qui n'est plus le courant est ignorée.

use leptos::prelude::*;
use ls_domain::view::{DuelView, PlanView, Rubric};

use super::Local;
use crate::{api, transition};

/// Recharge le plan quand le champion montré ou l'empreinte de la colonne change.
pub(super) fn refresh(local: Local, champion: u32, loadout: &str) {
    let model = local.loadout;
    let next = format!("{champion}|{loadout}");
    if model.plan_key.with_value(|key| *key == next) {
        return;
    }
    model.plan_key.set_value(next);
    let token = model.plan_token.get_value() + 1;
    model.plan_token.set_value(token);
    if champion == 0 {
        model.plan.set(None);
        return;
    }
    leptos::task::spawn_local(async move {
        let plan = api::draft_plan(champion).await.ok().flatten();
        if local.alive() && model.plan_token.get_value() == token {
            model.plan.set(plan);
        }
    });
}

/// La ligne de priorités et de vague : « Niv. 1 moi · Niv. 2 égal · freeze ».
fn line(rubrics: &[Rubric]) -> String {
    rubrics
        .iter()
        .filter(|rubric| {
            matches!(
                rubric.key.as_str(),
                "prio_1" | "prio_2" | "prio_3" | "wave_plan"
            )
        })
        .filter_map(|rubric| {
            let text = rubric.text.as_deref().filter(|text| !text.is_empty())?;
            Some(if rubric.key == "wave_plan" {
                text.to_owned()
            } else {
                format!("Niv. {} {text}", &rubric.key[rubric.key.len() - 1..])
            })
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Le bloc « One-tricks ».
fn duel(duel: &DuelView) -> impl IntoView + use<> {
    let gaps = duel
        .gaps
        .iter()
        .map(|gap| {
            let cells = gap
                .cells
                .iter()
                .map(|cell| format!("{} min {}", cell.minute, cell.text))
                .collect::<Vec<_>>()
                .join(" · ");
            view! { <p class="lo-duel-gaps">{format!("{} : {cells}", gap.label)}</p> }
        })
        .collect_view();
    let durations = duel
        .durations
        .iter()
        .map(|text| view! { <p>{text.clone()}</p> })
        .collect_view();
    view! {
        <p class="lo-duel-title">{duel.title.clone()}</p>
        <p class="lo-duel-summary">{duel.summary.clone()}</p>
        <details class="lo-plan-more">
            <summary>"One-tricks"</summary>
            {gaps} <p>{duel.solo.clone()}</p> {durations}
        </details>
    }
}

/// Le plan : la fiche (ou « Pas de plan… »), les indices et le duel.
fn body(plan: &PlanView) -> impl IntoView + use<> {
    let sheet = if plan.rubrics.is_empty() {
        let champion = plan.champion.clone().unwrap_or_default();
        let against = plan
            .opponent
            .as_ref()
            .map(|opponent| format!(" contre {opponent}"))
            .unwrap_or_default();
        let path = format!("/plans?role={}", plan.role.clone().unwrap_or_default());
        view! {
            <p class="lo-plan-line">
                {format!("Pas de plan pour {champion}{against} — ")}
                <a href=path.clone() on:click=transition::on_click(path)>
                    "l'écrire"
                </a>
            </p>
        }
        .into_any()
    } else {
        let more = plan
            .rubrics
            .iter()
            .filter(|rubric| matches!(rubric.key.as_str(), "threats" | "mid_game"))
            .filter_map(|rubric| {
                let text = rubric.text.clone().filter(|text| !text.is_empty())?;
                Some(view! {
                    <details class="lo-plan-more">
                        <summary>{rubric.label.clone()}</summary>
                        <p>{text}</p>
                    </details>
                })
            })
            .collect_view();
        view! {
            <p class="lo-plan-line">{line(&plan.rubrics)}</p>
            {more}
        }
        .into_any()
    };
    let indices = (!plan.indices.is_empty()).then(|| {
        let items = plan
            .indices
            .iter()
            .map(|index| {
                view! {
                    <li>
                        {format!("{} : ", index.label)} <b>{index.value.clone()}</b> " "
                        <span class="lo-plan-sample">{format!("({})", index.sample)}</span>
                    </li>
                }
            })
            .collect_view();
        view! { <ul class="lo-plan-indices">{items}</ul> }
    });
    let duel = plan.duel.as_ref().map(duel);
    view! {
        <div class="lo-plan-body">{sheet} {indices} {duel}</div>
    }
}

/// L'emplacement du plan, vide tant qu'il n'y a rien à montrer.
#[component]
pub(super) fn Section(local: Local) -> impl IntoView {
    view! {
        <section class="lo-plan">
            {move || local.loadout.plan.get().map(|plan| body(&plan))}
        </section>
    }
}
