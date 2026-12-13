//! Transition de page « signature » (`transition.js`, SPEC-21 tâche 94) : à chaque navigation, le contenu
//! s'assombrit pendant qu'un cercle runique se trace et que des runes convergent, le cercle implose, la
//! route change, puis une onde de choc ouvre la nouvelle page par un `clip-path` circulaire.
//!
//! Les liens passent par [`go`] : première moitié, route changée à `TRANSITION_SWAP_MS`, seconde moitié.
//! Un clic pendant la transition est mis en attente et joué juste après, jamais perdu ; en mode Réduit,
//! le changement est instantané. La suite des étapes est un automate pur ([`Machine`]), testé sans DOM.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use leptos::ev::MouseEvent;
use leptos::leptos_dom::helpers::{request_animation_frame, set_timeout};
use leptos::prelude::{ArcRwSignal, Get as _, Update as _};
use leptos_router::NavigateOptions;
use leptos_router::hooks::use_navigate;
use ls_domain::config::client::{
    NAV_WIDTH_PX, TRANSITION_DARKEN_MS, TRANSITION_OPEN_MS, TRANSITION_RUNES, TRANSITION_SLIDE_MS,
    TRANSITION_SWAP_MS,
};
use wasm_bindgen::JsCast as _;
use web_sys::{Element, HtmlElement};

use crate::motion;

/// Où en est la transition.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Stage {
    /// Aucune transition.
    #[default]
    Idle,
    /// Première moitié ; la page de ce chemin s'ouvrira ensuite.
    Leaving(String),
    /// Seconde moitié : la nouvelle page est en place.
    Opening,
}

/// Ce que l'appelant doit faire après un événement de l'automate.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// Rien.
    Nothing,
    /// Changer de route tout de suite (mode Réduit).
    Navigate(String),
    /// Jouer la première moitié et programmer le changement de route.
    Leave,
    /// Changer de route, puis jouer la seconde moitié.
    Swap(String),
    /// La transition est finie et rien n'attend : retirer le voile.
    Rest,
}

/// Automate de la transition : un seul mouvement à la fois, le dernier clic attendu est gardé.
#[derive(Debug, Default)]
struct Machine {
    stage: Stage,
    queued: Option<String>,
}

impl Machine {
    /// Clic sur un lien vers `path`.
    fn click(&mut self, path: String, reduced: bool) -> Step {
        if reduced {
            return Step::Navigate(path);
        }
        if self.stage == Stage::Idle {
            self.stage = Stage::Leaving(path);
            return Step::Leave;
        }
        self.queued = Some(path);
        Step::Nothing
    }

    /// La première moitié est jouée (`TRANSITION_SWAP_MS`).
    fn swap_due(&mut self) -> Step {
        match std::mem::take(&mut self.stage) {
            Stage::Leaving(path) => {
                self.stage = Stage::Opening;
                Step::Swap(path)
            }
            other => {
                self.stage = other;
                Step::Nothing
            }
        }
    }

    /// La seconde moitié est jouée (`TRANSITION_OPEN_MS`) : le clic en attente part aussitôt.
    fn open_done(&mut self) -> Step {
        if self.stage != Stage::Opening {
            return Step::Nothing;
        }
        self.stage = Stage::Idle;
        match self.queued.take() {
            Some(next) => {
                self.stage = Stage::Leaving(next);
                Step::Leave
            }
            None => Step::Rest,
        }
    }
}

/// Changement de route du routeur.
type Navigator = Rc<dyn Fn(&str)>;

thread_local! {
    static MACHINE: RefCell<Machine> = RefCell::new(Machine::default());
    static NAVIGATE: RefCell<Option<Navigator>> = const { RefCell::new(None) };
    /// La transition est partie de la draft (sans navigation) : la navigation reviendra en glissant.
    static FROM_DRAFT: Cell<bool> = const { Cell::new(false) };
    /// Combien de fois un lien a mené à l'adresse déjà ouverte.
    static REVISITS: ArcRwSignal<u32> = ArcRwSignal::new(0);
}

