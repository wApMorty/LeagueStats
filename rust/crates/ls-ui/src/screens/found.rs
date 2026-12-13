//! Partie trouvée (`found.js`) : l'overlay de la coque pendant la file trouvée, et la pastille « Champ
//! select en cours » de la barre de titre. L'état est relu à chaque changement de la phase du client, du
//! ready-check ou du champ select (événement `lcu`) et toutes les 4 s en secours.
//!
//! La table de décision de l'overlay est un automate pur ([`Machine`]), testé sans page : il dit quoi faire
//! ([`Act`]) à chaque événement, l'interface le fait. L'overlay est tout entier hors du routeur : il survit
//! aux changements d'écran, et ses minuteurs sont tous retirés quand il se ferme. Un minuteur ou une
//! réponse qui arrive après la fermeture de l'écran ne fait rien.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use leptos::ev;
use leptos::leptos_dom::helpers::{
    IntervalHandle, TimeoutHandle, request_animation_frame, set_interval_with_handle,
    set_timeout_with_handle, window_event_listener,
};
use leptos::prelude::*;
use leptos_router::NavigateOptions;
use leptos_router::hooks::{use_location, use_navigate};
use ls_domain::config::client::QUEUE_POLL_MS;
use ls_domain::view::FoundState;
use serde_json::json;
use wasm_bindgen::JsCast as _;
use web_sys::Element;

use super::{AutoOpened, LcuFeed};
use crate::{api, motion};

/// Message d'une partie qui n'a pas abouti après l'acceptation.
const LEAVE_MESSAGE: &str = "Un joueur n'a pas accepté · retour en file";
/// Circonférence de l'anneau de compte à rebours (r = 350).
const RING: f64 = 2199.1;
/// Pas du compte à rebours, en ms.
const TICK_MS: u64 = 250;
/// Durée de l'effondrement vers la draft, en ms.
const COLLAPSE_MS: u32 = 560;
/// Durée du fondu de sortie, en ms.
const FADE_MS: u32 = 400;
/// Durée de la séquence d'acceptation avant que l'overlay soit « tenu », en ms.
const SETTLE_MS: u32 = 1200;
const RUNES: &str = "ᚠ ᚢ ᚦ ᚨ ᚱ ᚲ ᚷ ᚹ ᚺ ᚾ ᛁ ᛃ ᛇ ᛈ ᛉ ᛊ ᛏ ᛒ ᛖ ᛗ ᛚ ᛜ ᛞ ᛟ ";

/// Le champ select est en cours : la pastille de la barre de titre le dit.
#[derive(Clone, Copy)]
pub(crate) struct ChampSelect(pub(crate) RwSignal<bool>);

// ---------- automate ----------

/// Où en est l'overlay (les drapeaux de `found.js`).
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "un drapeau par étape, comme `found.js`"
)]
struct Overlay {
    /// La séquence d'acceptation est lancée (une seule fois).
    accepted: bool,
    /// Instant de l'acceptation, ms.
    accepted_at: f64,
    /// La séquence est finie : l'overlay est « tenu ».
    settled: bool,
    /// Le champ select s'est ouvert avant la fin de la séquence : l'entrée suit.
    enter_after: bool,
    /// Effondrement vers la draft en cours.
    entering: bool,
    /// L'effondrement est lancé.
    collapsing: bool,
    /// Fondu de sortie en cours.
    leaving: bool,
    hold_max: f64,
    enter_wait: f64,
}

/// Ce qui arrive à l'overlay.
#[derive(Debug, Clone, Copy)]
enum Event<'a> {
    /// Un état du client est lu.
    Read(&'a FoundState),
    /// Ma réponse « accepter » est passée.
    Accepted,
    /// Ma réponse « refuser » est passée.
    Declined,
    /// La séquence d'acceptation est finie.
    Settled,
    /// La draft est en place sous l'overlay (ou l'attente est échue).
    PageReady,
    /// L'overlay est retiré de la page.
    Closed,
}

