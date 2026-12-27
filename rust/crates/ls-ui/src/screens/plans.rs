//! Écran Plans de jeu (`plans.html`, `partials/plan_card.html`) : une carte par fiche, pour chaque champion
//! du pool du poste. Mêmes éléments et mêmes classes que le gabarit Python.
//!
//! Le poste vient de `?role=`. Chaque carte garde sa saisie : un enregistrement remplace la carte par ce
//! que la commande renvoie (champs remis à la fiche enregistrée, ou à la saisie refusée avec son motif).
//! Ajouter un matchup ajoute une carte à la fin de la liste ; en supprimer un la retire.

use leptos::html::{Main, Select};
use leptos::prelude::*;
use leptos_router::hooks::use_query_map;
use ls_domain::config::client::{PLAN_PRIOS, PLAN_WAVES};
use ls_domain::view::{PlanCard, PlanChampion, PlanLane, PlanSheet, PlansView};

use super::{ErrorPage, replay};
use crate::{api, transition};

/// L'écran et sa génération : chaque lecture de l'adresse en change, ce qui reconstruit les cartes.
type Feed = RwSignal<Option<(u32, PlansView)>>;

/// Le nombre de rubriques d'une fiche.
const FIELDS: usize = 11;

/// Les rubriques de la fiche saisie, dans l'ordre des champs de [`PlanSheet`].
fn values_of(sheet: &PlanSheet) -> [String; FIELDS] {
    [
        &sheet.identity,
        &sheet.power_spikes,
        &sheet.prio_1,
        &sheet.prio_2,
        &sheet.prio_3,
        &sheet.prio_note,
        &sheet.wave_plan,
        &sheet.wave_note,
        &sheet.threats,
        &sheet.mid_game,
        &sheet.source,
    ]
    .map(|value| value.clone().unwrap_or_default())
}

/// La fiche à envoyer : les rubriques de la saisie ; la fiche d'un matchup n'a ni identité ni pics.
fn sheet_of(base: &PlanSheet, values: [String; FIELDS]) -> PlanSheet {
    let champion_sheet = base.opponent == 0;
    let [
        identity,
        power_spikes,
        prio_1,
        prio_2,
        prio_3,
        prio_note,
        wave_plan,
        wave_note,
        threats,
        mid_game,
        source,
    ] = values.map(Some);
    PlanSheet {
        champion: base.champion,
        role: base.role.clone(),
        opponent: base.opponent,
        identity: identity.filter(|_| champion_sheet),
        power_spikes: power_spikes.filter(|_| champion_sheet),
        prio_1,
        prio_2,
        prio_3,
        prio_note,
        wave_plan,
        wave_note,
        threats,
        mid_game,
        source,
    }
}

/// Une liste déroulante de priorité ou de vague : « — » (aucun) puis les options.
fn select(
    label: &'static str,
    options: &'static [(&'static str, &'static str)],
    value: RwSignal<String>,
) -> impl IntoView {
    let items = options
        .iter()
        .map(|&(key, text)| {
            view! {
                <option value=key prop:selected=move || value.get() == key>
                    {text}
                </option>
            }
        })
        .collect_view();
    view! {
        <label class="plan-field">
            <span>{label}</span>
            <select on:change=move |event| value.set(event_target_value(&event))>
                <option value="" prop:selected=move || value.get().is_empty()>
                    "—"
                </option>
                {items}
            </select>
        </label>
    }
}

/// Une zone de texte de la fiche.
fn area(label: &'static str, rows: u32, value: RwSignal<String>) -> impl IntoView {
    view! {
        <label class="plan-field">
            <span>{label}</span>
            <textarea
                rows=rows
                prop:value=move || value.get()
                on:input=move |event| value.set(event_target_value(&event))
            ></textarea>
        </label>
    }
}

