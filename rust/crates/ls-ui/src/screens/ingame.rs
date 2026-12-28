//! L'écran « En partie » (`en_partie.html`, `partials/en_partie_stage.html`, `en_partie.js`) : l'horloge et
//! la win chance, le plan d'objets suivi, le plan de jeu, la courbe en direct et le face-à-face de la
//! draft. Mêmes éléments, mêmes classes et mêmes attributs `data-*` que le gabarit Python.
//!
//! La vue se lit une fois à l'ouverture, puis chaque événement `ingame` la remplace. Chaque panneau ne
//! se redessine que si sa part de la vue change : l'horloge qui avance ne rejoue rien. Lecture seule :
//! aucune commande d'écriture. L'écran ne change jamais de page tout seul.

use crate::theme_logic::themed;
use leptos::html::Main;
use leptos::prelude::*;
use ls_domain::view::{
    AnalysisView, BuildPlan, BuildView, CurveView, DuelView, FaceRow, FaceScore, FormPill,
    IngameView, PlanView,
};

use super::{ErrorPage, replay};
use crate::{api, transition};

/// La dernière vue publiée : l'écran la lit, il ne s'abonne pas lui-même.
#[derive(Clone, Copy)]
pub(crate) struct IngameFeed(pub(crate) RwSignal<Option<IngameView>>);

/// La bande du haut : horloge et win chance.
#[derive(Debug, Clone, PartialEq)]
struct Strip {
    ended: bool,
    clock: String,
    model_missing: bool,
    p: Option<i64>,
    delta: Option<i64>,
    train_command: String,
}

/// Ce que l'écran montre, en gros.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Loading,
    Idle,
    Live,
}

/// Le plan de la vue, d'une partie ou non.
fn plan_of(view: &IngameView) -> Option<PlanView> {
    match view {
        IngameView::Live(live) => live.plan.clone(),
        IngameView::Idle(idle) => idle.plan.clone(),
    }
}

/// L'analyse de la vue, d'une partie ou non.
fn analysis_of(view: &IngameView) -> Option<AnalysisView> {
    match view {
        IngameView::Live(live) => live.analysis.clone(),
        IngameView::Idle(idle) => idle.analysis.clone(),
    }
}

/// `%+d` de Python.
fn signed(value: i64) -> String {
    format!("{value:+}")
}

/// La pastille de forme d'un joueur (`form_badge`).
fn form_badge(form: &FormPill) -> impl IntoView + use<> {
    let title = (!form.detail.is_empty()).then(|| form.detail.join("\n"));
    let short = form
        .short
        .then(|| view! { <small>{format!(" {} p.", form.n)}</small> });
    view! {
        <span class=format!("ig-form ig-form-{}", form.tone) title=title>
            {form.label.clone()}
            {short}
        </span>
    }
}

/// La cellule « Tot » de l'ennemi : la forme précède le total (ou « peu de données »).
fn enemy_total(score: &FaceScore) -> impl IntoView + use<> {
    let form = score.form.as_ref().map(form_badge);
    if score.thin {
        view! { <td class="ig-tot muted">{form} "peu de données"</td> }.into_any()
    } else {
        view! {
            <td class="ig-tot" title=score.detail.clone()>
                {form}
                {score.total.clone()}
            </td>
        }
        .into_any()
    }
}