/// À lire dans l'effet qui charge un écran : le routeur ne prévient pas quand un lien mène à l'adresse déjà
/// ouverte, alors que l'écran a pu changer sans elle (un pool créé puis ouvert).
pub(crate) fn track_revisits() {
    REVISITS.with(ArcRwSignal::get);
}

/// Branche le routeur : à appeler une fois, sous le `Router`.
pub(crate) fn install() {
    let navigate = use_navigate();
    let navigate: Navigator = Rc::new(move |path| navigate(path, NavigateOptions::default()));
    NAVIGATE.with(|slot| *slot.borrow_mut() = Some(navigate));
}

/// Navigue vers `path` avec la transition.
pub(crate) fn go(path: &str) {
    let reduced = motion::reduced();
    let step = MACHINE.with(|machine| machine.borrow_mut().click(path.to_owned(), reduced));
    run(step);
}

/// Gestionnaire de clic d'un lien interne : la transition remplace le changement de page du navigateur.
pub(crate) fn on_click(path: String) -> impl Fn(MouseEvent) + 'static {
    move |event| {
        event.prevent_default();
        go(&path);
    }
}

/// Vrai si `path` est l'adresse déjà ouverte.
fn is_current(path: &str) -> bool {
    let Some(href) = web_sys::window().and_then(|window| window.location().href().ok()) else {
        return false;
    };
    web_sys::Url::new_with_base(path, &href).is_ok_and(|target| target.href() == href)
}

fn navigate(path: &str) {
    if is_current(path) {
        REVISITS.with(|count| count.update(|count| *count += 1));
        return;
    }
    NAVIGATE.with(|slot| {
        if let Some(navigate) = slot.borrow().as_ref() {
            navigate(path);
        }
    });
}

fn after(ms: u32, then: impl FnOnce() + 'static) {
    set_timeout(then, Duration::from_millis(u64::from(ms)));
}

fn step_of(event: impl FnOnce(&mut Machine) -> Step) -> Step {
    MACHINE.with(|machine| event(&mut machine.borrow_mut()))
}

fn run(step: Step) {
    match step {
        Step::Nothing => {}
        Step::Navigate(path) => navigate(&path),
        Step::Leave => {
            start();
            after(TRANSITION_SWAP_MS, || run(step_of(Machine::swap_due)));
        }
        Step::Swap(path) => {
            navigate(&path);
            // La route est changée : la page est dans le DOM à l'image suivante.
            request_animation_frame(|| {
                arrive();
                after(TRANSITION_OPEN_MS, || run(step_of(Machine::open_done)));
            });
        }
        Step::Rest => set_opacity(ensure_veil().as_ref(), "0"),
    }
}

// ---------- rendu ----------

fn document() -> Option<web_sys::Document> {
    web_sys::window()?.document()
}

fn query(selector: &str) -> Option<Element> {
    document()?.query_selector(selector).ok().flatten()
}

fn set_opacity(element: Option<&Element>, value: &str) {
    if let Some(style) = element
        .and_then(|el| el.dyn_ref::<HtmlElement>())
        .map(HtmlElement::style)
    {
        let _ = style.set_property("opacity", value);
    }
}

