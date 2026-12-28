//! La feuille de style et ses jetons (SPEC-70 §4.1) : aucune couleur en dur hors des blocs de jetons.

#![allow(clippy::unwrap_used)]

use std::collections::HashSet;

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