/// Une ligne du face-à-face : allié, total, duel, total, ennemi.
fn face_row(row: &FaceRow) -> impl IntoView + use<> {
    let fixed = row.ally.as_ref().is_some_and(|score| score.corrected)
        || row.enemy.as_ref().is_some_and(|score| score.corrected);
    let ally = match &row.ally {
        Some(ally) => {
            let img = ally.img.as_ref().map(|src| {
                view! { <img class="ig-champ" src=api::image_url(src) alt="" /> }
            });
            let corrected = ally
                .corrected
                .then(|| view! { " " <span class="fine">"poste corrigé"</span> });
            let total = if ally.thin {
                let form = ally.form.as_ref().map(form_badge);
                view! { <td class="ig-tot muted">"peu de données" {form}</td> }.into_any()
            } else {
                let form = ally.form.as_ref().map(form_badge);
                view! {
                    <td class="ig-tot" title=ally.detail.clone()>
                        {ally.total.clone()}
                        {form}
                    </td>
                }
                .into_any()
            };
            view! {
                <td class="ig-side ig-ally-ink">{img}{ally.name.clone()}{corrected}</td>
                {total}
            }
            .into_any()
        }
        None => view! {
            <td class="ig-side"></td>
            <td></td>
        }
        .into_any(),
    };
    let marks = match row.duel.side.as_str() {
        "ally" => "‹".repeat(row.duel.chevrons),
        "enemy" => "›".repeat(row.duel.chevrons),
        _ => String::new(),
    };
    let duel = view! {
        <td
            class=format!("ig-duel ig-duel-{}", row.duel.side)
            title="Duel direct, en points de victoire : + = avantage pour vous"
        >
            {marks}
            " "
            {row.duel.text.clone()}
        </td>
    };
    let enemy = match &row.enemy {
        Some(enemy) => {
            let img = enemy.img.as_ref().map(|src| {
                view! { <img class="ig-champ" src=api::image_url(src) alt="" /> }
            });
            let corrected = enemy
                .corrected
                .then(|| view! { <span class="fine">"poste corrigé"</span> " " });
            view! {
                {enemy_total(enemy)}
                <td class="ig-side ig-foe-ink">{corrected}{enemy.name.clone()}{img}</td>
            }
            .into_any()
        }
        None => view! {
            <td></td>
            <td class="ig-side"></td>
        }
        .into_any(),
    };
    view! { <tr class=fixed.then_some("is-corrected")>{ally}{duel}{enemy}</tr> }
}

/// Le verdict de la draft ; la probabilité garde sa décimale, « 54.0 % » comme le Python.
fn verdict(a: &AnalysisView) -> String {
    format!(
        "{} · {:.1} % ({} pts d'écart)",
        a.evaluation, a.probability, a.diff
    )
}

/// Le panneau « Face-à-face de la draft ».
fn analysis_panel(analysis: Option<AnalysisView>) -> impl IntoView {
    match analysis {
        None => view! {
            <section class="panel ig-draft" aria-label="Analyse de la draft">
                <div class="panel-head">
                    <h2>"Face-à-face de la draft"</h2>
                </div>
                <p class="empty">
                    "Analyse indisponible : le Live Coach n'a pas vu la draft de cette partie."
                </p>
            </section>
        }
        .into_any(),
        Some(a) => {
            let head = verdict(&a);
            let reality = a
                .reality
                .as_ref()
                .map(|line| view! { <p class="fine ig-reality">{line.text.clone()}</p> });
            let rows = a.rows.iter().map(face_row).collect_view();
            view! {
                <section class="panel ig-draft" aria-label="Analyse de la draft">
                    <div class="panel-head">
                        <h2>"Face-à-face de la draft"</h2>
                        <span class="muted">{head}</span>
                    </div>
                    {reality}
                    <table class="ig-table">
                        <thead>
                            <tr>
                                <th class="ig-side">"Allié"</th>
                                <th>"Tot"</th>
                                <th>"Duel"</th>
                                <th>"Tot"</th>
                                <th class="ig-side">"Ennemi"</th>
                            </tr>
                        </thead>
                        <tbody>{rows}</tbody>
                    </table>
                    <p class="fine">
                        "Tot : matchups + synergies, en points de victoire (détail au survol). Duel : la lane, + = avantage pour vous."
                    </p>
                </section>
            }
            .into_any()
        }
    }
}