/// Ce que l'interface doit faire.
#[derive(Debug, Clone, PartialEq)]
enum Act {
    /// Montrer ou cacher la pastille « Champ select en cours ».
    Pill(bool),
    /// Ouvrir l'overlay.
    Show {
        remaining: f64,
        total: f64,
        auto_accept: bool,
    },
    /// Jouer la séquence d'acceptation.
    PlayAccepted,
    /// Les anneaux reprennent leur vitesse.
    Settle,
    /// Ouvrir la draft sous l'overlay.
    Enter,
    /// L'overlay s'effondre vers la draft, puis se retire.
    Collapse,
    /// L'overlay s'efface, avec un message si on en donne un.
    Leave(Option<&'static str>),
}

/// L'overlay et la garde « fermé pendant ce ready-check » (`overlay` et `dismissed` de `found.js`).
#[derive(Debug, Default)]
struct Machine {
    overlay: Option<Overlay>,
    dismissed: bool,
}

impl Overlay {
    fn accept(&mut self, now: f64, acts: &mut Vec<Act>) {
        if self.accepted {
            return;
        }
        self.accepted = true;
        self.accepted_at = now;
        acts.push(Act::PlayAccepted);
    }

    fn enter(&mut self, acts: &mut Vec<Act>) {
        if self.entering {
            return;
        }
        if !self.settled {
            self.enter_after = true;
            return;
        }
        self.entering = true;
        acts.push(Act::Enter);
    }

    fn leave(&mut self, message: Option<&'static str>, acts: &mut Vec<Act>) {
        if self.leaving {
            return;
        }
        self.leaving = true;
        acts.push(Act::Leave(message));
    }
}

impl Machine {
    /// Attente de la draft sous l'overlay, en ms.
    fn enter_wait_ms(&self) -> f64 {
        self.overlay
            .as_ref()
            .map_or(0.0, |overlay| overlay.enter_wait * 1000.0)
    }

    /// La table de décision de l'overlay, évaluée à chaque état lu.
    fn read(&mut self, state: &FoundState, now: f64) -> Vec<Act> {
        let phase = state.phase.as_deref();
        let mut acts = vec![Act::Pill(phase == Some("ChampSelect"))];
        let ready = phase == Some("ReadyCheck");
        if !ready {
            self.dismissed = false;
        }
        let check = state.ready_check.as_ref();
        let response = check.and_then(|check| check.response.as_deref());
        let found = ready
            && check.is_some_and(|check| check.state.as_deref() == Some("InProgress"))
            && response != Some("Declined");
        let Some(overlay) = self.overlay.as_mut() else {
            if found && !self.dismissed {
                let mut fresh = Overlay {
                    accepted: false,
                    accepted_at: 0.0,
                    settled: false,
                    enter_after: false,
                    entering: false,
                    collapsing: false,
                    leaving: false,
                    hold_max: state.hold_max,
                    enter_wait: state.enter_wait,
                };
                acts.push(Act::Show {
                    remaining: state.remaining,
                    total: state.total,
                    auto_accept: state.auto_accept,
                });
                if response == Some("Accepted") {
                    // L'auto-accept, ou une page ouverte après l'acceptation.
                    fresh.accept(now, &mut acts);
                }
                self.overlay = Some(fresh);
            }
            return acts;
        };
        overlay.hold_max = state.hold_max;
        overlay.enter_wait = state.enter_wait;
        if overlay.entering || overlay.leaving {
            return acts;
        }
        if phase == Some("ChampSelect") {
            // Le Live Coach a accepté avant nous : sans effet si la séquence est déjà jouée.
            overlay.accept(now, &mut acts);
            overlay.enter(&mut acts);
        } else if overlay.accepted {
            // Tenu : après l'acceptation, seul compte que la phase reste `ReadyCheck`.
            if !ready {
                overlay.leave(Some(LEAVE_MESSAGE), &mut acts);
            } else if now - overlay.accepted_at > overlay.hold_max * 1000.0 {
                self.dismissed = true;
                overlay.leave(Some(LEAVE_MESSAGE), &mut acts);
            }
        } else if found && response == Some("Accepted") {
            overlay.accept(now, &mut acts);
        } else if !found {
            overlay.leave(None, &mut acts);
        }
        acts
    }

