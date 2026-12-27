//! Écran Lobby (`lobby.html`, `partials/lobby_body.html` et `lobby.js`) : hors lobby, les files qu'on peut
//! ouvrir ; dans un lobby, ses membres, mes postes et la recherche. Le corps est relu à chaque événement
//! du client `LoL` qui touche au lobby, à la file ou à la phase, et toutes les `LOBBY_POLL_MS` en secours ;
//! la relecture ne rejoue aucune animation et attend qu'une liste déroulante soit refermée. Les actions
//! (ouvrir, quitter, lancer, annuler, choisir ses postes) sont refusées lisiblement hors de la phase qui
//! convient.

use std::future::Future;
use std::time::Duration;

use js_sys::Reflect;
use leptos::html::Main;
use leptos::leptos_dom::helpers::{
    IntervalHandle, request_animation_frame, set_interval_with_handle,
};
use leptos::prelude::*;
use ls_domain::config::client::{LOBBY_POLL_MS, LOBBY_POSITION_LABELS};
use ls_domain::view::{
    LobbyIdle, LobbyMember, LobbyOpen, LobbyPositions, LobbyView, QueueGroup, Refusal, Screen,
};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, Node};

use super::{head, kicker, message};
use crate::api;
use crate::screens::{ErrorPage, LcuFeed, replay};
use crate::transition;

const NO_QUEUE: &str = "Le client LoL ne propose aucune file pour l'instant.";
const PICK: &str = "Choisis une file : le client LoL ouvre le lobby, tu y règles tes postes.";
const NO_ACTION: &str = "Aucune action disponible dans cette phase du client.";
const LEADER_ONLY: &str = "Seul le chef du groupe lance la recherche.";
const ACTION_REFUSED: &str = "Action refusée";
const POSITIONS_REFUSED: &str = "Postes refusés";

/// Ce qui vit le temps de l'écran : la dernière lecture, et de quoi n'en faire qu'une à la fois.
#[derive(Clone, Copy)]
struct Reader {
    feed: RwSignal<Option<Screen<LobbyView>>>,
    failure: RwSignal<Option<String>>,
    page: NodeRef<Main>,
    /// Une lecture est en cours.
    busy: StoredValue<bool>,
    /// Une relecture a été demandée pendant la lecture en cours.
    again: StoredValue<bool>,
    /// L'écran vient de s'ouvrir : sa prochaine lecture joue les animations d'entrée.
    fresh: StoredValue<bool>,
}

/// Le reste de l'état partagé avec les boutons.
#[derive(Clone, Copy)]
struct Ctx {
    reader: Reader,
    notice: RwSignal<String>,
}

/// Une liste déroulante du corps a le focus : la relire la refermerait.
fn select_focused() -> bool {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return false;
    };
    let Some(active) = document.active_element() else {
        return false;
    };
    active.tag_name() == "SELECT"
        && document
            .get_element_by_id("lobby-body")
            .is_some_and(|body| body.contains(Some(active.unchecked_ref::<Node>())))
}

/// La valeur d'une liste déroulante, vide si elle n'est pas là.
fn value_of(id: &str) -> String {
    web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id(id))
        .and_then(|select| Reflect::get(&select, &"value".into()).ok())
        .and_then(|value| value.as_string())
        .unwrap_or_default()
}

/// Remet les deux listes sur ce que le client a répondu : Leptos garde le choix refusé, comme un
/// fragment que le navigateur ne remplacerait pas.
fn sync_positions(positions: &LobbyPositions) {
    let document = web_sys::window().and_then(|window| window.document());
    for (id, code) in [
        ("pos-first", &positions.first),
        ("pos-second", &positions.second),
    ] {
        if let Some(select) = document.as_ref().and_then(|d| d.get_element_by_id(id)) {
            let _ = Reflect::set(&select, &"value".into(), &code.into());
        }
    }
}

/// Le message du refus, ou `default` quand il n'en dit rien (`reply.detail || …`).
fn or_default(message: String, default: &str) -> String {
    if message.is_empty() {
        default.to_owned()
    } else {
        message
    }
}