/// Le panneau « Build » : le plan d'objets, le prochain achat, les adaptations et les compétences.
#[allow(
    clippy::too_many_lines,
    reason = "un gabarit : chaque bloc est un morceau du panneau"
)]
fn build_panel(build: BuildView) -> impl IntoView {
    let BuildView::Plan(b) = build else {
        return view! {
            <section class="panel ig-build" aria-label="Build">
                <div class="panel-head">
                    <h2>"Build"</h2>
                </div>
                <p class="empty">
                    "Plan de build indisponible : le Live Coach n'a pas vu le verrouillage de ton champion dans cette partie."
                </p>
            </section>
        }
        .into_any();
    };
    let BuildPlan {
        label,
        blocks,
        substitutions,
        tracking,
        next,
        skills,
        ..
    } = *b;
    let follow = if tracking {
        match next {
            Some(next) => {
                let money = match (next.cost, next.gold) {
                    (Some(cost), Some(gold)) => {
                        let rest = if next.missing.is_some_and(|missing| missing > 0) {
                            view! {
                                " · "
                                <span class="ig-missing">
                                    {format!("il manque {}", next.missing.unwrap_or_default())}
                                </span>
                            }
                            .into_any()
                        } else {
                            view! { " · " <span class="ig-ok">"achetable maintenant"</span> }
                                .into_any()
                        };
                        view! { {format!(" · {gold} or sur {cost}")}{rest} }.into_any()
                    }
                    _ => view! { "· coût indisponible" }.into_any(),
                };
                view! {
                    <p class="ig-next">
                        "Prochain objet : "
                        <img class="ig-item" src=api::image_url(&next.img) alt="" />
                        <b>{next.name}</b>
                        {money}
                    </p>
                }
                .into_any()
            }
            None => view! { <p class="ig-next">"Le plan principal est complet."</p> }.into_any(),
        }
    } else {
        view! {
            <p class="notice">"Achats indisponibles : l'API de la partie ne sert pas les objets."</p>
        }
        .into_any()
    };
    let blocks = blocks
        .into_iter()
        .map(|block| {
            let items = block
                .items
                .into_iter()
                .map(|item| {
                    let title = if item.owned {
                        format!("{} · acheté", item.name)
                    } else {
                        item.name.clone()
                    };
                    let mark = item.owned.then(|| view! { <i aria-hidden="true">"✓"</i> });
                    view! {
                        <span class=if item.owned { "ig-item-card is-owned" } else { "ig-item-card" } title=title>
                            <img class="ig-item" src=api::image_url(&item.img) alt=item.name />
                            {mark}
                        </span>
                    }
                })
                .collect_view();
            view! {
                <div class="ig-block">
                    <div class="ig-block-title">{block.title}</div>
                    <div class="ig-items">{items}</div>
                </div>
            }
        })
        .collect_view();
    let subs = (!substitutions.is_empty()).then(|| {
        let lines = substitutions
            .into_iter()
            .map(|sub| {
                view! {
                    <li>
                        <b>{sub.category}</b>
                        {format!(" : {} → {} ", sub.old.unwrap_or_else(|| "—".to_owned()), sub.new)}
                        <span class="muted">{format!("({})", sub.reason)}</span>
                    </li>
                }
            })
            .collect_view();
        view! {
            <div class="ig-subs">
                <div class="ig-block-title">"Adaptations au duel"</div>
                <ul>{lines}</ul>
            </div>
        }
    });
    let skills = skills.map(|skills| {
        let current = (!skills.current.is_empty()).then(|| {
            view! {
                " · "
                <span class="muted">{format!("actuel : {}", skills.current)}</span>
            }
        });
        view! {
            <p class="ig-skills">
                <span class="ig-block-title">"Compétences"</span>
                {format!(" {} ", skills.max_order)}
                <span class="muted">{format!("({} % des parties)", skills.playrate)}</span>
                {format!(" · montée : {}", skills.levels)}
                {current}
            </p>
        }
    });
    view! {
        <section class="panel ig-build" aria-label="Build">
            <div class="panel-head">
                <h2>"Build"</h2>
                <span class="muted">{label}</span>
            </div>
            {follow}
            <div class="ig-blocks">{blocks}</div>
            {subs}
            {skills}
        </section>
    }
    .into_any()
}

