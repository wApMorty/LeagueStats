//! Panneau latéral de la Méta du poste (`partials/meta_aside.html`) : le générateur de pool, les champions
//! exclus, le pool généré, le pool du poste et sa carte d'échange à glisser (`pool_swipe.js`).
//!
//! Chaque action remplace le panneau entier par la réponse de sa commande, comme le fragment `htmx` du
//! Python : le panneau est recréé à chaque réponse (clé = numéro de réponse), car `Leptos` garde les champs
//! de saisie d'un rendu à l'autre. La carte et son automate ([`Swiper`]) sont recréés avec lui : la réponse
//! d'un refus remet donc la carte en place, avec la note du refus.

use std::future::Future;
use std::time::Duration;

use leptos::ev::{keydown, pointercancel, pointermove, pointerup};
use leptos::html::{Article, Input};
use leptos::leptos_dom::helpers::{set_timeout, window_event_listener};
use leptos::prelude::*;
use ls_domain::config::client::{
    POOL_SWIPE_EXIT_DEG, POOL_SWIPE_EXIT_MS, POOL_SWIPE_EXIT_VW, POOL_SWIPE_TILT_PX,
};
use ls_domain::view::{AsidePool, GeneratedView, MetaAside, Refusal, SwapCardView, TreePayload};
use wasm_bindgen::JsCast;
use web_sys::{Element, PointerEvent};

use crate::screens::pool::tree;
use crate::swipe_logic::{Mods, Release, Side, Swiper};
use crate::{api, motion};

/// Le panneau courant et le numéro de la réponse qui l'a posé.
#[derive(Clone, Copy)]
pub(super) struct Panel {
    slot: RwSignal<Option<(u32, MetaAside)>>,
    epoch: StoredValue<u32>,
}

impl Panel {
    pub(super) fn new() -> Self {
        Self {
            slot: RwSignal::new(None),
            epoch: StoredValue::new(0),
        }
    }

    /// Pose un panneau neuf : tout ce qui en dépend est recréé.
    pub(super) fn put(self, aside: MetaAside) {
        if self.slot.is_disposed() {
            return;
        }
        self.epoch.update_value(|epoch| *epoch += 1);
        self.slot.set(Some((self.epoch.get_value(), aside)));
    }

    /// La réponse d'une commande : le panneau neuf, ou le panneau courant avec la note du refus. Rien si
    /// l'écran est quitté, ou passé à un autre poste pendant le calcul.
    fn apply(self, epoch: Option<u32>, reply: Result<MetaAside, Refusal>) {
        let current = self.slot.try_get_untracked().flatten();
        let Some((shown, mut aside)) = current else {
            return;
        };
        match reply {
            Ok(fresh) if fresh.lane == aside.lane => self.put(fresh),
            Err(refusal) if epoch == Some(shown) => {
                aside.notice = Some(refusal.message);
                self.put(aside);
            }
            _ => {}
        }
    }
}

/// Lance une commande du panneau ; sa réponse remplace le panneau, si l'écran n'a pas été quitté.
fn run(panel: Panel, call: impl Future<Output = Result<MetaAside, Refusal>> + 'static) {
    let epoch = panel.epoch.try_get_value();
    leptos::task::spawn_local(async move { panel.apply(epoch, call.await) });
}

/// Un portrait devant un nom, sans image si Data Dragon ne connaît pas le champion.
fn face(img: Option<String>) -> impl IntoView {
    img.map(|src| view! { <img src=api::image_url(&src) alt="" /> })
}

/// « 3 champions » : le pluriel du gabarit (`"s" if n > 1`).
fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count > 1 { "s" } else { "" })
}

