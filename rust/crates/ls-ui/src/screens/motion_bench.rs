//! Banc `/_motion` (`motion_bench.html` et `motion_bench.js`, critère 11 de SPEC-21) : le temps d'image de
//! quatre scènes d'animation (braises, 1 600 particules, tracé et plume, sceau), médiane, p95, p99 et
//! maximum, et le nombre d'images au-delà du budget. Sans entrée de navigation : on l'ouvre par son adresse.
//! Le réglage Motion est ignoré pendant la mesure ; les quantiles sont une fonction pure (testée).

use std::cell::RefCell;
use std::rc::Rc;

use js_sys::JSON;
use leptos::prelude::*;
use ls_domain::config::client::{MOTION_BENCH_SCENE_S, MOTION_BUDGET_MS};
use wasm_bindgen::prelude::*;
use web_sys::Element;

use crate::{motion, shell};

#[wasm_bindgen]
extern "C" {
    /// `Motion.intro` avec ses options, pour ignorer le réglage Motion de la page.
    #[wasm_bindgen(js_namespace = Motion, js_name = intro)]
    fn bench_intro(root: &Element, opts: &JsValue);
    /// `Motion.seal` avec ses options.
    #[wasm_bindgen(js_namespace = Motion, js_name = seal)]
    fn bench_seal(root: &Element, opts: &JsValue);
}

/// Une scène du banc : sa clé (`data-scene`) et le texte de son bouton, qui titre sa ligne.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    Embers,
    Particles,
    Trace,
    Seal,
}

impl Scene {
    const ALL: [Self; 4] = [Self::Embers, Self::Particles, Self::Trace, Self::Seal];

    fn key(self) -> &'static str {
        match self {
            Self::Embers => "braises",
            Self::Particles => "particules",
            Self::Trace => "trace",
            Self::Seal => "sceau",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Embers => "Braises",
            Self::Particles => "1 600 particules",
            Self::Trace => "Tracé et plume",
            Self::Seal => "Sceau",
        }
    }

    /// Lance la scène (`SCENES` de `motion_bench.js`).
    fn start(self) {
        let document = web_sys::window().and_then(|window| window.document());
        let by_id = |id: &str| document.as_ref().and_then(|d| d.get_element_by_id(id));
        let on = JSON::parse(r#"{"sp":1,"reduced":false}"#).unwrap_or(JsValue::UNDEFINED);
        match self {
            Self::Embers => motion::embers(2.0),
            Self::Particles => {
                let size = |value: Result<JsValue, JsValue>| value.ok().and_then(|v| v.as_f64());
                let window = web_sys::window();
                let width = window.as_ref().and_then(|w| size(w.inner_width()));
                let height = window.as_ref().and_then(|w| size(w.inner_height()));
                let life = scene_ms() * 1.5;
                motion::burst(
                    width.unwrap_or_default() / 2.0,
                    height.unwrap_or_default() / 2.0,
                    &format!(r#"{{"n":1600,"speed":9,"life":{life},"ring":false,"size":2.4}}"#),
                );
            }
            Self::Trace => {
                let path = document
                    .as_ref()
                    .and_then(|d| d.query_selector("[data-bench-trace]").ok().flatten());
                if let Some(path) = path {
                    let _ = path.set_attribute("data-trace", &scene_ms().to_string());
                    if let Some(stage) = path.parent_element() {
                        bench_intro(&stage, &on);
                    }
                }
            }
            Self::Seal => {
                if let Some(seal) = by_id("bench-seal") {
                    bench_seal(
                        &seal,
                        &JSON::parse(r#"{"sp":1}"#).unwrap_or(JsValue::UNDEFINED),
                    );
                }
            }
        }
    }
}

/// Durée d'une scène, en ms.
fn scene_ms() -> f64 {
    f64::from(MOTION_BENCH_SCENE_S) * 1000.0
}

/// Le quantile `q` d'une liste triée : `sorted[min(n - 1, floor(q * n))]` ; 0 si elle est vide.
fn quantile(sorted: &[f64], q: f64) -> f64 {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "un rang dans une liste de quelques centaines d'images"
    )]
    let rank = (q * sorted.len() as f64).floor() as usize;
    sorted
        .get(rank.min(sorted.len().saturating_sub(1)))
        .copied()
        .unwrap_or_default()
}