/// Le bloc « One-tricks » du plan de jeu.
fn duel_block(duel: DuelView) -> impl IntoView {
    let table = duel.gaps.first().map(|first| {
        let heads = first
            .cells
            .iter()
            .map(|cell| view! { <th>{format!("{} min", cell.minute)}</th> })
            .collect_view();
        let rows = duel
            .gaps
            .iter()
            .map(|gap| {
                let cells = gap
                    .cells
                    .iter()
                    .map(|cell| view! { <td>{cell.text.clone()}</td> })
                    .collect_view();
                view! {
                    <tr>
                        <th>{gap.label.clone()}</th>
                        {cells}
                    </tr>
                }
            })
            .collect_view();
        view! {
            <table class="ig-ot-gaps">
                <thead>
                    <tr>
                        <th></th>
                        {heads}
                    </tr>
                </thead>
                <tbody>{rows}</tbody>
            </table>
        }
    });
    let durations = (!duel.durations.is_empty())
        .then(|| view! { <p class="muted">{duel.durations.join(" · ")}</p> });
    view! {
        <div class="ig-ot">
            <p class="ig-ot-title">{duel.title}</p>
            <p>{duel.summary}</p>
            {table}
            <p>{duel.solo}</p>
            {durations}
        </div>
    }
}

/// Le panneau « Plan de jeu » : la fiche, les indices et le duel des one-tricks.
fn plan_panel(plan: PlanView) -> impl IntoView {
    let head = match (&plan.champion, &plan.opponent) {
        (champion, Some(opponent)) => {
            format!("{} contre {opponent}", champion.clone().unwrap_or_default())
        }
        (champion, None) => champion.clone().unwrap_or_default(),
    };
    let indices = (!plan.indices.is_empty()).then(|| {
        let items = plan
            .indices
            .iter()
            .map(|index| {
                view! {
                    <li>
                        {format!("{} : ", index.label)}
                        <b>{index.value.clone()}</b>
                        " "
                        <span class="muted">{format!("({})", index.sample)}</span>
                    </li>
                }
            })
            .collect_view();
        view! { <ul class="ig-plan-indices">{items}</ul> }
    });
    let duel = plan.duel.map(duel_block);
    let sheet = if plan.rubrics.is_empty() {
        let path = format!("/plans?role={}", plan.role.clone().unwrap_or_default());
        view! {
            <p class="empty">
                "Pas de plan écrit pour ce matchup : "
                <a href=path.clone() on:click=transition::on_click(path)>
                    "l'écrire"
                </a> " après la partie."
            </p>
        }
        .into_any()
    } else {
        let rubrics = plan
            .rubrics
            .into_iter()
            .filter(|rubric| rubric.key != "source")
            .filter_map(|rubric| {
                let text = rubric.text.filter(|text| !text.is_empty())?;
                let inherited = rubric
                    .inherited
                    .then(|| view! { " " <span class="muted">"(fiche champion)"</span> });
                Some(view! {
                    <dt>{rubric.label}{inherited}</dt>
                    <dd>{text}</dd>
                })
            })
            .collect_view();
        view! { <dl class="ig-plan-rubrics">{rubrics}</dl> }.into_any()
    };
    view! {
        <section class="panel ig-plan" aria-label="Plan de jeu">
            <div class="panel-head">
                <h2>"Plan de jeu"</h2>
                <span class="muted">{head}</span>
            </div>
            {indices}
            {duel}
            {sheet}
        </section>
    }
}

/// Le panneau « Win chance en direct » : la courbe, ou ce qu'il faut en dire.
fn curve_panel(curve: CurveView, delta: Option<i64>) -> impl IntoView {
    let moved = delta
        .map(|delta| view! { <span class="muted">{format!("{} pts sur la dernière minute", signed(delta))}</span> });
    let CurveView { chart, note } = curve;
    let body = match chart {
        Some(svg) => {
            let fine = note.map(|note| view! { <p class="fine">{note}</p> });
            // Le SVG est posé tel quel ; `display: contents` : l'enveloppe n'a pas de boîte.
            view! {
                <div style="display: contents" inner_html=themed(&svg)></div>
                {fine}
            }
            .into_any()
        }
        None => view! { <p class="empty">{note.unwrap_or_default()}</p> }.into_any(),
    };
    view! {
        <section class="panel ig-curve" aria-label="Win chance en direct">
            <div class="panel-head">
                <h2>"Win chance en direct"</h2>
                {moved}
            </div>
            {body}
        </section>
    }
}