    /// L'événement `event` à l'instant `now` (ms) ; ce qu'il y a à faire.
    fn next(&mut self, event: Event<'_>, now: f64) -> Vec<Act> {
        let mut acts = Vec::new();
        if let Event::Read(state) = event {
            return self.read(state, now);
        }
        if matches!(event, Event::Closed) {
            self.overlay = None;
            return acts;
        }
        let Some(overlay) = self.overlay.as_mut() else {
            return acts;
        };
        match event {
            Event::Accepted => overlay.accept(now, &mut acts),
            Event::Declined => overlay.leave(None, &mut acts),
            Event::Settled => {
                overlay.settled = true;
                acts.push(Act::Settle);
                if overlay.enter_after {
                    overlay.enter(&mut acts);
                }
            }
            Event::PageReady if overlay.entering && !overlay.collapsing => {
                overlay.collapsing = true;
                acts.push(Act::Collapse);
            }
            _ => {}
        }
        acts
    }
}

// ---------- page ----------

/// La page : l'overlay, ses minuteurs, et la machine qui décide.
struct Ctx {
    machine: RefCell<Machine>,
    dom: RefCell<Option<Dom>>,
    /// Une lecture est en cours : celle qui arrive pendant elle est perdue.
    busy: Cell<bool>,
    /// L'écran est démonté : plus rien ne s'exécute.
    dead: Arc<AtomicBool>,
    champ_select: RwSignal<bool>,
    auto_opened: StoredValue<bool>,
    navigate: Rc<dyn Fn(&str)>,
}

impl Ctx {
    fn is_dead(&self) -> bool {
        self.dead.load(Ordering::Relaxed)
    }
}

/// L'overlay dans la page, avec ses minuteurs.
struct Dom {
    el: Element,
    /// Instant où le délai pour répondre est échu, ms.
    until: f64,
    total: f64,
    /// La séquence d'acceptation est lancée : le compte à rebours s'arrête.
    accepted: bool,
    tick: Option<IntervalHandle>,
    timeouts: Vec<TimeoutHandle>,
}

impl Dom {
    fn stop_timers(&mut self) {
        if let Some(tick) = self.tick.take() {
            tick.clear();
        }
        for timeout in self.timeouts.drain(..) {
            timeout.clear();
        }
    }
}

fn document() -> Option<web_sys::Document> {
    web_sys::window()?.document()
}

fn query(selector: &str) -> Option<Element> {
    document()?.query_selector(selector).ok().flatten()
}

/// Ouvre la draft ; faux si on y est déjà (rien ne se charge).
fn go_draft(ctx: &Ctx) -> bool {
    let here = web_sys::window().and_then(|window| window.location().pathname().ok());
    if here.as_deref() == Some("/draft") {
        return false;
    }
    ctx.auto_opened.set_value(true);
    (ctx.navigate)("/draft");
    true
}

fn markup(auto: bool) -> String {
    let runes = RUNES.repeat(4);
    let hidden = if auto { "" } else { " hidden" };
    format!(
        r##"
<div class="f-pillar" data-pillar></div>
<div class="f-halo" data-glow="2400"></div>
<div class="f-core" data-core>
  <svg class="f-layer" data-spin="60" viewBox="-360 -360 720 720" aria-hidden="true">
    <circle data-trace="1100" r="350" class="f-ring-a"/>
    <path id="qfRing" d="M0,-332 A332,332 0 1,1 0,332 A332,332 0 1,1 0,-332" fill="none"/>
    <text data-fade data-delay="400" data-ring="2086" class="f-ring-text"><textPath href="#qfRing">{runes}</textPath></text>
    <circle data-trace="1100" data-delay="150" r="314" class="f-ring-b"/>
  </svg>
  <svg class="f-layer" data-spin="-90" viewBox="-360 -360 720 720" aria-hidden="true">
    <path data-glow="1800" d="M0,-290 L170.5,234.6 L-275.8,-89.6 L275.8,-89.6 L-170.5,234.6 Z" class="f-star-glow"/>
    <path data-trace="1500" data-delay="300" d="M0,-290 L170.5,234.6 L-275.8,-89.6 L275.8,-89.6 L-170.5,234.6 Z" class="f-star"/>
    <circle data-trace="1200" data-delay="500" r="290" class="f-circle"/>
    <circle data-trace="1000" data-delay="700" r="112" class="f-circle-in"/>
    <path data-trace="1500" data-delay="450" d="M0,290 L-170.5,-234.6 L275.8,89.6 L-275.8,89.6 L170.5,-234.6 Z" class="f-star-inv"/>
  </svg>
  <svg class="f-layer" viewBox="-360 -360 720 720" aria-hidden="true">
    <circle r="350" class="f-track"/>
    <circle r="350" class="f-count" id="f-count"/>
  </svg>
  <div class="f-shock" data-shock></div><div class="f-shock f-shock-b" data-shock></div>
  <div class="f-text">
    <div class="f-kicker" data-rise data-delay="500">Classée solo/duo</div>
    <div class="f-title" id="f-title" data-pop data-spell data-delay="1300">Partie trouvée</div>
    <div class="f-sub" id="f-sub" data-rise data-delay="800"></div>
  </div>
</div>
<div class="f-actions" data-rise data-delay="900">
  <div class="f-buttons" id="f-buttons">
    <button type="button" class="f-accept" id="f-accept">Accepter</button>
    <button type="button" class="f-decline" id="f-decline">Refuser</button>
  </div>
  <span class="f-auto"{hidden}>Auto-accept du Live Coach actif · acceptation automatique</span>
</div>"##
    )
}

/// Écrit `text` dans l'élément de l'overlay qui répond à `selector`.
fn set_text(ctx: &Ctx, selector: &str, text: &str) {
    let dom = ctx.dom.borrow();
    if let Some(target) = dom
        .as_ref()
        .and_then(|dom| dom.el.query_selector(selector).ok().flatten())
    {
        target.set_text_content(Some(text));
    }
}

/// Écrit une propriété de `style` ; l'anneau est un élément SVG, qui n'est pas un `HtmlElement`.
fn set_style(el: &Element, property: &str, value: &str) {
    let style = js_sys::Reflect::get(el, &"style".into())
        .ok()
        .and_then(|style| style.dyn_into::<web_sys::CssStyleDeclaration>().ok());
    if let Some(style) = style {
        let _ = style.set_property(property, value);
    }
}

/// Compte à rebours : l'anneau se vide, le texte dit les secondes restantes (`tick`).
fn tick(ctx: &Ctx) {
    let dom = ctx.dom.borrow();
    let Some(dom) = dom.as_ref().filter(|dom| !dom.accepted) else {
        return;
    };
    let left = (dom.until - js_sys::Date::now()).max(0.0) / 1000.0;
    let share = if dom.total > 0.0 {
        (left / dom.total).min(1.0)
    } else {
        0.0
    };
    if let Some(count) = dom.el.query_selector("#f-count").ok().flatten() {
        set_style(
            &count,
            "stroke-dashoffset",
            &format!("{:.1}", RING * (1.0 - share)),
        );
    }
    if let Some(sub) = dom.el.query_selector("#f-sub").ok().flatten() {
        sub.set_text_content(Some(&format!("{} s pour répondre", left.ceil())));
    }
}

/// Programme `then` dans `ms` ; il ne part que si l'overlay est encore là (`later`).
fn later(ctx: &Rc<Ctx>, ms: u32, then: impl FnOnce(&Rc<Ctx>) + 'static) {
    let mut dom = ctx.dom.borrow_mut();
    let Some(dom) = dom.as_mut() else {
        return;
    };
    let ctx = Rc::clone(ctx);
    let handle = set_timeout_with_handle(
        move || {
            let present = ctx.dom.borrow().is_some();
            if !ctx.is_dead() && present {
                then(&ctx);
            }
        },
        Duration::from_millis(u64::from(ms)),
    );
    if let Ok(handle) = handle {
        dom.timeouts.push(handle);
    }
}

/// Retire l'overlay de la page et de la machine.
fn close(ctx: &Rc<Ctx>) {
    ctx.machine
        .borrow_mut()
        .next(Event::Closed, js_sys::Date::now());
    let dom = ctx.dom.borrow_mut().take();
    if let Some(mut dom) = dom {
        dom.stop_timers();
        dom.el.remove();
    }
}

fn dispatch(ctx: &Rc<Ctx>, event: Event<'_>) {
    if ctx.is_dead() {
        return;
    }
    let acts = ctx.machine.borrow_mut().next(event, js_sys::Date::now());
    for act in acts {
        run(ctx, act);
    }
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "Act::Show et Act::Leave sont consommés par valeur"
)]
fn run(ctx: &Rc<Ctx>, act: Act) {
    match act {
        Act::Pill(on) => {
            ctx.champ_select.try_set(on);
        }
        Act::Show {
            remaining,
            total,
            auto_accept,
        } => show(ctx, remaining, total, auto_accept),
        Act::PlayAccepted => accepted(ctx),
        Act::Settle => spin(ctx, 1.0),
        Act::Enter => enter(ctx),
        Act::Collapse => collapse(ctx),
        Act::Leave(message) => leave(ctx, message),
    }
}