/// Le générateur : taille, mode de calcul, exclusions et pool généré.
fn generator(panel: Panel, aside: &MetaAside) -> impl IntoView + use<> {
    let (lane, size, mode) = (
        aside.lane.clone(),
        aside.size.to_string(),
        aside.mode.clone(),
    );
    let picked_size = RwSignal::new(size.clone());
    let picked_mode = RwSignal::new(mode.clone());
    let pending = RwSignal::new(false);
    let generate = {
        let lane = lane.clone();
        move |event: leptos::ev::SubmitEvent| {
            event.prevent_default();
            pending.set(true);
            let (lane, size, mode) = (
                lane.clone(),
                picked_size.get_untracked(),
                picked_mode.get_untracked(),
            );
            run(panel, async move {
                let reply = api::meta_generate(&lane, &size, &mode).await;
                if !pending.is_disposed() {
                    pending.set(false);
                }
                reply
            });
        }
    };
    let sizes = aside
        .sizes
        .iter()
        .map(|n| {
            view! {
                <option value=n.to_string() selected=*n == aside.size>
                    {format!("{n} champions")}
                </option>
            }
        })
        .collect_view();
    let modes = [
        ("moyenne", "Moyenne des scrapes"),
        ("actuel", "Scrape actuel"),
    ]
    .into_iter()
    .map(|(value, label)| {
        view! {
            <label>
                <input
                    type="radio"
                    name="mode"
                    value=value
                    checked=mode == value
                    on:change=move |_| picked_mode.set(value.to_owned())
                />
                " "
                {label}
            </label>
        }
    })
    .collect_view();
    view! {
        <form class="gen-form" on:submit=generate>
            <label for="gen-taille">"Taille"</label>
            <select
                id="gen-taille"
                name="taille"
                on:change=move |event| picked_size.set(event_target_value(&event))
            >
                {sizes}
            </select>
            <fieldset class="gen-modes">
                <legend class="fine">"Mode de calcul"</legend>
                {modes}
            </fieldset>
            <button type="submit" class="btn-primary">
                "Générer"
            </button>
            <span class="fine" role="status">
                {move || pending.get().then_some("Calcul…")}
            </span>
        </form>
    }
}

/// Les champions exclus du générateur, chacun avec son bouton de rétablissement, et la saisie d'une
/// exclusion.
fn exclusions(panel: Panel, aside: &MetaAside) -> impl IntoView + use<> {
    let (lane, size, mode) = (
        aside.lane.clone(),
        aside.size.to_string(),
        aside.mode.clone(),
    );
    let list = if aside.exclusions.is_empty() {
        view! { <p class="fine">"Aucun champion exclu du générateur."</p> }.into_any()
    } else {
        let items = aside
            .exclusions
            .iter()
            .map(|champion| {
                let (lane, size, mode, name) =
                    (lane.clone(), size.clone(), mode.clone(), champion.name.clone());
                let label = format!("Rétablir {name}");
                view! {
                    <li>
                        {face(champion.img.clone())}{champion.name.clone()} " "
                        <button
                            type="button"
                            class="gen-retirer"
                            aria-label=label
                            on:click=move |_| {
                                let (lane, size, mode, name) = (lane.clone(), size.clone(), mode.clone(), name.clone());
                                run(panel, async move {
                                    api::meta_exclude(&lane, &size, &mode, &name, true).await
                                });
                            }
                        >
                            "✕"
                        </button>
                    </li>
                }
            })
            .collect_view();
        view! { <ul class="gen-excl" aria-label="Champions exclus">{items}</ul> }.into_any()
    };
    let input = NodeRef::<Input>::new();
    let names = aside
        .champion_names
        .iter()
        .map(|name| view! { <option value=name.clone()></option> })
        .collect_view();
    view! {
        <h3 class="gen-sous-titre">"Champions exclus"</h3>
        {list}
        <form
            class="gen-form"
            on:submit=move |event| {
                event.prevent_default();
                let Some(field) = input.get_untracked() else { return };
                let champion = field.value();
                let (lane, size, mode) = (lane.clone(), size.clone(), mode.clone());
                run(panel, async move {
                    api::meta_exclude(&lane, &size, &mode, &champion, false).await
                });
            }
        >
            <label for="gen-exclure">"Exclure un champion"</label>
            <input id="gen-exclure" name="champion" list="gen-champions" node_ref=input required />
            <datalist id="gen-champions">{names}</datalist>
            <button type="submit" class="btn-ghost">
                "Exclure"
            </button>
        </form>
    }
}