/// La bande du haut : horloge, win chance ou consigne d'entraînement du modèle.
fn strip_view(strip: Strip) -> impl IntoView {
    let state = if strip.ended {
        "Partie terminée"
    } else {
        "Partie en cours"
    };
    let chance = if strip.model_missing {
        view! {
            <p class="notice ig-notice">
                "Pas de modèle de win chance entraîné : lance " <code>{strip.train_command}</code>
                "."
            </p>
        }
        .into_any()
    } else {
        let delta = strip
            .delta
            .map(|delta| format!(" · {} pts / min", signed(delta)))
            .unwrap_or_default();
        view! {
            <div class="ig-chance">
                <b>{format!("{} %", strip.p.unwrap_or_default())}</b>
                <span class="muted">{format!("win chance{delta}")}</span>
            </div>
        }
        .into_any()
    };
    view! {
        <div class="ig-strip" aria-label="Partie en cours">
            <div class="ig-clock">
                <b>{strip.clock}</b>
                <span class="muted">{state}</span>
            </div>
            {chance}
        </div>
    }
}

/// Une partie en cours ou finie : chaque panneau suit sa part de la vue.
#[component]
fn Live(view: RwSignal<Option<IngameView>>) -> impl IntoView {
    let strip = Memo::new(move |_| {
        view.with(|view| match view {
            Some(IngameView::Live(live)) => Some(Strip {
                ended: live.state == "ended",
                clock: live.clock.clone(),
                model_missing: live.model_missing,
                p: live.p,
                delta: live.delta,
                train_command: live.train_command.clone(),
            }),
            _ => None,
        })
    });
    let build = Memo::new(move |_| {
        view.with(|view| match view {
            Some(IngameView::Live(live)) => Some(live.build.clone()),
            _ => None,
        })
    });
    let curve = Memo::new(move |_| {
        view.with(|view| match view {
            Some(IngameView::Live(live)) => Some(live.curve.clone()),
            _ => None,
        })
    });
    let plan = Memo::new(move |_| view.with(|view| view.as_ref().and_then(plan_of)));
    let analysis = Memo::new(move |_| view.with(|view| view.as_ref().and_then(analysis_of)));
    let delta = Memo::new(move |_| strip.with(|strip| strip.as_ref().and_then(|s| s.delta)));
    view! {
        {move || strip.get().map(strip_view)}
        <div class="ig-grid">
            <div class="ig-col">
                {move || build.get().map(build_panel)}
                {move || plan.get().map(plan_panel)}
            </div>
            <div class="ig-col">
                {move || curve.get().map(|curve| curve_panel(curve, delta.get()))}
                {move || analysis_panel(analysis.get())}
            </div>
        </div>
    }
}

/// Le bouton « Overlay » de l'en-tête : montré seulement si l'application dit que l'overlay existe ici
/// (jamais en `demo`, ni hors Windows). Un refus s'écrit dans son infobulle.
#[component]
fn OverlayButton() -> impl IntoView {
    let available = RwSignal::new(false);
    let refusal = RwSignal::new(None::<String>);
    leptos::task::spawn_local(async move {
        let read = api::overlay_available().await;
        if !available.is_disposed() {
            available.set(read.unwrap_or(false));
        }
    });
    let toggle = move |_| {
        leptos::task::spawn_local(async move {
            let done = api::overlay_toggle().await;
            if !refusal.is_disposed() {
                refusal.set(done.err().map(|refusal| refusal.message));
            }
        });
    };
    move || {
        available.get().then(|| {
            view! {
                <button
                    type="button"
                    class="btn-ghost"
                    title=move || {
                        refusal
                            .get()
                            .unwrap_or_else(|| {
                                "Ouvrir ou fermer l'overlay de win chance au-dessus du jeu"
                                    .to_owned()
                            })
                    }
                    on:click=toggle
                >
                    "Overlay"
                </button>
            }
        })
    }
}