/// La vitesse des anneaux de l'overlay.
fn spin(ctx: &Ctx, rate: f64) {
    if let Some(dom) = ctx.dom.borrow().as_ref() {
        motion::set_playback_rate(&dom.el, "[data-spin]", rate);
    }
}

/// Ouvre l'overlay : convergence de 90 runes, pilier de lumière, puis impact menthe / magenta et
/// explosion.
fn show(ctx: &Rc<Ctx>, remaining: f64, total: f64, auto: bool) {
    let Some(document) = document() else { return };
    let Ok(el) = document.create_element("div") else {
        return;
    };
    el.set_class_name("f-overlay");
    let _ = el.set_attribute("role", "alertdialog");
    let _ = el.set_attribute("aria-label", "Partie trouvée");
    el.set_inner_html(&markup(auto));
    if document
        .body()
        .is_none_or(|body| body.append_child(&el).is_err())
    {
        return;
    }
    let ticker = Rc::clone(ctx);
    let handle = set_interval_with_handle(move || tick(&ticker), Duration::from_millis(TICK_MS));
    *ctx.dom.borrow_mut() = Some(Dom {
        el: el.clone(),
        until: js_sys::Date::now() + remaining * 1000.0,
        total,
        accepted: false,
        tick: handle.ok(),
        timeouts: Vec::new(),
    });
    tick(ctx);
    motion::intro(&el);
    motion::ambient(&el);
    if motion::reduced() {
        return;
    }
    let Some(core) = el.query_selector("[data-core]").ok().flatten() else {
        return;
    };
    let (cx, cy) = motion::center(&core);
    let (mint, gold, magenta, white) = (
        motion::color("mint"),
        motion::color("gold"),
        motion::color("magenta"),
        motion::color("white"),
    );
    motion::converge(
        cx,
        cy,
        &json!({"n": 90, "radius": 1100, "life": 1500, "colors": [mint, gold]}).to_string(),
    );
    if let Some(pillar) = el.query_selector("[data-pillar]").ok().flatten() {
        let options = json!({
            "duration": 900, "delay": 1000, "easing": motion::ease("entree"), "fill": "backwards",
        });
        motion::animate(
            &pillar,
            r#"[{"transform":"scaleY(0)","opacity":0},{"transform":"scaleY(1)","opacity":1}]"#,
            &options.to_string(),
        );
    }
    later(ctx, 1400, move |ctx| {
        let opts = json!({"color": mint, "comp": magenta});
        motion::impact(cx, cy, &opts.to_string(), None);
        later(ctx, 60, move |_| {
            let opts = json!({
                "n": 200, "speed": 13, "glyphs": 22, "ringR": 560, "ringW": 9,
                "colors": [mint, gold, magenta, white],
            });
            motion::burst(cx, cy, &opts.to_string());
            motion::flash(&magenta, 0.45, 600.0);
            if let Some(view) = query(".view") {
                motion::shake(&view, 9.0, 460.0);
            }
        });
    });
}