/// `toFixed(1)` de JavaScript : l'arrondi d'une égalité exacte (`16.25`) va vers le haut.
#[allow(
    clippy::float_cmp,
    reason = "une égalité exacte : seule elle diffère de `format!`"
)]
fn fixed(value: f64) -> String {
    let tenths = value * 10.0;
    if (value * 4.0).fract() == 0.0 && tenths.fract() == 0.5 {
        return format!("{:.1}", (tenths + 0.5).floor() / 10.0);
    }
    format!("{value:.1}")
}

/// Les cellules d'une ligne de résultat après le titre : images, médiane, p95, p99, maximum, images
/// au-delà du budget (`report` de `motion_bench.js`).
fn report(deltas: &[f64], budget: f64) -> [String; 6] {
    let mut sorted = deltas.to_vec();
    sorted.sort_by(f64::total_cmp);
    [
        sorted.len().to_string(),
        fixed(quantile(&sorted, 0.5)),
        fixed(quantile(&sorted, 0.95)),
        fixed(quantile(&sorted, 0.99)),
        fixed(sorted.last().copied().unwrap_or_default()),
        sorted
            .iter()
            .filter(|delta| **delta > budget)
            .count()
            .to_string(),
    ]
}

/// Les images vues pendant une scène.
#[derive(Default)]
struct Frames {
    start: Option<f64>,
    last: Option<f64>,
    deltas: Vec<f64>,
}

impl Frames {
    /// Note l'image à l'instant `now` ; vrai quand la scène a duré `duration` ms.
    fn push(&mut self, now: f64, duration: f64) -> bool {
        let start = *self.start.get_or_insert(now);
        if let Some(last) = self.last {
            self.deltas.push(now - last);
        }
        self.last = Some(now);
        now - start >= duration
    }
}

/// Une image de plus : `done` reçoit les écarts quand la scène est finie (la première image paie le
/// démarrage de la scène, son écart est écarté).
fn frame(frames: Rc<RefCell<Frames>>, done: Box<dyn FnOnce(Vec<f64>)>) {
    let Some(window) = web_sys::window() else {
        done(Vec::new());
        return;
    };
    let step = Closure::once_into_js(move |now: f64| {
        if frames.borrow_mut().push(now, scene_ms()) {
            let mut deltas = std::mem::take(&mut frames.borrow_mut().deltas);
            if !deltas.is_empty() {
                deltas.remove(0);
            }
            done(deltas);
        } else {
            frame(frames, done);
        }
    });
    let _ = window.request_animation_frame(step.unchecked_ref());
}

/// Mesure les scènes de `keys` l'une après l'autre, une ligne de résultat chacune.
fn run(keys: &[Scene], rows: RwSignal<Vec<(Scene, [String; 6])>>, busy: StoredValue<bool>) {
    let Some((scene, rest)) = keys.split_first() else {
        busy.try_set_value(false);
        return;
    };
    let (scene, rest) = (*scene, rest.to_vec());
    scene.start();
    frame(
        Rc::default(),
        Box::new(move |deltas| {
            // Les braises retrouvent leur débit.
            shell::sync_embers();
            if rows.is_disposed() {
                return;
            }
            rows.update(|rows| rows.push((scene, report(&deltas, MOTION_BUDGET_MS))));
            run(&rest, rows, busy);
        }),
    );
}