impl Reader {
    /// Relit le lobby ; une seule lecture à la fois, la suivante part quand elle finit.
    fn refresh(self) {
        if self.feed.is_disposed() {
            return;
        }
        if self.busy.get_value() {
            self.again.set_value(true);
            return;
        }
        if select_focused() {
            return;
        }
        self.busy.set_value(true);
        leptos::task::spawn_local(async move {
            let reply = api::lobby().await;
            if self.feed.is_disposed() {
                return;
            }
            self.busy.set_value(false);
            match reply {
                Ok(read) => self.apply(read),
                // Une lecture manquée garde la dernière vue : le prochain événement relance.
                Err(refusal) => {
                    if self.feed.with_untracked(Option::is_none) {
                        self.failure.set(Some(refusal.message));
                    }
                }
            }
            if self.again.get_value() {
                self.again.set_value(false);
                self.refresh();
            }
        });
    }

    fn apply(self, read: Screen<LobbyView>) {
        if self.failure.with_untracked(Option::is_some) {
            self.failure.set(None);
        }
        let positions = match &read {
            Screen::Ready(LobbyView::Open(open)) => Some(open.positions.clone()),
            _ => None,
        };
        self.feed.set(Some(read));
        if self.fresh.get_value() {
            self.fresh.set_value(false);
            replay(self.page);
        }
        if let Some(positions) = positions {
            request_animation_frame(move || sync_positions(&positions));
        }
    }
}

/// Lance l'action d'un bouton : désactivé le temps de l'appel, le refus s'écrit dans le bandeau, puis
/// l'écran est relu.
fn act(
    ctx: Ctx,
    event: &leptos::ev::MouseEvent,
    call: impl Future<Output = Result<(), Refusal>> + 'static,
) {
    let button = event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .and_then(|target| target.closest("[data-lobby-action]").ok().flatten());
    let Some(button) = button else {
        return;
    };
    if button.has_attribute("disabled") {
        return;
    }
    let _ = button.set_attribute("disabled", "");
    ctx.notice.set(String::new());
    leptos::task::spawn_local(async move {
        let reply = call.await;
        if ctx.notice.is_disposed() {
            return;
        }
        if let Err(refusal) = reply {
            ctx.notice.set(or_default(refusal.message, ACTION_REFUSED));
        }
        let _ = button.remove_attribute("disabled");
        ctx.reader.refresh();
    });
}

/// Les deux listes de postes ont changé : les deux choix partent ensemble.
fn change_positions(ctx: Ctx, event: &leptos::ev::Event) {
    let select = event
        .target()
        .and_then(|target| target.dyn_into::<HtmlElement>().ok());
    let (first, second) = (value_of("pos-first"), value_of("pos-second"));
    ctx.notice.set(String::new());
    leptos::task::spawn_local(async move {
        let reply = api::lobby_positions(&first, &second).await;
        if ctx.notice.is_disposed() {
            return;
        }
        if let Err(refusal) = reply {
            ctx.notice
                .set(or_default(refusal.message, POSITIONS_REFUSED));
        }
        // Sinon la relecture attendrait que la liste soit refermée.
        if let Some(select) = select {
            let _ = select.blur();
        }
        ctx.reader.refresh();
    });
}

/// Un bouton d'action du lobby ; `path` est l'attribut `data-lobby-action` du gabarit.
fn action_button<Fut>(
    ctx: Ctx,
    class: &'static str,
    path: &'static str,
    label: &'static str,
    call: fn() -> Fut,
) -> impl IntoView
where
    Fut: Future<Output = Result<(), Refusal>> + 'static,
{
    view! {
        <button
            type="button"
            class=class
            data-lobby-action=path
            on:click=move |event| act(ctx, &event, call())
        >
            {label}
        </button>
    }
}

