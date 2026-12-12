//! Primitives de motion du thème « Alchimie » : `motion.js`, copié tel quel dans `assets/static/` (canvas
//! de particules, Web Animations ; rendu identique au client Python par construction). Ce module n'en
//! fait que l'interface typée, appelée par les écrans ; les options passent en texte `JSON`.

use js_sys::{Array, JSON, Reflect};
use wasm_bindgen::prelude::*;
use web_sys::Element;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = Motion, js_name = opts)]
    fn js_opts() -> JsValue;
    #[wasm_bindgen(js_namespace = Motion, js_name = intro)]
    fn js_intro(root: &Element, opts: &JsValue);
    #[wasm_bindgen(js_namespace = Motion, js_name = ambient)]
    fn js_ambient(root: &Element, opts: &JsValue);
    #[wasm_bindgen(js_namespace = Motion, js_name = idle)]
    fn js_idle(on: bool);
    #[wasm_bindgen(js_namespace = Motion, js_name = embers)]
    fn js_embers(rate: f64);
    #[wasm_bindgen(js_namespace = Motion, js_name = trace)]
    fn js_trace(el: &Element, duration: f64, delay: f64, speed: f64);
    #[wasm_bindgen(js_namespace = Motion, js_name = fixRings)]
    fn js_fix_rings(root: &Element);
    #[wasm_bindgen(js_namespace = Motion, js_name = center)]
    fn js_center(el: &Element) -> Array;
    #[wasm_bindgen(js_namespace = Motion, js_name = converge)]
    fn js_converge(x: f64, y: f64, opts: &JsValue);
    #[wasm_bindgen(js_namespace = Motion, js_name = burst)]
    fn js_burst(x: f64, y: f64, opts: &JsValue);
    #[wasm_bindgen(js_namespace = Motion, js_name = flash)]
    fn js_flash(color: &str, peak: f64, duration: f64);
    #[wasm_bindgen(js_namespace = Motion, js_name = shake)]
    fn js_shake(el: &Element, amplitude: f64, duration: f64);

    /// Une animation du Web Animations API.
    type Animation;
    #[wasm_bindgen(method, js_name = cancel)]
    fn js_cancel(this: &Animation);
    /// `Element.animate` et `getAnimations`, que `web-sys` ne donne qu'en API instable.
    type Animatable;
    #[wasm_bindgen(method, js_name = animate)]
    fn js_animate(this: &Animatable, keyframes: &JsValue, options: &JsValue) -> JsValue;
    #[wasm_bindgen(method, js_name = getAnimations)]
    fn js_get_animations(this: &Animatable, options: &JsValue) -> Array;
}

/// Texte `JSON` lu en valeur JS ; `undefined` s'il est invalide (jamais d'exception dans la page).
fn json(text: &str) -> JsValue {
    JSON::parse(text).unwrap_or(JsValue::UNDEFINED)
}

/// Le réglage Motion de la page est-il « Réduit » (ou « Système » avec une préférence de réduction) ?
pub fn reduced() -> bool {
    Reflect::get(&js_opts(), &"reduced".into())
        .ok()
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

/// Joue les animations d'entrée (`data-rise`, `data-pop`…) du fragment `root`.
pub fn intro(root: &Element) {
    js_intro(root, &js_opts());
}

/// Lance les animations sans fin (`data-spin`, `data-glow`…) du fragment `root`.
pub fn ambient(root: &Element) {
    js_ambient(root, &js_opts());
}

/// Fenêtre sans focus : les animations sans fin se figent.
pub fn idle(on: bool) {
    js_idle(on);
}

/// Débit des braises montantes, par image ; 0 les coupe.
pub fn embers(rate: f64) {
    js_embers(rate);
}

/// Trace le tracé SVG `el` (durée et délai en ms).
pub fn trace(el: &Element, duration: f64, delay: f64) {
    js_trace(el, duration, delay, 1.0);
}

/// Cale la longueur des textes en anneau (`data-ring`).
pub fn fix_rings(root: &Element) {
    js_fix_rings(root);
}

/// Centre de `el` à l'écran.
pub fn center(el: &Element) -> (f64, f64) {
    let point = js_center(el);
    let at = |index| point.get(index).as_f64().unwrap_or(0.0);
    (at(0), at(1))
}

/// Runes qui convergent vers (`x`, `y`) ; `opts` : objet `JSON` (`n`, `radius`, `life`).
pub fn converge(x: f64, y: f64, opts: &str) {
    js_converge(x, y, &json(opts));
}

/// Explosion à (`x`, `y`) ; `opts` : objet `JSON` (`n`, `speed`, `glyphs`, `colors`…).
pub fn burst(x: f64, y: f64, opts: &str) {
    js_burst(x, y, &json(opts));
}

/// Éclair plein écran.
pub fn flash(color: &str, peak: f64, duration: f64) {
    js_flash(color, peak, duration);
}

/// Secousse de `el`.
pub fn shake(el: &Element, amplitude: f64, duration: f64) {
    js_shake(el, amplitude, duration);
}

/// Joue `keyframes` (tableau `JSON`) sur `el` avec `options` (objet `JSON`).
pub fn animate(el: &Element, keyframes: &str, options: &str) {
    let el: &Animatable = el.unchecked_ref();
    el.js_animate(&json(keyframes), &json(options));
}

/// Annule les animations de `el` (et de ses descendants avec `subtree`).
pub fn cancel_animations(el: &Element, subtree: bool) {
    let options = json(&format!(r#"{{"subtree":{subtree}}}"#));
    for animation in el
        .unchecked_ref::<Animatable>()
        .js_get_animations(&options)
        .iter()
    {
        animation.unchecked_into::<Animation>().js_cancel();
    }
}

/// Une courbe d'accélération de `Motion.E` (`entree`, `standard`…) ; vide si elle n'existe pas.
pub fn ease(name: &str) -> String {
    constant("E", name)
}

/// Une couleur de `Motion.C` (`copper`, `gold`…) ; vide si elle n'existe pas.
pub fn color(name: &str) -> String {
    constant("C", name)
}

fn constant(group: &str, name: &str) -> String {
    let motion = Reflect::get(&js_sys::global(), &"Motion".into()).unwrap_or_default();
    Reflect::get(&motion, &group.into())
        .and_then(|group| Reflect::get(&group, &name.into()))
        .ok()
        .and_then(|value| value.as_string())
        .unwrap_or_default()
}