/// L'arbre de décision d'une réponse, replié : il est plus haut que tout le reste du panneau.
fn tree_of(payload: Option<TreePayload>) -> AnyView {
    if payload.as_ref().is_none_or(|tree| tree.blind.is_empty()) {
        return ().into_any();
    }
    let content = tree::content(ls_domain::view::PoolTreeView {
        t: payload,
        message: None,
    });
    view! {
        <details class="fold">
            <summary>"Arbre de décision"</summary>
            {content}
        </details>
    }
    .into_any()
}

/// Le pool généré, son score, son arbre et le bouton « Créer le pool ».
fn generated(panel: Panel, aside: &MetaAside, pool: GeneratedView) -> impl IntoView + use<> {
    let (lane, size, mode) = (
        aside.lane.clone(),
        aside.size.to_string(),
        aside.mode.clone(),
    );
    let champions = pool
        .champions
        .into_iter()
        .map(|champion| {
            let detail = format!(
                "blind {} · counter {}",
                champion.blind, champion.counter_share
            );
            view! {
                <li>
                    {face(champion.img)}
                    <span>
                        <b>{champion.name}</b>
                        <span class="fine">{detail}</span>
                    </span>
                </li>
            }
        })
        .collect_view();
    let gap = pool
        .gap
        .map(|gap| format!(" · écart avec le pool du poste : {gap}"));
    let scrapes = pool.per_scrape.join(", ");
    view! {
        <div class="gen-resultat">
            <h3 class="gen-sous-titre">"Pool généré"</h3>
            <ul class="gen-champs" aria-label="Champions du pool généré">
                {champions}
            </ul>
            <p class="gen-score">
                <b>{pool.score}</b>" score moyen"{gap}
            </p>
            <p class="fine">{format!("Par scrape, du plus récent au plus ancien : {scrapes}")}</p>
            {tree_of(pool.tree)}
            <form
                class="gen-form"
                on:submit=move |event| {
                    event.prevent_default();
                    let (lane, size, mode) = (lane.clone(), size.clone(), mode.clone());
                    run(panel, async move { api::meta_create(&lane, &size, &mode).await });
                }
            >
                <button type="submit" class="btn-primary">
                    "Créer le pool"
                </button>
            </form>
        </div>
    }
}

/// Le pool du poste : ses champions et son arbre.
fn pool_panel(pool: AsidePool, version: &str, tree: Option<TreePayload>) -> impl IntoView + use<> {
    let system = if pool.editable { "" } else { " · système" };
    let head = format!(
        "{}{system} · données {version}",
        plural(pool.champions.len(), "champion")
    );
    let champions = pool
        .champions
        .into_iter()
        .map(|champion| {
            let img = champion
                .img
                .map(|src| view! { <img src=api::image_url(&src) alt="" loading="lazy" /> });
            view! { <li>{img}{champion.name}</li> }
        })
        .collect_view();
    view! {
        <section class="panel">
            <div class="panel-head">
                <h2>{pool.name}</h2>
                <span class="muted">{head}</span>
            </div>
            <ul class="swipe-pool" aria-label="Champions du pool">
                {champions}
            </ul>
            {tree_of(tree)}
        </section>
    }
}

/// Les noms qu'envoie un échange : le poste, l'entrant et le sortant.
#[derive(Clone)]
struct Swap {
    lane: String,
    incoming: String,
    outgoing: String,
}

/// L'échange est parti : « prendre » ou « passer ».
fn dispatch(panel: Panel, swap: &Swap, side: Side) {
    let swap = swap.clone();
    run(panel, async move {
        match side {
            Side::Take => api::meta_take(&swap.lane, &swap.incoming, &swap.outgoing).await,
            Side::Pass => api::meta_pass(&swap.lane, &swap.incoming).await,
        }
    });
}