/// Acceptation (la mienne, ou celle du Live Coach) : impact, explosion, anneaux ×9, puis l'overlay est
/// tenu.
fn accepted(ctx: &Rc<Ctx>) {
    let el = {
        let mut dom = ctx.dom.borrow_mut();
        let Some(dom) = dom.as_mut() else { return };
        dom.accepted = true;
        dom.el.clone()
    };
    set_text(ctx, "#f-title", "Acceptée");
    set_text(ctx, "#f-sub", "En attente des autres joueurs");
    if let Some(buttons) = el.query_selector("#f-buttons").ok().flatten() {
        let _ = buttons.set_attribute("hidden", "");
    }
    if let Some(count) = el.query_selector("#f-count").ok().flatten() {
        set_style(&count, "visibility", "hidden");
    }
    let reduced = motion::reduced();
    if !reduced {
        motion::seal_with(&el, None, &["mint", "gold", "white", "copper"]);
        if let Some(core) = el.query_selector("[data-core]").ok().flatten() {
            let (cx, cy) = motion::center(&core);
            let (mint, gold, white, magenta) = (
                motion::color("mint"),
                motion::color("gold"),
                motion::color("white"),
                motion::color("magenta"),
            );
            let opts = json!({"color": mint, "comp": magenta, "frameMs": 60});
            motion::impact(cx, cy, &opts.to_string(), query(".view").as_ref());
            later(ctx, 90, move |_| {
                let opts = json!({
                    "n": 340, "speed": 22, "glyphs": 46, "ringR": 1200, "ringW": 12,
                    "ringLife": 1050, "life": 1600, "colors": [mint, white, gold, magenta],
                });
                motion::burst(cx, cy, &opts.to_string());
                motion::flash(&white, 0.8, 720.0);
                if let Some(view) = query(".view") {
                    motion::shake(&view, 16.0, 560.0);
                }
            });
        }
        spin(ctx, 9.0);
    }
    later(ctx, if reduced { 0 } else { SETTLE_MS }, |ctx| {
        dispatch(ctx, Event::Settled);
    });
}

