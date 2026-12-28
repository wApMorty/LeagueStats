//! La feuille de style et ses jetons (SPEC-70 §4.1) : aucune couleur en dur hors des blocs de jetons.

#![allow(clippy::unwrap_used)]

use std::collections::{HashMap, HashSet};

const CSS: &str = include_str!("../assets/static/style.css");
const MOTION_JS: &str = include_str!("../assets/static/motion.js");

/// Variables posées par un style en ligne (Rust ou `motion.js`), jamais déclarées dans la feuille.
const INLINE: [&str; 12] = [
    "--h", "--hue", "--hc", "--tc", "--l", "--t", "--w", "--s", "--a", "--c", "--p", "--i",
];

/// La feuille sans ses commentaires.
fn sheet() -> String {
    let mut out = String::new();
    let mut rest = CSS;
    while let Some((before, after)) = rest.split_once("/*") {
        out.push_str(before);
        rest = after.split_once("*/").map_or("", |(_, tail)| tail);
    }
    out.push_str(rest);
    out
}

/// Les blocs de jetons (`:root { … }`, `:root[data-theme="…"] { … }`) à part du reste.
fn split() -> (Vec<(String, String)>, String) {
    let sheet = sheet();
    let (mut blocks, mut other) = (Vec::new(), String::new());
    let mut rest = sheet.as_str();
    while let Some(open) = rest.find('{') {
        let (before, after) = rest.split_at(open);
        let selector = before.rsplit(['}', ';']).next().unwrap().trim();
        let is_tokens = selector == ":root"
            || (selector.starts_with(":root[data-theme=")
                && selector.ends_with(']')
                && !selector.contains(' '));
        if is_tokens {
            let close = after.find('}').unwrap();
            blocks.push((selector.to_owned(), after[1..close].to_owned()));
            other.push_str(before);
            rest = &after[close + 1..];
        } else {
            other.push_str(before);
            other.push('{');
            rest = &after[1..];
        }
    }
    other.push_str(rest);
    (blocks, other)
}

/// Les noms `--x` déclarés (`--x: …`) dans un morceau de feuille.
fn declared(css: &str) -> HashSet<String> {
    css.split(['{', ';', '}'])
        .filter_map(|decl| {
            let (name, _) = decl.trim().split_once(':')?;
            name.starts_with("--").then(|| name.trim().to_owned())
        })
        .collect()
}