/// Le voile : un calque qui ne capte jamais les clics, créé à la première transition.
fn ensure_veil() -> Option<Element> {
    if let Some(veil) = query(".tr-veil") {
        return Some(veil);
    }
    let document = document()?;
    let veil = document.create_element("div").ok()?;
    veil.set_class_name("tr-veil");
    let _ = veil.set_attribute("aria-hidden", "true");
    let ring = "ᚠ ᚢ ᚦ ᚨ ᚱ ᚲ ᚷ ᚹ ᚺ ᚾ ᛁ ᛃ ᛇ ᛈ ᛉ ᛊ ᛏ ᛒ ᛖ ᛗ ᛚ ᛜ ᛞ ᛟ ".repeat(2);
    veil.set_inner_html(&format!(
        r##"
<div class="tr-glow" data-vglow></div>
<svg class="tr-sig" data-vsig viewBox="-260 -260 520 520">
  <circle data-vtrace r="240" class="tr-a"/>
  <path id="veilRing" d="M0,-222 A222,222 0 1,1 0,222 A222,222 0 1,1 0,-222" fill="none"/>
  <text data-ring="1394" class="tr-text"><textPath href="#veilRing">{ring}</textPath></text>
  <circle data-vtrace r="204" class="tr-b"/>
  <path data-vtrace d="M0,-204 L119.9,165 L-194,-63 L194,-63 L-119.9,165 Z" class="tr-star"/>
  <path data-vtrace d="M0,204 L-119.9,-165 L194,63 L-194,63 L119.9,-165 Z" class="tr-star-inv"/>
  <circle data-vtrace r="74" class="tr-c"/>
</svg>"##
    ));
    document.body()?.append_child(&veil).ok()?;
    Some(veil)
}