/// Le champ select s'ouvre : la draft se charge sous l'overlay, qui s'effondre ensuite et se retire.
fn enter(ctx: &Rc<Ctx>) {
    if let Some(tick) = ctx
        .dom
        .borrow_mut()
        .as_mut()
        .and_then(|dom| dom.tick.take())
    {
        tick.clear();
    }
    if motion::reduced() {
        go_draft(ctx);
        close(ctx);
        return;
    }
    if !go_draft(ctx) {
        dispatch(ctx, Event::PageReady);
        return;
    }
    let wait = ctx.machine.borrow().enter_wait_ms();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    later(ctx, wait.max(0.0) as u32, |ctx| {
        dispatch(ctx, Event::PageReady);
    });
}

fn collapse(ctx: &Rc<Ctx>) {
    let el = ctx.dom.borrow().as_ref().map(|dom| dom.el.clone());
    if let Some(el) = el {
        let options = json!({
            "duration": COLLAPSE_MS, "easing": "cubic-bezier(.6,0,.8,.2)", "fill": "forwards",
        });
        motion::animate(
            &el,
            r#"[{"opacity":1,"transform":"scale(1)","filter":"brightness(1)"},{"opacity":0,"transform":"scale(.2) rotate(160deg)","filter":"brightness(3)"}]"#,
            &options.to_string(),
        );
    }
    later(ctx, COLLAPSE_MS, close);
}

/// La file n'est plus trouvée (refus, esquive, expiration) : l'overlay s'efface, avec un message si on en
/// donne un.
fn leave(ctx: &Rc<Ctx>, message: Option<&'static str>) {
    if let Some(dom) = ctx.dom.borrow_mut().as_mut() {
        dom.stop_timers();
    }
    if let Some(message) = message {
        set_text(ctx, "#f-sub", message);
    }
    if motion::reduced() {
        close(ctx);
        return;
    }
    let el = ctx.dom.borrow().as_ref().map(|dom| dom.el.clone());
    if let Some(el) = el {
        let options = json!({"duration": FADE_MS, "fill": "forwards"});
        motion::animate(
            &el,
            r#"[{"opacity":1},{"opacity":0}]"#,
            &options.to_string(),
        );
    }
    later(ctx, FADE_MS, close);
}

/// Relit l'état du client ; une lecture qui arrive pendant une autre est perdue.
fn refresh(ctx: &Rc<Ctx>) {
    if ctx.is_dead() || ctx.busy.replace(true) {
        return;
    }
    let ctx = Rc::clone(ctx);
    leptos::task::spawn_local(async move {
        let read = api::found_state().await;
        ctx.busy.set(false);
        if let Ok(state) = read {
            dispatch(&ctx, Event::Read(&state));
        }
    });
}

/// Répond à la partie trouvée : accepter ou refuser. Un refus du client s'écrit sous le titre.
fn answer(ctx: &Rc<Ctx>, name: &'static str) {
    let ctx = Rc::clone(ctx);
    leptos::task::spawn_local(async move {
        let result = api::found_answer(name).await;
        if ctx.is_dead() {
            return;
        }
        match result {
            Ok(()) if name == "accept" => dispatch(&ctx, Event::Accepted),
            Ok(()) => dispatch(&ctx, Event::Declined),
            Err(refusal) => set_text(&ctx, "#f-sub", &refusal.message),
        }
    });
}

/// La pastille « Champ select en cours » de la barre de titre : elle ouvre la draft.
#[component]
pub(crate) fn CenterPill() -> impl IntoView {
    let champ_select = expect_context::<ChampSelect>().0;
    let navigate = use_navigate();
    view! {
        <button
            type="button"
            class="chip chip-ok tb-pill"
            id="tb-center"
            hidden=move || !champ_select.get()
            title="Ouvrir la draft"
            on:click=move |_| {
                let here = web_sys::window().and_then(|window| window.location().pathname().ok());
                if here.as_deref() != Some("/draft") {
                    navigate("/draft", NavigateOptions::default());
                }
            }
        >
            <span class="dot"></span>
            "Champ select en cours"
        </button>
    }
}