/// Les indices mesurés et les rubriques héritées de la fiche du champion.
fn facts(card: &PlanCard) -> impl IntoView + use<> {
    let indices = (!card.v.indices.is_empty()).then(|| {
        let items = card
            .v
            .indices
            .iter()
            .map(|index| {
                view! {
                    <li>
                        {format!("{} : ", index.label)}<b>{index.value.clone()}</b>" "
                        <span class="plan-sample">{format!("({})", index.sample)}</span>
                    </li>
                }
            })
            .collect_view();
        view! { <ul class="plan-indices">{items}</ul> }
    });
    let inherited = card
        .v
        .rubrics
        .iter()
        .filter(|rubric| rubric.inherited)
        .map(|rubric| {
            let text = rubric.text.clone().unwrap_or_default();
            view! {
                <p class="fine plan-inherited">
                    {format!("{} : hérité de la fiche champion ({text})", rubric.label)}
                </p>
            }
        })
        .collect_view();
    view! { {indices} {inherited} }
}

/// Une carte : la fiche, ses indices et son formulaire.
#[component]
fn Card(
    card: PlanCard,
    /// Appelée avec l'adversaire d'une fiche de matchup qui vient d'être supprimée.
    #[prop(optional)]
    gone: Option<Callback<i64>>,
) -> impl IntoView {
    let base = card.own.clone();
    let values: [RwSignal<String>; FIELDS] = values_of(&card.own).map(RwSignal::new);
    let state = RwSignal::new(card);
    // Le refus d'une écriture que la base n'a pas pu faire, sans toucher à la saisie.
    let fault = RwSignal::new(None::<String>);
    let champion_sheet = base.opponent == 0;
    // Une fiche de matchup déjà remplie reste repliée ; celle qu'on vient d'ajouter s'ouvre.
    let open = champion_sheet
        || values
            .iter()
            .all(|value| value.with_untracked(String::is_empty));
    let id = format!("plan-{}-{}", base.champion, base.opponent);

    let save_base = base.clone();
    let save = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let sheet = sheet_of(&save_base, values.map(|value| value.get_untracked()));
        leptos::task::spawn_local(async move {
            let reply = api::plan_save(&sheet, false).await;
            if state.is_disposed() {
                return;
            }
            match reply {
                Ok(Some(fresh)) => {
                    // La carte est remplacée : champs remis à la fiche enregistrée (ou à la saisie refusée).
                    for (value, text) in values.iter().zip(values_of(&fresh.own)) {
                        value.set(text);
                    }
                    fault.set(None);
                    state.set(fresh);
                }
                Ok(None) => {}
                Err(refusal) => fault.set(Some(refusal.message)),
            }
        });
    };

    let title = move || {
        let card = state.get();
        let champion = card
            .v
            .champion
            .clone()
            .unwrap_or_else(|| "Champion".to_owned());
        let against = match &card.v.opponent {
            Some(opponent) => {
                view! { <span class="muted">{format!("contre {opponent}")}</span> }.into_any()
            }
            None => view! { <span class="muted">"fiche champion"</span> }.into_any(),
        };
        view! { {champion}" "{against} }
    };
    let notice = move || {
        fault
            .get()
            .or_else(|| state.with(|card| card.notice.clone()))
            .map(|text| view! { <p class="notice" role="status">{text}</p> })
    };
    let identity = champion_sheet.then(|| {
        view! {
            {area("Identité et repères", 2, values[0])}
            {area("Pics de puissance", 2, values[1])}
        }
    });
    let delete = (!champion_sheet).then(|| {
        let (champion, role, opponent) = (base.champion, base.role.clone(), base.opponent);
        view! {
                <button
                    type="button"
                    class="btn-ghost btn-danger"
                    on:click=move |_| {
                        let sure = web_sys::window()
                            .and_then(|window| window.confirm_with_message("Supprimer ce matchup ?").ok())
                            .unwrap_or(false);
                        if !sure {
                            return;
                        }
                        let role = role.clone();
                        leptos::task::spawn_local(async move {
                            let reply = api::plan_delete(champion, &role, opponent).await;
                            if state.is_disposed() {
                                return;
                            }
                            match (reply, gone) {
                                (Ok(()), Some(gone)) => gone.run(opponent),
                                (Ok(()), None) => {}
                                (Err(refusal), _) => fault.set(Some(refusal.message)),
                            }
                        });
                    }
                >
                    "Supprimer le matchup"
                </button>
        }
    });
    view! {
        <section class="panel plan-card" id=id>
            <div class="panel-head">
                <h3>{title}</h3>
            </div>
            {notice} {move || state.with(facts)}
            <details class="fold" open=open>
            <summary>"Modifier la fiche"</summary>
            <form class="plan-form" on:submit=save>
                {identity} <div class="plan-grid">
                    {select("Prio niveau 1", &PLAN_PRIOS, values[2])}
                    {select("Prio niveau 2", &PLAN_PRIOS, values[3])}
                    {select("Prio niveau 3", &PLAN_PRIOS, values[4])}
                </div> {area("Note de prio", 2, values[5])}
                <div class="plan-grid">{select("Plan de vagues", &PLAN_WAVES, values[6])}</div>
                {area("Note de vagues", 2, values[7])} {area("Menaces et fenêtres", 2, values[8])}
                {area("Mid game", 3, values[9])} {area("Source", 1, values[10])}
                <div class="pool-actions">
                    <button type="submit" class="btn-primary">
                        "Enregistrer"
                    </button>
                    {delete}
                </div>
            </form>
            </details>
        </section>
    }
}