/// La carte part de son côté (animation de sortie hors Motion réduit), puis l'échange est envoyé.
fn leave(panel: Panel, swap: StoredValue<Swap>, card: NodeRef<Article>, side: Side) {
    let send = move || {
        if !panel.slot.is_disposed() {
            dispatch(panel, &swap.get_value(), side);
        }
    };
    let element = card.try_get_untracked().flatten();
    let Some(element) = element.filter(|_| !motion::reduced()) else {
        send();
        return;
    };
    let sign = if side == Side::Take { 1 } else { -1 };
    let style = element.style();
    let transition =
        format!("transform {POOL_SWIPE_EXIT_MS}ms ease-in, opacity {POOL_SWIPE_EXIT_MS}ms ease-in");
    let moved = format!(
        "translateX({}vw) rotate({}deg)",
        sign * POOL_SWIPE_EXIT_VW,
        sign * POOL_SWIPE_EXIT_DEG
    );
    for (name, value) in [
        ("transition", transition.as_str()),
        ("transform", moved.as_str()),
        ("opacity", "0"),
    ] {
        // Une carte qui ne s'anime pas part quand même.
        let _ = style.set_property(name, value);
    }
    set_timeout(send, Duration::from_millis(POOL_SWIPE_EXIT_MS));
}

/// Vrai si le focus est dans un champ de saisie : les flèches y déplacent le curseur.
fn in_field(target: Option<web_sys::EventTarget>) -> bool {
    target
        .and_then(|target| target.dyn_into::<Element>().ok())
        .and_then(|element| {
            element
                .closest("input, textarea, select, [contenteditable=\"true\"]")
                .ok()
                .flatten()
        })
        .is_some()
}

/// La carte d'échange et ses boutons : glisser au pointeur, ou flèches gauche (passer) et droite (prendre).
/// Les écouteurs de la fenêtre sont retirés avec la carte.
#[component]
fn Swipe(
    panel: Panel,
    lane: String,
    card: SwapCardView,
    remaining: usize,
    drag_px: u32,
) -> impl IntoView {
    let element = NodeRef::<Article>::new();
    let swiper = StoredValue::new(Swiper::default());
    let dragging = RwSignal::new(false);
    let swap = StoredValue::new(Swap {
        lane,
        incoming: card.incoming.name.clone(),
        outgoing: card.outgoing.name.clone(),
    });
    let drag = f64::from(drag_px);

    let down = move |event: PointerEvent| {
        let started = swiper.try_update_value(|swiper| {
            swiper.down(
                event.pointer_id(),
                event.is_primary(),
                event.button(),
                f64::from(event.client_x()),
            )
        });
        if started == Some(true)
            && let Some(card) = element.try_get_untracked().flatten()
        {
            let _ = card.set_pointer_capture(event.pointer_id());
        }
    };
    let moved = window_event_listener(pointermove, move |event| {
        let path = swiper
            .try_update_value(|swiper| {
                swiper.moved(event.pointer_id(), f64::from(event.client_x()))
            })
            .flatten();
        if let (Some(path), Some(card)) = (path, element.try_get_untracked().flatten()) {
            dragging.set(true);
            let tilt = path / POOL_SWIPE_TILT_PX;
            let _ = card.style().set_property(
                "transform",
                &format!("translateX({path}px) rotate({tilt}deg)"),
            );
        }
    });
    let release = move |event: PointerEvent| {
        let outcome = swiper
            .try_update_value(|swiper| swiper.up(event.pointer_id(), drag, true))
            .unwrap_or(Release::Ignore);
        if outcome == Release::Ignore {
            return;
        }
        dragging.set(false);
        match outcome {
            Release::Send(side) => leave(panel, swap, element, side),
            _ => {
                if let Some(card) = element.try_get_untracked().flatten() {
                    let _ = card.style().remove_property("transform");
                }
            }
        }
    };
    let up = window_event_listener(pointerup, release);
    let cancel = window_event_listener(pointercancel, release);
    let keys = window_event_listener(keydown, move |event| {
        let mods = Mods {
            repeat: event.repeat(),
            modified: event.alt_key() || event.ctrl_key() || event.meta_key(),
            in_field: in_field(event.target()),
        };
        let Some(key) = swiper.try_update_value(|swiper| swiper.key(&event.key(), mods, true))
        else {
            return;
        };
        if key.prevent {
            event.prevent_default();
        }
        if let Some(side) = key.send {
            leave(panel, swap, element, side);
        }
    });
    on_cleanup(move || {
        moved.remove();
        up.remove();
        cancel.remove();
        keys.remove();
    });

    let duels = |label: &'static str, duels: Vec<ls_domain::view::Duel>| {
        (!duels.is_empty()).then(|| {
            let list = duels
                .into_iter()
                .map(|duel| format!("{} ({})", duel.name, duel.delta))
                .collect::<Vec<_>>()
                .join(", ");
            view! { <p class="fine">{format!("{label} : {list}")}</p> }
        })
    };
    let noise = card
        .below_noise
        .then(|| view! { " "<span class="badge badge-noise">"sous le bruit"</span> });
    let buttons = move |side: Side| {
        move |_| {
            if swiper
                .try_update_value(|swiper| swiper.key(side_key(side), Mods::default(), true))
                .is_some_and(|key| key.send.is_some())
            {
                leave(panel, swap, element, side);
            }
        }
    };
    view! {
        <article
            class="panel swipe-card"
            class:is-dragging=move || dragging.get()
            node_ref=element
            on:pointerdown=down
        >
            <div class="swipe-swap">
                <figure>
                    {face(card.incoming.img)}<figcaption>{card.incoming.name}</figcaption>
                </figure>
                <span aria-hidden="true">"remplace"</span>
                <figure>
                    {face(card.outgoing.img)}<figcaption>{card.outgoing.name}</figcaption>
                </figure>
            </div>
            <p class="swipe-gain">
                <b>{card.gain}</b>" pts de winrate"{noise}
            </p>
            <p class="fine">{format!("contre-pick {} · blind {}", card.counter_gain, card.blind_gain)}</p>
            {duels("Gagne contre", card.wins)}
            {duels("Perd contre", card.losses)}
            <p class="fine">{plural(remaining, "carte")}</p>
        </article>
        <div class="swipe-actions">
            <button type="button" class="btn-ghost" on:click=buttons(Side::Pass)>
                "Passer"
            </button>
            <button type="button" class="btn-primary" on:click=buttons(Side::Take)>
                "Prendre"
            </button>
        </div>
    }
}