/// L'overlay de la partie trouvée, au-dessus de tous les écrans. Ne dessine rien lui-même : l'overlay est
/// créé dans le `body`, comme `found.js`.
#[component]
pub(crate) fn Found() -> impl IntoView {
    let lcu = expect_context::<LcuFeed>().0;
    let navigate = use_navigate();
    let path = use_location().pathname;
    let dead = Arc::new(AtomicBool::new(false));
    let ctx = Rc::new(Ctx {
        machine: RefCell::default(),
        dom: RefCell::new(None),
        busy: Cell::new(false),
        dead: Arc::clone(&dead),
        champ_select: expect_context::<ChampSelect>().0,
        auto_opened: expect_context::<AutoOpened>().0,
        navigate: Rc::new(move |to| navigate(to, NavigateOptions::default())),
    });

    // Un événement du client : relecture.
    let heard = Rc::clone(&ctx);
    Effect::new(move |first: Option<()>| {
        let uri = lcu.get();
        let concerned = ["gameflow", "ready-check", "champ-select"]
            .iter()
            .any(|word| uri.contains(word));
        if first.is_some() && concerned {
            refresh(&heard);
        }
    });
    // La draft est en place : l'overlay peut s'effondrer (à l'image suivante, la route est dans le DOM).
    let routed = Rc::clone(&ctx);
    Effect::new(move |_| {
        if path.get() == "/draft" {
            let ctx = Rc::clone(&routed);
            request_animation_frame(move || dispatch(&ctx, Event::PageReady));
        }
    });
    refresh(&ctx);
    let polled = Rc::clone(&ctx);
    let poll = set_interval_with_handle(
        move || refresh(&polled),
        Duration::from_millis(u64::from(QUEUE_POLL_MS)),
    )
    .ok();
    let clicked = Rc::clone(&ctx);
    let click = window_event_listener(ev::click, move |event| {
        let Some(target) = event
            .target()
            .and_then(|target| target.dyn_into::<Element>().ok())
        else {
            return;
        };
        let on = |id: &str| target.closest(id).ok().flatten().is_some();
        if on("#f-accept") {
            answer(&clicked, "accept");
        } else if on("#f-decline") {
            answer(&clicked, "decline");
        }
    });
    on_cleanup(move || {
        dead.store(true, Ordering::Relaxed);
        if let Some(poll) = poll {
            poll.clear();
        }
        click.remove();
    });
}

#[cfg(test)]
mod tests {
    use ls_domain::view::ReadyCheck;

    use super::*;

    const HOLD: f64 = 30.0;

    fn state(phase: &str, check: Option<(&str, &str)>) -> FoundState {
        FoundState {
            phase: Some(phase.to_owned()),
            ready_check: check.map(|(state, response)| ReadyCheck {
                state: Some(state.to_owned()),
                response: Some(response.to_owned()),
            }),
            remaining: 8.0,
            total: 10.0,
            hold_max: HOLD,
            enter_wait: 1.5,
            auto_accept: false,
        }
    }

    fn found() -> FoundState {
        state("ReadyCheck", Some(("InProgress", "None")))
    }

    fn shown() -> Act {
        Act::Show {
            remaining: 8.0,
            total: 10.0,
            auto_accept: false,
        }
    }

    fn read(machine: &mut Machine, state: &FoundState, now: f64) -> Vec<Act> {
        machine.next(Event::Read(state), now)
    }

    #[test]
    fn la_partie_trouvee_ouvre_l_overlay_une_seule_fois() {
        let mut machine = Machine::default();
        assert_eq!(
            read(&mut machine, &found(), 0.0),
            [Act::Pill(false), shown()]
        );
        assert_eq!(read(&mut machine, &found(), 250.0), [Act::Pill(false)]);
        let none = state("None", None);
        assert_eq!(
            read(&mut Machine::default(), &none, 0.0),
            [Act::Pill(false)]
        );
    }

    #[test]
    fn une_acceptation_deja_faite_joue_la_sequence_a_l_ouverture() {
        let mut machine = Machine::default();
        let accepted = state("ReadyCheck", Some(("InProgress", "Accepted")));
        assert_eq!(
            read(&mut machine, &accepted, 0.0),
            [Act::Pill(false), shown(), Act::PlayAccepted]
        );
        // L'auto-accept ou le clic qui suit ne rejoue rien.
        assert!(machine.next(Event::Accepted, 10.0).is_empty());
    }

    #[test]
    fn ma_reponse_lance_la_sequence_puis_l_overlay_est_tenu() {
        let mut machine = Machine::default();
        read(&mut machine, &found(), 0.0);
        assert_eq!(machine.next(Event::Accepted, 100.0), [Act::PlayAccepted]);
        assert_eq!(machine.next(Event::Settled, 1300.0), [Act::Settle]);
        // Le ready-check n'a plus d'importance : seule la phase compte.
        let held = state("ReadyCheck", None);
        assert_eq!(read(&mut machine, &held, 5000.0), [Act::Pill(false)]);
    }