/// Le formulaire « Ajouter un matchup » : la carte vide de l'adversaire choisi vient à la suite des autres.
#[component]
fn AddMatchup(
    champion: i64,
    role: String,
    entry: PlanChampion,
    matchups: RwSignal<Vec<PlanCard>>,
) -> impl IntoView {
    let select = NodeRef::<Select>::new();
    let fault = RwSignal::new(None::<String>);
    let options = entry
        .addable
        .iter()
        .map(|enemy| view! { <option value=enemy.id.to_string()>{enemy.name.clone()}</option> })
        .collect_view();
    let add = move |event: leptos::ev::SubmitEvent| {
        event.prevent_default();
        let Some(opponent) = select
            .get_untracked()
            .and_then(|select| select.value().parse::<i64>().ok())
        else {
            return;
        };
        let sheet = PlanSheet {
            champion,
            role: role.clone(),
            opponent,
            ..PlanSheet::default()
        };
        leptos::task::spawn_local(async move {
            let reply = api::plan_save(&sheet, true).await;
            if matchups.is_disposed() {
                return;
            }
            match reply {
                Ok(Some(card)) => {
                    fault.set(None);
                    matchups.update(|list| {
                        // Une carte déjà montrée pour cet adversaire ne se double pas.
                        if list.iter().all(|known| known.own.opponent != opponent) {
                            list.push(card);
                        }
                    });
                }
                // Une fiche déjà saisie : ni écriture, ni carte.
                Ok(None) => {}
                Err(refusal) => fault.set(Some(refusal.message)),
            }
        });
    };
    view! {
        <form class="pool-new plan-add" on:submit=add>
            <select node_ref=select name="opponent" aria-label="Adversaire">
                {options}
            </select>
            <button type="submit" class="btn-ghost">
                "Ajouter un matchup"
            </button>
        </form>
        {move || {
            fault.get().map(|text| view! { <p class="notice" role="status">{text}</p> })
        }}
    }
}

/// Un champion du pool : sa fiche, ses fiches de matchup et le formulaire d'ajout.
fn champion_block(entry: PlanChampion, role: &str) -> impl IntoView {
    let matchups = RwSignal::new(entry.matchups.clone());
    let gone = Callback::new(move |opponent: i64| {
        if !matchups.is_disposed() {
            matchups.update(|list| list.retain(|card| card.own.opponent != opponent));
        }
    });
    let id = entry.id;
    let top = entry.card.clone();
    let add = (!entry.addable.is_empty()).then(|| {
        view! { <AddMatchup champion=id role=role.to_owned() entry=entry matchups=matchups /> }
    });
    view! {
        <div class="plan-champion">
            <Card card=top />
            <div class="plan-matchups" id=format!("plans-matchups-{id}")>
                <For
                    each=move || matchups.get()
                    key=|card| card.own.opponent
                    children=move |card| view! { <Card card=card gone=gone /> }
                />
            </div> {add}
        </div>
    }
}