/// Le banc d'animations.
#[component]
pub(crate) fn MotionBench() -> impl IntoView {
    let rows = RwSignal::new(Vec::<(Scene, [String; 6])>::new());
    let busy = StoredValue::new(false);
    let start = move |keys: Vec<Scene>| {
        if !busy.get_value() {
            busy.set_value(true);
            run(&keys, rows, busy);
        }
    };
    let buttons = Scene::ALL
        .into_iter()
        .map(|scene| {
            view! {
                <button
                    type="button"
                    class="bench-btn"
                    data-scene=scene.key()
                    on:click=move |_| start(vec![scene])
                >
                    {scene.label()}
                </button>
                " "
            }
        })
        .collect_view();
    let intro = format!(
        "Temps d'image par scène (critère 11 de SPEC-21 : p95 ≤ {MOTION_BUDGET_MS} ms). Chaque scène dure {MOTION_BENCH_SCENE_S} s ; le réglage Motion est ignoré pendant la mesure."
    );
    view! {
        <main class="page">
            <h1>"Banc motion"</h1>
            <p class="muted">{intro}</p>
            <p>
                {buttons}
                " "
                <button
                    type="button"
                    class="bench-btn"
                    id="bench-all"
                    on:click=move |_| start(Scene::ALL.to_vec())
                >
                    "Tout mesurer"
                </button>
            </p>
            <table
                class="bench"
                id="bench-results"
                data-budget=MOTION_BUDGET_MS.to_string()
                data-scene-ms=scene_ms().to_string()
            >
                <thead>
                    <tr>
                        <th>"Scène"</th>
                        <th>"Images"</th>
                        <th>"Médiane"</th>
                        <th>"p95"</th>
                        <th>"p99"</th>
                        <th>"Max"</th>
                        <th>"> budget"</th>
                    </tr>
                </thead>
                <tbody>
                    {move || {
                        rows.get()
                            .into_iter()
                            .map(|(scene, cells)| {
                                view! {
                                    <tr data-scene=scene.key()>
                                        <td>{scene.label()}</td>
                                        {cells.map(|cell| view! { <td>{cell}</td> }).to_vec()}
                                    </tr>
                                }
                            })
                            .collect_view()
                    }}
                </tbody>
            </table>
            <svg id="bench-stage" viewBox="0 0 600 120" width="600" height="120" aria-hidden="true">
                <path
                    d="M10,100 C100,10 200,110 300,60 S500,10 590,90 S400,115 200,30"
                    fill="none"
                    stroke="var(--copper)"
                    stroke-width="3"
                    data-bench-trace=""
                />
            </svg>
            <div id="bench-seal" class="bench-seal" aria-hidden="true">
                // `data-seal` et non `data-bench-seal` du gabarit Python, où `Motion.seal` ne trouve rien à mesurer.
                <span class="rune" data-seal="">"ᛞ"</span>
            </div>
        </main>
    }
}

#[cfg(test)]
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;

    #[test]
    fn les_quantiles_suivent_le_banc_javascript() {
        let sorted: Vec<f64> = (1..=100).map(f64::from).collect();
        assert_eq!(quantile(&sorted, 0.5), 51.0);
        assert_eq!(quantile(&sorted, 0.95), 96.0);
        assert_eq!(quantile(&sorted, 0.99), 100.0);
        assert_eq!(quantile(&sorted, 1.0), 100.0, "le rang est borné");
        assert_eq!(quantile(&[7.0], 0.95), 7.0);
        assert_eq!(quantile(&[], 0.5), 0.0);
    }

    #[test]
    fn la_ligne_de_resultat_compte_les_images_au_dela_du_budget() {
        let deltas = [16.0, 17.0, 16.5, 40.0, 16.7, 16.8];
        let [frames, median, p95, p99, max, over] = report(&deltas, 16.7);
        assert_eq!((frames.as_str(), over.as_str()), ("6", "3"));
        assert_eq!((median.as_str(), p95.as_str()), ("16.8", "40.0"));
        assert_eq!((p99.as_str(), max.as_str()), ("40.0", "40.0"));
    }

    #[test]
    fn l_arrondi_est_celui_de_to_fixed() {
        assert_eq!(fixed(16.25), "16.3");
        assert_eq!(fixed(16.75), "16.8");
        assert_eq!(fixed(0.04), "0.0");
        assert_eq!(fixed(16.7), "16.7");
        assert_eq!(fixed(3.0), "3.0");
    }

    #[test]
    fn la_premiere_image_donne_le_depart_et_la_scene_finit_apres_sa_duree() {
        let mut frames = Frames::default();
        assert!(!frames.push(1000.0, 3000.0));
        assert!(!frames.push(1016.0, 3000.0));
        assert!(!frames.push(3999.0, 3000.0));
        assert!(frames.push(4000.0, 3000.0));
        assert_eq!(frames.deltas.len(), 3);
    }
}