/// Première moitié : le contenu s'assombrit, le cercle se trace, les runes convergent, il implose.
fn start() {
    FROM_DRAFT
        .with(|from| from.set(document().is_some_and(|d| d.get_element_by_id("draft").is_some())));
    let Some(layer) = ensure_veil() else { return };
    set_opacity(Some(&layer), "1");
    let sig = layer.query_selector("[data-vsig]").ok().flatten();
    let glow = layer.query_selector("[data-vglow]").ok().flatten();
    motion::cancel_animations(&layer, true);
    if let Ok(traces) = layer.query_selector_all("[data-vtrace]") {
        for index in 0..traces.length() {
            if let Some(node) = traces
                .item(index)
                .and_then(|n| n.dyn_into::<Element>().ok())
            {
                motion::trace(&node, 520.0, f64::from(index) * 70.0);
            }
        }
    }
    motion::fix_rings(&layer);
    if let Some(sig) = &sig {
        let (cx, cy) = motion::center(sig);
        let options = format!(r#"{{"n":{TRANSITION_RUNES},"radius":760,"life":760}}"#);
        motion::converge(cx, cy, &options);
    }
    let entree = motion::ease("entree");
    if let Some(glow) = &glow {
        motion::animate(
            glow,
            r#"[{"opacity":0,"transform":"scale(.4)"},{"opacity":1,"transform":"scale(1)"}]"#,
            &format!(r#"{{"duration":620,"easing":"{entree}","fill":"forwards"}}"#),
        );
    }
    if let Some(sig) = &sig {
        motion::animate(
            sig,
            r#"[{"transform":"rotate(-140deg) scale(.7)"},{"transform":"rotate(0deg) scale(1)","offset":0.78},{"transform":"rotate(120deg) scale(.06)"}]"#,
            &format!(
                r#"{{"duration":{TRANSITION_SWAP_MS},"easing":"cubic-bezier(.5,0,.75,0)","fill":"forwards"}}"#
            ),
        );
    }
    if let Some(page) = query(".page") {
        motion::animate(
            &page,
            r#"[{"opacity":1,"transform":"scale(1)","filter":"brightness(1)"},{"opacity":0,"transform":"scale(.92)","filter":"brightness(.4)"}]"#,
            &format!(
                r#"{{"duration":{TRANSITION_DARKEN_MS},"easing":"{}","fill":"forwards"}}"#,
                motion::ease("standard")
            ),
        );
    }
}

/// Seconde moitié, la nouvelle page est en place : explosion, éclair, secousse, ouverture circulaire.
fn arrive() {
    let Some(layer) = ensure_veil() else { return };
    let entree = motion::ease("entree");
    if let Some(sig) = layer.query_selector("[data-vsig]").ok().flatten() {
        let (cx, cy) = motion::center(&sig);
        let colors = ["copper", "gold", "violet", "white"]
            .map(|name| format!("\"{}\"", motion::color(name)));
        motion::burst(
            cx,
            cy,
            &format!(
                r#"{{"n":240,"speed":17,"glyphs":30,"ringR":950,"ringW":10,"ringLife":950,"life":1400,"colors":[{}]}}"#,
                colors.join(",")
            ),
        );
    }
    motion::flash(&motion::color("copper"), 0.5, 560.0);
    if let Some(view) = query("#view") {
        motion::shake(&view, 8.0, 460.0);
    }
    if let Some(glow) = layer.query_selector("[data-vglow]").ok().flatten() {
        motion::animate(
            &glow,
            r#"[{"opacity":1,"transform":"scale(1)"},{"opacity":0,"transform":"scale(4)"}]"#,
            &format!(r#"{{"duration":700,"easing":"{entree}","fill":"forwards"}}"#),
        );
    }
    if let Some(page) = query(".page") {
        // Même route : le routeur a gardé la page, que la première moitié laisserait invisible.
        motion::cancel_animations(&page, false);
        motion::animate(
            &page,
            r#"[{"clipPath":"circle(0% at 50% 50%)","filter":"brightness(2.2)"},{"clipPath":"circle(40% at 50% 50%)","filter":"brightness(1.3)","offset":0.45},{"clipPath":"circle(75% at 50% 50%)","filter":"brightness(1)"}]"#,
            &format!(r#"{{"duration":{TRANSITION_OPEN_MS},"easing":"{entree}"}}"#),
        );
    }
    // À la sortie de la draft (sans navigation), la navigation revient en glissant.
    if let Some(nav) = query(".nav").filter(|_| FROM_DRAFT.with(Cell::get)) {
        motion::animate(
            &nav,
            &format!(r#"[{{"transform":"translateX(-{NAV_WIDTH_PX}px)"}},{{"transform":"none"}}]"#),
            &format!(r#"{{"duration":{TRANSITION_SLIDE_MS},"easing":"{entree}"}}"#),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> String {
        text.to_owned()
    }

    #[test]
    fn un_clic_au_repos_joue_la_transition_complete() {
        let mut machine = Machine::default();
        assert_eq!(machine.click(path("/draft"), false), Step::Leave);
        assert_eq!(machine.swap_due(), Step::Swap(path("/draft")));
        assert_eq!(machine.open_done(), Step::Rest);
        // Revenue au repos : le clic suivant repart de zéro.
        assert_eq!(machine.click(path("/"), false), Step::Leave);
    }

    #[test]
    fn un_clic_pendant_la_transition_est_garde_puis_joue_juste_apres() {
        let mut machine = Machine::default();
        assert_eq!(machine.click(path("/draft"), false), Step::Leave);
        // Première moitié : le clic attend, le dernier remplace l'avant-dernier.
        assert_eq!(machine.click(path("/en-partie"), false), Step::Nothing);
        assert_eq!(machine.click(path("/"), false), Step::Nothing);
        assert_eq!(machine.swap_due(), Step::Swap(path("/draft")));
        // Seconde moitié : même règle.
        assert_eq!(machine.click(path("/en-partie"), false), Step::Nothing);
        assert_eq!(machine.open_done(), Step::Leave);
        assert_eq!(machine.swap_due(), Step::Swap(path("/en-partie")));
        assert_eq!(machine.open_done(), Step::Rest);
    }

    #[test]
    fn le_mode_reduit_change_de_route_sans_transition() {
        let mut machine = Machine::default();
        assert_eq!(
            machine.click(path("/draft"), true),
            Step::Navigate(path("/draft"))
        );
        assert_eq!(machine.stage, Stage::Idle);
        assert_eq!(machine.queued, None);
    }

    #[test]
    fn un_minuteur_en_retard_ne_fait_rien() {
        let mut machine = Machine::default();
        assert_eq!(machine.swap_due(), Step::Nothing);
        assert_eq!(machine.open_done(), Step::Nothing);
        machine.click(path("/draft"), false);
        assert_eq!(
            machine.open_done(),
            Step::Nothing,
            "pas avant le changement de route"
        );
        assert_eq!(machine.swap_due(), Step::Swap(path("/draft")));
        assert_eq!(machine.swap_due(), Step::Nothing, "une seule fois");
    }
}