/// Les files qu'on peut ouvrir, par catégorie.
fn groups(list: Vec<QueueGroup>, ctx: Ctx) -> impl IntoView {
    list.into_iter()
        .map(|group| {
            let buttons = group
                .queues
                .into_iter()
                .map(|queue| {
                    let id = queue.id;
                    view! {
                        <button
                            type="button"
                            class="chip-btn queue-btn"
                            data-lobby-action=format!("/lobby/creer?queue_id={id}")
                            on:click=move |event| act(ctx, &event, api::lobby_create(id))
                        >
                            {queue.name}
                            {queue.positions.then(|| view! { " " <i class="muted-2">"postes"</i> })}
                        </button>
                    }
                })
                .collect_view();
            view! {
                <section class="panel queue-group">
                    <div class="panel-head">
                        <h2>{group.label}</h2>
                    </div>
                    <div class="queue-list">{buttons}</div>
                </section>
            }
        })
        .collect_view()
}

/// Le nom français d'une phase du client `LoL` ; une phase inconnue garde son nom.
fn phase_label(phase: &str) -> &str {
    match phase {
        "None" => "hors partie",
        "Lobby" => "dans un lobby",
        "Matchmaking" => "en file",
        "ReadyCheck" => "partie trouvée",
        "ChampSelect" => "champion select",
        "GameStart" | "InProgress" => "en partie",
        "Reconnect" => "reconnexion",
        "WaitingForStats" | "PreEndOfGame" | "EndOfGame" => "fin de partie",
        other => other,
    }
}

/// Hors lobby : les files à ouvrir, ou pourquoi il n'y en a pas.
fn idle(v: LobbyIdle, ctx: Ctx) -> AnyView {
    if !v.can_create {
        let phase = phase_label(v.phase.as_deref().unwrap_or("None"));
        let text = format!(
            "Le client LoL est en phase « {phase} » : aucun lobby à ouvrir pour le moment."
        );
        return view! { <p class="empty">{text}</p> }.into_any();
    }
    let choices = if v.choices.is_empty() {
        view! { <p class="empty">{NO_QUEUE}</p> }.into_any()
    } else {
        groups(v.choices, ctx).into_any()
    };
    view! {
        <p class="fine">{PICK}</p>
        {choices}
    }
    .into_any()
}

/// Un membre du lobby.
fn member(m: LobbyMember) -> impl IntoView {
    let class = if m.mine { "friend is-me" } else { "friend" };
    let level = m
        .level
        .filter(|level| *level != 0)
        .map(|level| format!("Niveau {level} · "))
        .unwrap_or_default();
    view! {
        <div class=class role="listitem">
            <span class="friend-icon">
                {m.icon.map(|src| view! { <img src=api::image_url(&src) alt="" /> })}
            </span>
            <span class="friend-text">
                <b>
                    {m.name}
                    {m.leader.then(|| view! { " " <i class="muted-2">"chef du groupe"</i> })}
                    {m.bot.then(|| view! { " " <i class="muted-2">"bot"</i> })}
                </b>
                <span class="muted">{format!("{level}{} / {}", m.first, m.second)}</span>
            </span>
            {m.ready.then(|| view! { <span class="badge">"Prêt"</span> })}
        </div>
    }
}

/// Le nombre de joueurs et de places libres.
fn count_text(players: usize, free: i64) -> String {
    let s = |n: usize| if n > 1 { "s" } else { "" };
    let players = format!("{players} joueur{}", s(players));
    if free == 0 {
        return players;
    }
    let free = usize::try_from(free).unwrap_or_default();
    format!("{players} · {free} place{} libre{}", s(free), s(free))
}

/// Une liste déroulante de postes.
fn position_select(
    id: &'static str,
    chosen: &str,
    editable: bool,
    ctx: Ctx,
) -> impl IntoView + use<> {
    let options = LOBBY_POSITION_LABELS
        .iter()
        .map(|(code, label)| view! { <option value=*code selected=*code == chosen>{*label}</option> })
        .collect_view();
    view! {
        <select id=id disabled=!editable on:change=move |event| change_positions(ctx, &event)>
            {options}
        </select>
    }
}