/// Les cartes de l'écran, ou « Aucun champion ».
fn cards(view: PlansView) -> impl IntoView {
    if view.cards.is_empty() {
        return view! { <p class="empty">"Aucun champion dans le pool de ce poste."</p> }
            .into_any();
    }
    let role = view.role;
    view.cards
        .into_iter()
        .map(|entry| champion_block(entry, &role))
        .collect_view()
        .into_any()
}

/// Les postes du bandeau.
fn chips(lanes: Vec<PlanLane>) -> impl IntoView {
    lanes
        .into_iter()
        .map(|lane| {
            let path = format!("/plans?role={}", lane.key);
            view! {
                <a
                    class="role-chip"
                    style="--hue: 55"
                    href=path.clone()
                    aria-current=lane.on.then_some("true")
                    on:click=transition::on_click(path)
                >
                    {lane.label}
                </a>
            }
        })
        .collect_view()
}

/// L'écran Plans de jeu.
#[component]
pub(crate) fn Plans() -> impl IntoView {
    let query = use_query_map();
    let feed: Feed = RwSignal::new(None);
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
            let reply = api::plans_view(role.as_deref()).await;
            if feed.is_disposed() || asked.try_get_value() != Some(ticket) {
                return;
            }
            match reply {
                Ok(view) => {
                    if failure.with_untracked(Option::is_some) {
                        failure.set(None);
                    }
                    feed.update(|feed| {
                        let generation = feed.as_ref().map_or(0, |(generation, _)| generation + 1);
                        *feed = Some((generation, view));
                    });
                    // Le contenu arrive après la première image : il joue ses animations d'entrée.
                    replay(page);
                }
                Err(refusal) => failure.set(Some(refusal.message)),
            }
        });
    });

    move || match failure.get() {
        Some(detail) => view! { <ErrorPage title="Plans de jeu" detail=detail /> }.into_any(),
        None => view! {
            <main class="page page-client page-plans" node_ref=page>
                <header class="page-head" data-rise="1">
                    <div class="page-titles">
                        <div class="kicker">"Partie · plan de jeu par champion et par matchup"</div>
                        <h1 data-spell="1">"Plans de jeu"</h1>
                    </div>
                    <nav class="chips" aria-label="Poste">
                        {move || feed.get().map(|(_, view)| chips(view.lanes))}
                    </nav>
                </header>
                <div class="plan-page" data-fade="1" data-delay="100">
                    <For
                        each=move || feed.get()
                        key=|(generation, _)| *generation
                        children=move |(_, view)| cards(view)
                    />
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
        let scene: Value = serde_json::from_str(include_str!("../../demo/plans.json")).unwrap();
        let commands = &scene["commands"];
        let view: PlansView = serde_json::from_value(commands["plans_view"].clone()).unwrap();
        assert_eq!(view.lanes.iter().filter(|lane| lane.on).count(), 1);
        assert!(view.cards.iter().any(|entry| !entry.matchups.is_empty()));
        assert!(view.cards.iter().any(|entry| !entry.addable.is_empty()));
        // Les écritures sont refusées en démo : absentes de la scène.
        assert!(commands.get("plan_save").is_none());
    }

    #[test]
    fn la_saisie_envoyee_garde_l_ordre_des_rubriques_et_vide_celles_du_champion_d_un_matchup() {
        let base = PlanSheet {
            champion: 1,
            role: "top".to_owned(),
            opponent: 8,
            ..PlanSheet::default()
        };
        let values = [
            "i", "p", "moi", "lui", "egal", "n", "freeze", "w", "t", "m", "s",
        ]
        .map(str::to_owned);
        let sheet = sheet_of(&base, values.clone());
        assert_eq!((sheet.identity, sheet.power_spikes), (None, None));
        assert_eq!(sheet.prio_3.as_deref(), Some("egal"));
        assert_eq!(sheet.source.as_deref(), Some("s"));
        let champion = sheet_of(
            &PlanSheet {
                opponent: 0,
                ..base
            },
            values.clone(),
        );
        assert_eq!(champion.identity.as_deref(), Some("i"));
        assert_eq!(values_of(&champion), values);
    }
}