/// La touche qui envoie un côté : les boutons passent par l'automate, qui se verrouille comme au clavier.
const fn side_key(side: Side) -> &'static str {
    match side {
        Side::Take => "ArrowRight",
        Side::Pass => "ArrowLeft",
    }
}

/// Le corps du panneau d'une réponse.
#[component]
fn Body(panel: Panel, aside: MetaAside) -> impl IntoView {
    let notice = aside
        .notice
        .clone()
        .map(|text| view! { <p class="notice" role="status">{text}</p> });
    let excluded = aside.exclusions.len();
    let head = format!("{excluded} exclu{}", if excluded > 1 { "s" } else { "" });
    let generated = aside
        .generated
        .clone()
        .map(|pool| generated(panel, &aside, pool));
    let pool = aside
        .pool
        .clone()
        .map(|pool| pool_panel(pool, &aside.version_label, aside.tree.clone()));
    let swipe = match aside.card.clone() {
        Some(card) => view! {
            <Swipe
                panel=panel
                lane=aside.lane.clone()
                card=card
                remaining=aside.remaining
                drag_px=aside.drag_px
            />
        }
        .into_any(),
        None => aside
            .message
            .clone()
            .map(|message| view! { <p class="empty">{message}</p> })
            .into_any(),
    };
    view! {
        <div id="meta-aside-body">
            {notice} <section class="panel gen" aria-labelledby="gen-titre">
                <div class="panel-head">
                    <h2 id="gen-titre">"Générer un pool"</h2>
                    <span class="muted">{head}</span>
                </div>
                {generator(panel, &aside)} {exclusions(panel, &aside)} {generated}
            </section> <div id="swipe-body">{pool} {swipe}</div>
        </div>
    }
}

/// Le panneau latéral, recréé à chaque réponse.
#[component]
pub(super) fn Aside(panel: Panel) -> impl IntoView {
    view! {
        <For
            each=move || panel.slot.get()
            key=|(epoch, _)| *epoch
            children=move |(_, aside)| view! { <Body panel=panel aside=aside /> }
        />
    }
}