/// Mes postes.
fn positions(p: &LobbyPositions, ctx: Ctx) -> impl IntoView {
    view! {
        <section class="panel">
            <div class="panel-head">
                <h2>"Mes postes"</h2>
            </div>
            <div class="pos-pick">
                <label>
                    "Premier choix" {position_select("pos-first", &p.first, p.editable, ctx)}
                </label>
                <label>
                    "Second choix" {position_select("pos-second", &p.second, p.editable, ctx)}
                </label>
            </div>
        </section>
    }
}

/// La recherche en cours : sa durée, l'estimation, les erreurs du client.
fn search_lines(v: &LobbyOpen) -> impl IntoView + use<> {
    let mut since = String::new();
    let mut errors = None;
    if let Some(search) = &v.search {
        since = format!(" depuis {}", search.elapsed_text);
        if let Some(estimated) = &search.estimated_text {
            since = format!("{since} (estimée à {estimated})");
        }
        if !search.errors.is_empty() {
            errors = Some(search.errors.join(", "));
        }
    }
    let text = format!("Recherche de partie en cours{since}.");
    view! {
        <p class="muted">{text}</p>
        {errors.map(|errors| view! { <p class="notice">{errors}</p> })}
    }
}

/// Les actions du lobby, selon la phase.
fn actions(v: &LobbyOpen, ctx: Ctx) -> impl IntoView + use<> {
    let quit = v.can_leave.then(|| {
        action_button(
            ctx,
            "btn-ghost",
            "/lobby/quitter",
            "Quitter le lobby",
            api::lobby_leave,
        )
    });
    let launch = v.can_start.then(|| {
        action_button(
            ctx,
            "btn-primary",
            "/file/lancer",
            "Lancer la file",
            api::queue_start,
        )
    });
    let searching = v.searching.then(|| {
        view! {
            {search_lines(v)}
            {action_button(
                ctx,
                "btn-ghost",
                "/file/annuler",
                "Annuler la recherche",
                api::queue_cancel,
            )}
        }
    });
    let idle = (!v.can_leave && !v.searching && !v.can_start)
        .then(|| view! { <p class="muted">{NO_ACTION}</p> });
    let only_leader = (!v.can_start && !v.searching && !v.leader)
        .then(|| view! { <p class="fine">{LEADER_ONLY}</p> });
    view! {
        <section class="panel lobby-actions">{quit} {launch} {searching} {idle} {only_leader}</section>
    }
}

/// Dans un lobby.
fn open(v: LobbyOpen, ctx: Ctx) -> AnyView {
    let counts = count_text(v.members.len(), v.free_slots);
    let side_actions = actions(&v, ctx);
    let restrictions = (!v.restrictions.is_empty()).then(|| {
        let text = format!("Restriction du lobby : {}", v.restrictions.join(", "));
        view! { <p class="notice">{text}</p> }
    });
    let picker = v.positions.shown.then(|| positions(&v.positions, ctx));
    view! {
        <div class="cols">
            <div class="main">
                <section class="panel">
                    <div class="panel-head">
                        <h2>{v.queue}</h2>
                        <span class="muted">{counts}</span>
                    </div>
                    <div role="list">{v.members.into_iter().map(member).collect_view()}</div>
                    {restrictions}
                </section>
            </div>
            <aside class="side">{picker} {side_actions}</aside>
        </div>
    }
    .into_any()
}

fn body(read: Screen<LobbyView>, ctx: Ctx) -> AnyView {
    match read {
        Screen::State { state } => message(state).into_any(),
        Screen::Ready(LobbyView::Open(v)) => open(*v, ctx),
        Screen::Ready(LobbyView::Idle(v)) => idle(v, ctx),
    }
}