/// L'écran En partie.
#[component]
pub(crate) fn InGame() -> impl IntoView {
    let feed = expect_context::<IngameFeed>().0;
    let current = RwSignal::new(None::<IngameView>);
    let failure = RwSignal::new(None::<String>);
    let page = NodeRef::<Main>::new();

    // Les vues publiées pendant que l'écran est ouvert ; celle d'avant l'ouverture est lue par commande.
    let heard = StoredValue::new(false);
    Effect::new(move |first: Option<()>| {
        let latest = feed.get();
        if first.is_some() {
            heard.set_value(true);
            if let Some(view) = latest {
                current.set(Some(view));
            }
        }
    });
    leptos::task::spawn_local(async move {
        let read = api::ingame_view().await;
        if current.is_disposed() {
            return;
        }
        match read {
            Ok(view) if !heard.get_value() => current.set(Some(view)),
            Ok(_) => {}
            Err(refusal) => failure.set(Some(refusal.message)),
        }
    });
    // Le contenu arrive après la première image : il joue ses animations d'entrée à son tour.
    let started = StoredValue::new(false);
    Effect::new(move |_| {
        if current.with(Option::is_some) && !started.get_value() {
            started.set_value(true);
            replay(page);
        }
    });

    let kind = Memo::new(move |_| {
        current.with(|view| match view {
            None => Kind::Loading,
            Some(IngameView::Idle(_)) => Kind::Idle,
            Some(IngameView::Live(_)) => Kind::Live,
        })
    });
    move || {
        match failure.get() {
        Some(detail) => view! { <ErrorPage title="En partie" detail=detail /> }.into_any(),
        None => view! {
            <main class="page page-client page-en-partie" node_ref=page>
                <header class="page-head" data-rise="1">
                    <div class="page-titles">
                        <div class="kicker">"Partie"</div>
                        <h1 data-spell="1">"En partie"</h1>
                    </div>
                    <OverlayButton />
                </header>
                <div id="en-partie-body" data-fade="1" data-delay="100">
                    {move || match kind.get() {
                        Kind::Loading => ().into_any(),
                        Kind::Idle => view! {
                            <p class="empty">
                                "Pas de partie en cours. L'écran se remplit dès que la partie démarre, Live Coach lancé."
                            </p>
                        }
                        .into_any(),
                        Kind::Live => view! { <Live view=current /> }.into_any(),
                    }}
                </div>
            </main>
        }
        .into_any(),
    }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn la_scene_de_demo_de_chaque_etat_se_lit_dans_les_types_de_l_ecran() {
        let scenes = [
            ("chargement", include_str!("../../demo/chargement.json")),
            ("en-partie", include_str!("../../demo/en-partie.json")),
            ("fin", include_str!("../../demo/fin.json")),
        ];
        for (name, text) in scenes {
            let scene: Value = serde_json::from_str(text).unwrap();
            let view: IngameView = serde_json::from_value(scene["commands"]["ingame"].clone())
                .unwrap_or_else(|error| panic!("{name} : {error}"));
            let IngameView::Live(live) = view else {
                panic!("{name} : la scène montre une partie");
            };
            assert_eq!(live.state, if name == "fin" { "ended" } else { "live" });
        }
    }

    #[test]
    fn une_probabilite_ronde_garde_sa_decimale() {
        let view = AnalysisView {
            rows: Vec::new(),
            probability: 54.0,
            diff: "+3.4".to_owned(),
            evaluation: "Équilibrée".to_owned(),
            reality: None,
        };
        assert_eq!(verdict(&view), "Équilibrée · 54.0 % (+3.4 pts d'écart)");
    }

    #[test]
    fn les_variations_s_ecrivent_avec_leur_signe() {
        assert_eq!(signed(3), "+3");
        assert_eq!(signed(-2), "-2");
        assert_eq!(signed(0), "+0");
    }
}