    #[test]
    fn un_refus_efface_l_overlay_sans_message() {
        let mut machine = Machine::default();
        read(&mut machine, &found(), 0.0);
        assert_eq!(machine.next(Event::Declined, 10.0), [Act::Leave(None)]);
        assert!(machine.next(Event::Declined, 20.0).is_empty());
        // Le ready-check refusé n'est plus « trouvé » : rien ne rouvre.
        machine.next(Event::Closed, 500.0);
        let declined = state("ReadyCheck", Some(("InProgress", "Declined")));
        assert_eq!(read(&mut machine, &declined, 600.0), [Act::Pill(false)]);
    }

    #[test]
    fn la_file_qui_reprend_ou_la_partie_esquivee_efface_l_overlay() {
        let mut machine = Machine::default();
        read(&mut machine, &found(), 0.0);
        let queue = state("Matchmaking", None);
        assert_eq!(
            read(&mut machine, &queue, 1000.0),
            [Act::Pill(false), Act::Leave(None)]
        );

        // Après l'acceptation, la phase qui quitte `ReadyCheck` dit pourquoi.
        let mut machine = Machine::default();
        read(&mut machine, &found(), 0.0);
        machine.next(Event::Accepted, 100.0);
        assert_eq!(
            read(&mut machine, &queue, 2000.0),
            [Act::Pill(false), Act::Leave(Some(LEAVE_MESSAGE))]
        );
    }

    #[test]
    fn la_garde_hold_max_ferme_l_overlay_et_il_ne_se_rouvre_pas_dans_le_meme_ready_check() {
        let mut machine = Machine::default();
        read(&mut machine, &found(), 0.0);
        machine.next(Event::Accepted, 0.0);
        let held = state("ReadyCheck", Some(("InProgress", "Accepted")));
        assert_eq!(read(&mut machine, &held, HOLD * 1000.0), [Act::Pill(false)]);
        assert_eq!(
            read(&mut machine, &held, HOLD * 1000.0 + 1.0),
            [Act::Pill(false), Act::Leave(Some(LEAVE_MESSAGE))]
        );
        machine.next(Event::Closed, 31_000.0);
        assert_eq!(read(&mut machine, &found(), 32_000.0), [Act::Pill(false)]);
        // Un autre ready-check (la phase a quitté `ReadyCheck` entre-temps) rouvre l'overlay.
        read(&mut machine, &state("Matchmaking", None), 40_000.0);
        assert_eq!(
            read(&mut machine, &found(), 50_000.0),
            [Act::Pill(false), shown()]
        );
    }

    #[test]
    fn le_champ_select_attend_la_fin_de_la_sequence_puis_la_draft_avant_l_effondrement() {
        let mut machine = Machine::default();
        read(&mut machine, &found(), 0.0);
        let draft = state("ChampSelect", None);
        // Le Live Coach a accepté avant nous : la séquence se joue, l'entrée attend sa fin.
        assert_eq!(
            read(&mut machine, &draft, 100.0),
            [Act::Pill(true), Act::PlayAccepted]
        );
        assert_eq!(
            machine.next(Event::Settled, 1300.0),
            [Act::Settle, Act::Enter]
        );
        // La draft n'est pas là : rien ne s'effondre, l'attente ou la page le déclenche, une fois.
        assert_eq!(read(&mut machine, &draft, 1400.0), [Act::Pill(true)]);
        assert_eq!(machine.next(Event::PageReady, 1500.0), [Act::Collapse]);
        assert!(machine.next(Event::PageReady, 1600.0).is_empty());
        assert!((machine.enter_wait_ms() - 1500.0).abs() < f64::EPSILON);
        machine.next(Event::Closed, 2100.0);
        assert!(machine.overlay.is_none());
    }

    #[test]
    fn le_champ_select_apres_la_sequence_ouvre_la_draft_tout_de_suite() {
        let mut machine = Machine::default();
        read(&mut machine, &found(), 0.0);
        machine.next(Event::Accepted, 0.0);
        machine.next(Event::Settled, 1200.0);
        assert_eq!(
            read(&mut machine, &state("ChampSelect", None), 2000.0),
            [Act::Pill(true), Act::Enter]
        );
    }

    #[test]
    fn sans_overlay_les_evenements_de_page_sont_sans_effet() {
        let mut machine = Machine::default();
        for event in [
            Event::Accepted,
            Event::Declined,
            Event::Settled,
            Event::PageReady,
            Event::Closed,
        ] {
            assert!(machine.next(event, 0.0).is_empty());
        }
    }
}