/// La phase du client que montre le surtitre.
fn phase_of(read: Option<&Screen<LobbyView>>) -> Option<String> {
    let phase = match read {
        Some(Screen::Ready(LobbyView::Open(v))) => v.phase.as_deref(),
        Some(Screen::Ready(LobbyView::Idle(v))) => v.phase.as_deref(),
        _ => None,
    };
    phase.map(|phase| phase_label(phase).to_owned())
}

/// L'écran Lobby.
#[component]
pub(crate) fn Lobby() -> impl IntoView {
    let lcu = expect_context::<LcuFeed>().0;
    let reader = Reader {
        feed: RwSignal::new(None),
        failure: RwSignal::new(None),
        page: NodeRef::new(),
        busy: StoredValue::new(false),
        again: StoredValue::new(false),
        fresh: StoredValue::new(true),
    };
    let ctx = Ctx {
        reader,
        notice: RwSignal::new(String::new()),
    };

    // Chaque ouverture, lien vers l'adresse déjà ouverte compris : une lecture, et l'entrée de l'écran.
    Effect::new(move |_| {
        transition::track_revisits();
        reader.fresh.set_value(true);
        reader.refresh();
    });
    // Un événement du lobby, de la file ou de la phase du client : relecture.
    Effect::new(move |first: Option<()>| {
        let uri = lcu.get();
        let concerned = ["lobby", "matchmaking", "gameflow"]
            .iter()
            .any(|word| uri.contains(word));
        if first.is_some() && concerned {
            reader.refresh();
        }
    });
    let poll = set_interval_with_handle(
        move || reader.refresh(),
        Duration::from_millis(u64::from(LOBBY_POLL_MS)),
    )
    .ok();
    on_cleanup(move || poll.iter().for_each(IntervalHandle::clear));

    move || {
        match reader.failure.get() {
        Some(detail) => view! { <ErrorPage title="Lobby" detail=detail /> }.into_any(),
        None => view! {
            <main class="page page-client page-lobby" node_ref=reader.page>
                {head(
                    move || kicker(reader.feed.with(|read| phase_of(read.as_ref()))),
                    "Lobby".to_owned(),
                    (),
                )}
                <p class="notice" id="lobby-notice" role="alert" hidden=move || ctx.notice.with(String::is_empty)>
                    {move || ctx.notice.get()}
                </p>
                <div id="lobby-body" data-fade="1" data-delay="100">
                    {move || reader.feed.get().map(|read| body(read, ctx))}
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

    fn scene(json: &str) -> Value {
        serde_json::from_str::<Value>(json).unwrap()["commands"]["lobby"].clone()
    }

    #[test]
    fn la_scene_en_file_donne_un_lobby_en_recherche() {
        let Screen::Ready(LobbyView::Open(v)) =
            serde_json::from_value(scene(include_str!("../../../demo/lobby.json"))).unwrap()
        else {
            panic!("lobby ouvert attendu");
        };
        assert!(v.searching && !v.can_leave && !v.can_start && v.in_lobby);
        assert_eq!(v.members.len(), 2);
        assert_eq!(
            v.search.map(|search| search.elapsed_text),
            Some("0:47".to_owned())
        );
        assert_eq!(phase_of(None), None);
        assert_eq!(phase_label("Matchmaking"), "en file");
        assert_eq!(phase_label("Inédite"), "Inédite");
    }

    #[test]
    fn la_scene_hors_lobby_propose_des_files() {
        let Screen::Ready(LobbyView::Idle(v)) =
            serde_json::from_value(scene(include_str!("../../../demo/lobby-choix.json"))).unwrap()
        else {
            panic!("hors lobby attendu");
        };
        assert!(v.can_create && !v.in_lobby && !v.choices.is_empty());
    }

    #[test]
    fn les_textes_suivent_le_gabarit() {
        assert_eq!(count_text(1, 0), "1 joueur");
        assert_eq!(count_text(2, 1), "2 joueurs · 1 place libre");
        assert_eq!(count_text(3, 2), "3 joueurs · 2 places libres");
        assert_eq!(or_default(String::new(), "x"), "x");
        assert_eq!(or_default("non".to_owned(), "x"), "non");
    }
}