#[test]
fn aucune_couleur_en_dur_hors_des_jetons() {
    let (_, other) = split();
    let bad: Vec<&str> = other
        .match_indices("oklch(")
        .filter_map(|(at, _)| {
            let tail = &other[at..];
            let head = &tail["oklch(".len()..];
            // La parenthèse qui ferme la fonction, les `var()` et `calc()` imbriqués sautés.
            let mut depth = 0;
            let end = head.find(|c| {
                depth += match c {
                    '(' => 1,
                    ')' => -1,
                    _ => 0,
                };
                depth < 0
            })?;
            let body = &head[..end];
            let allowed = body.starts_with("from var(")
                || body.starts_with("1 0 0 /")
                || body.contains("var(--h)")
                || body.contains("var(--hue)");
            (!allowed).then(|| &tail[..=("oklch(".len() + end)])
        })
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn chaque_jeton_de_couleur_utilise_existe() {
    let sheet = sheet();
    let (blocks, other) = split();
    let root = declared(&blocks[0].1);
    let local = declared(&other);
    let missing: HashSet<&str> = sheet
        .match_indices("var(--")
        // Une valeur de repli (`var(--x, …)`) suffit : seul un jeton sans repli doit exister.
        .filter_map(|(at, _)| {
            let name = &sheet[at + "var(".len()..];
            let end = name.find([')', ',']).unwrap();
            name[end..].starts_with(')').then(|| &name[..end])
        })
        .filter(|name| !root.contains(*name) && !local.contains(*name) && !INLINE.contains(name))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn motion_js_lit_les_neuf_couleurs_du_canvas() {
    let (blocks, _) = split();
    let fx: Vec<String> = declared(&blocks[0].1)
        .into_iter()
        .filter_map(|name| name.strip_prefix("--fx-").map(str::to_owned))
        .collect();
    assert_eq!(fx.len(), 9, "{fx:?}");
    assert!(MOTION_JS.contains("`--fx-${name}`"));
    for name in fx {
        assert!(MOTION_JS.contains(&format!("{name}: 'oklch(")), "{name}");
    }
}

/// Les déclarations `--x: valeur` d'un bloc de jetons.
fn tokens(css: &str) -> HashMap<String, String> {
    css.split(';')
        .filter_map(|decl| {
            let (name, value) = decl.trim().split_once(':')?;
            name.starts_with("--")
                .then(|| (name.to_owned(), value.trim().to_owned()))
        })
        .collect()
}

/// Les jetons d'Alchimie, puis ceux de Cercle (le second bloc ne dit que ce qui change).
fn themes() -> (HashMap<String, String>, HashMap<String, String>) {
    let (blocks, _) = split();
    assert_eq!(blocks.len(), 2, "un bloc par thème");
    assert_eq!(blocks[1].0, r#":root[data-theme="cercle"]"#);
    (tokens(&blocks[0].1), tokens(&blocks[1].1))
}

#[test]
fn le_bloc_cercle_ne_definit_que_des_jetons_connus() {
    let (alchimie, cercle) = themes();
    let unknown: Vec<&String> = cercle
        .keys()
        .filter(|name| !alchimie.contains_key(*name))
        .collect();
    assert!(unknown.is_empty(), "{unknown:?}");
}

#[test]
fn chaque_couleur_nommee_a_une_valeur_dans_cercle() {
    let (alchimie, cercle) = themes();
    let missing: Vec<&String> = alchimie
        .iter()
        .filter(|(name, value)| value.contains("oklch(") && !name.starts_with("--tree-"))
        .map(|(name, _)| name)
        .filter(|name| !cercle.contains_key(*name))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
}

/// Luminance relative d'un `oklch(L C H)` opaque (matrices d'`OKLab`, `sRGB` linéaire).
fn luminance(color: &str) -> f64 {
    let parts: Vec<f64> = color
        .trim_start_matches("oklch(")
        .trim_end_matches(')')
        .split_whitespace()
        .map(|part| part.parse().unwrap())
        .collect();
    let (lightness, chroma, hue) = (parts[0], parts[1], parts[2].to_radians());
    let (green_red, blue_yellow) = (chroma * hue.cos(), chroma * hue.sin());
    let cone =
        |from_a: f64, from_b: f64| (lightness + from_a * green_red + from_b * blue_yellow).powi(3);
    let long = cone(0.396_337_777_4, 0.215_803_757_3);
    let medium = cone(-0.105_561_345_8, -0.063_854_172_8);
    let short = cone(-0.089_484_177_5, -1.291_485_548);
    let red = 4.076_741_662_1 * long - 3.307_711_591_3 * medium + 0.230_969_929_2 * short;
    let green = -1.268_438_004_6 * long + 2.609_757_401_1 * medium - 0.341_319_396_5 * short;
    let blue = -0.004_196_086_3 * long - 0.703_418_614_7 * medium + 1.707_614_701 * short;
    0.2126 * red.clamp(0.0, 1.0) + 0.7152 * green.clamp(0.0, 1.0) + 0.0722 * blue.clamp(0.0, 1.0)
}

#[test]
fn les_encres_se_lisent_sur_les_fonds_dans_les_deux_themes() {
    const INKS: [&str; 10] = [
        "--ink",
        "--ink-2",
        "--muted",
        "--muted-2",
        "--copper",
        "--gold",
        "--mint",
        "--rose",
        "--ally",
        "--foe",
    ];
    const GROUNDS: [&str; 4] = ["--bg", "--bg-nav", "--surface", "--surface-pop"];
    let (alchimie, cercle) = themes();
    for (theme, values) in [("alchimie", &alchimie), ("cercle", &cercle)] {
        for ink in INKS {
            for ground in GROUNDS {
                let ratio = (luminance(&values[ink]) + 0.05) / (luminance(&values[ground]) + 0.05);
                assert!(ratio >= 4.5, "{theme} : {ink} sur {ground}, {ratio:.2}:1");
            }
        }
    }
}
