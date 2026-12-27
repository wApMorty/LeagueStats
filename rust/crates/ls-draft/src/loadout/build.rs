//! Sélection de la build `OneTricks` écrite dans le client (`draft/loadout.py`, SPEC-15, SPEC-60) :
//! lecture pure de `pageProps` déjà décodé, aucune requête (le chargement des pages est l'affaire de
//! `ls-scrape`).
//!
//! Le Python lit du JSON dynamique et attrape `KeyError`, `IndexError`, `TypeError`, `ValueError`
//! (et `ZeroDivisionError`) : une structure inattendue donne `None`. Ici chaque lecture qui peut
//! échouer rend `Option`, et un `None` qui remonte est l'exception du Python. Les nombres se lisent
//! comme `int()` et `float()` sur du JSON (une chaîne numérique passe) ; les dictionnaires du Python
//! gardent l'ordre d'insertion, ce que font les `Vec` de paires de ce module.

use std::collections::BTreeMap;

use ls_domain::config::draft::{
    LOADOUT_BUILD_MIN_DUEL_GAMES, LOADOUT_ITEM_SETS, LOADOUT_MATCHUP_ALPHA, LOADOUT_PATH_MIN_GAMES,
    LOADOUT_PATH_MIN_SHARE, LOADOUT_SITUATIONAL_ITEMS,
};
use ls_model::stats::{binomial_tail, py_sum};
use serde::Serialize;
use serde_json::{Map, Value};

/// Composant « Boots » (id Riot) : acheté tôt, il ne compte pas dans le rang des bottes (SPEC-56).
pub(super) const BOOTS_COMPONENT: i64 = 1001;
/// Les touches de compétence, dans l'ordre de `SKILL_KEYS` (« QWER »).
pub(super) const SKILL_KEYS: [&str; 4] = ["Q", "W", "E", "R"];
/// Catégories comparées au duel, chacune comme une unité : (nom, clé `OneTricks`).
const CATEGORIES: [(&str, &str); 2] = [("Keystone", "popKeystone"), ("Sorts", "sSpells")];
/// Emplacements de la page de runes comparés au duel, keystone inchangée : chaque rangée primaire.
pub(super) const RUNE_SLOTS: [&str; 3] = ["Rune 1", "Rune 2", "Rune 3"];
/// L'arbre secondaire, avec ses 2 runes.
pub(super) const SECONDARY: &str = "Secondaire";

/// Une suite du core : (objet, part des parties du core, parties).
pub type PathItem = (i64, f64, i64);
/// Ordre des compétences : (maximisation en indices de « QWER », part des parties, montée en lettres).
pub type Skills = (Vec<i64>, f64, Vec<String>);
/// Un bloc d'objets : (titre, objets).
pub type Block = (String, Vec<i64>);
/// Les parts `{option: part}` d'une catégorie, dans l'ordre d'insertion du dictionnaire Python.
type Shares = Vec<(Vec<i64>, f64)>;
/// Un ordre de maximisation publié : (ordre, (part, montée)).
type SkillOption = (Vec<i64>, (f64, Vec<String>));

/// Un set d'objets écrit dans le client : une build `OneTricks` (onglet par premier objet).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ItemSet {
    /// Premier objet de l'onglet.
    pub first_item: i64,
    /// Blocs du set (Départ, Core, Situationnels).
    pub blocks: Vec<Block>,
    /// Playrate de l'onglet sur la page générale (au duel s'il n'y est pas publié).
    pub share: f64,
    /// Part au duel ÷ part générale ; `None` sans duel.
    pub ratio: Option<f64>,
    /// Parties du duel de l'onglet ; `None` sans duel.
    pub duel_games: Option<i64>,
}

/// Ce qu'on pousse dans le client, en identifiants Riot (`Build`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Build {
    /// Arbre primaire des runes.
    pub primary_style: i64,
    /// Arbre secondaire des runes.
    pub sub_style: i64,
    /// Les 6 runes dans l'ordre de `OneTricks` (triées par id, pas par emplacement).
    pub perks: Vec<i64>,
    /// Les 3 fragments.
    pub shards: Vec<i64>,
    /// Blocs d'objets du set n° 1.
    pub item_blocks: Vec<Block>,
    /// Les deux sorts d'invocateur.
    pub spells: [i64; 2],
    /// Parties `OneTricks` derrière la page, pour la console.
    pub games: i64,
    /// Parties du core derrière « Situationnels » (SPEC-31) ; 0 = repli.
    pub path_games: i64,
    /// Ordre des compétences ; `None` si la page ne le publie pas.
    pub skills: Option<Skills>,
    /// Bottes retenues puis alternatives publiées.
    pub boots: Vec<i64>,
    /// Les builds classées, la n° 1 = `item_blocks`.
    pub item_sets: Vec<ItemSet>,
}

/// Un composant de la build générale remplacé pour le duel.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Substitution {
    /// Catégorie (« Keystone », « Sorts », « Rune 1 »…, « Compétences »).
    pub category: String,
    /// Option de la build générale.
    pub old: Vec<i64>,
    /// Option du duel.
    pub new: Vec<i64>,
    /// Part de l'option au duel.
    pub duel_share: f64,
    /// Part générale ; majorant si l'option n'est pas publiée en général.
    pub general_share: f64,
    /// L'option est publiée sur la page générale.
    pub general_listed: bool,
    /// Parties du duel qui portent le test.
    pub duel_games: i64,
}

/// Une page de runes candidate, sans fragments (`RunePage`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunePage {
    /// Arbre primaire.
    pub primary_style: i64,
    /// Arbre secondaire.
    pub sub_style: i64,
    /// Les runes, triées par id.
    pub perks: Vec<i64>,
    /// Part des parties de la page générale ; `None` si non publiée.
    pub share: Option<f64>,
    /// Part des parties du duel ; `None` sans duel ou si non publiée.
    pub duel_share: Option<f64>,
}

// ---------- lecture du JSON à la façon du Python ----------

/// `valeur[clé]` sur un objet JSON ; `None` si la clé manque ou si la valeur n'est pas un objet.
fn key<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value.as_object()?.get(name)
}

/// `valeur[i]` sur un tableau JSON.
fn nth(value: &Value, index: usize) -> Option<&Value> {
    value.as_array()?.get(index)
}

/// `valeur[a][b]…` : une suite de clés.
fn chain<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(value, |node, name| key(node, name))
}

/// L'agrégat ALL de la page : `firstItemStats["all"]["all"]`.
fn all_all(page: &Value) -> Option<&Value> {
    chain(page, &["firstItemStats", "all", "all"])
}

/// `a, b = valeur` : exactement deux éléments.
fn pair(value: &Value) -> Option<(&Value, &Value)> {
    match value.as_array()?.as_slice() {
        [a, b] => Some((a, b)),
        _ => None,
    }
}

/// `a, b, c = valeur` : exactement trois éléments.
fn triple(value: &Value) -> Option<(&Value, &Value, &Value)> {
    match value.as_array()?.as_slice() {
        [a, b, c] => Some((a, b, c)),
        _ => None,
    }
}

/// `int(valeur)` : entier, décimal tronqué, chaîne numérique, booléen.
#[allow(clippy::cast_possible_truncation)]
fn py_int(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64().or_else(|| {
            let float = number.as_f64()?;
            (float.is_finite() && float.abs() < 9.0e18).then_some(float.trunc() as i64)
        }),
        Value::String(text) => text.trim().parse().ok(),
        Value::Bool(flag) => Some(i64::from(*flag)),
        _ => None,
    }
}

/// `float(valeur)`.
fn py_float(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        Value::Bool(flag) => Some(f64::from(u8::from(*flag))),
        _ => None,
    }
}

/// `str(valeur)` d'une clé de page : entier ou chaîne.
fn py_str(value: &Value) -> Option<String> {
    match value {
        Value::Number(number) => Some(number.to_string()),
        Value::String(text) => Some(text.clone()),
        _ => None,
    }
}

/// Valeur de vérité Python d'un JSON.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|x| x != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// `round(x)` du Python : à l'entier pair le plus proche.
#[allow(clippy::cast_possible_truncation)]
fn py_round(x: f64) -> Option<i64> {
    (x.is_finite() && x.abs() < 9.0e18).then(|| x.round_ties_even() as i64)
}

/// Un entier en flottant (`int * float` du Python).
#[allow(clippy::cast_precision_loss)]
pub(super) fn to_f64(n: i64) -> f64 {
    n as f64
}

/// `f"{x:.0%}"`.
pub(super) fn percent(x: f64) -> String {
    format!("{:.0}%", x * 100.0)
}

/// Une option `OneTricks` (id seul ou liste d'ids, en chaîne ou en entier) en suite d'entiers.
fn option(raw: &Value) -> Option<Vec<i64>> {
    match raw {
        Value::Array(items) => items.iter().map(py_int).collect(),
        other => py_int(other).map(|item| vec![item]),
    }
}

/// `dict[clé] = valeur` : met à jour en place une clé connue, sinon ajoute à la fin.
fn dict_set<K: PartialEq, V>(entries: &mut Vec<(K, V)>, name: K, value: V) {
    match entries.iter_mut().find(|(known, _)| *known == name) {
        Some(slot) => slot.1 = value,
        None => entries.push((name, value)),
    }
}

/// `dict.get(clé)` sur une liste de paires.
fn dict_get<'a, K: PartialEq, V>(entries: &'a [(K, V)], name: &K) -> Option<&'a V> {
    entries
        .iter()
        .find(|(known, _)| known == name)
        .map(|(_, value)| value)
}

/// Un dictionnaire (`{option: part}`) construit à la façon du Python : dernière valeur, première place.
fn dict_of<K: PartialEq, V>(pairs: impl IntoIterator<Item = (K, V)>) -> Vec<(K, V)> {
    let mut entries = Vec::new();
    for (name, value) in pairs {
        dict_set(&mut entries, name, value);
    }
    entries
}

/// `dict.fromkeys(items)` : sans doublon, dans l'ordre.
pub(super) fn dedupe(items: impl IntoIterator<Item = i64>) -> Vec<i64> {
    let mut kept: Vec<i64> = Vec::new();
    for item in items {
        if !kept.contains(&item) {
            kept.push(item);
        }
    }
    kept
}

/// `min(valeurs)`, `None` si vide.
fn py_min(values: &[f64]) -> Option<f64> {
    values
        .iter()
        .copied()
        .reduce(|low, x| if x < low { x } else { low })
}

/// `max(min(min(parts), 1 - sum(parts)), 1 / parties)` : majorant de la part d'une option non
/// publiée, jamais sous la résolution de l'échantillon. `None` si pas de part ou pas de partie.
fn ceiling_of(shares: &[f64], games: i64) -> Option<f64> {
    if games == 0 {
        return None;
    }
    let low = py_min(&[py_min(shares)?, 1.0 - py_sum(shares.iter().copied())])?;
    let floor = 1.0 / to_f64(games);
    Some(if floor > low { floor } else { low })
}

// ---------- page réduite ----------

/// Ne garde de `pageProps` que les onglets d'objets (ALL compris), les noms et le duel
/// (`_trim`, ~250 Ko -> quelques Ko). `None` si la page n'a pas la structure attendue.
#[must_use]
pub fn trim(page: &Value) -> Option<Value> {
    let tabs: Map<String, Value> = chain(page, &["firstItemStats", "all"])?
        .as_object()?
        .iter()
        .filter(|(name, _)| name.as_str() != "top")
        .map(|(name, tab)| (name.clone(), tab.clone()))
        .collect();
    let names = |field: &str| -> Option<Value> {
        let table = match key(page, field) {
            Some(table) if truthy(table) => table.as_object()?,
            _ => return Some(Value::Object(Map::new())),
        };
        table
            .iter()
            .map(|(id, entry)| {
                let name = key(entry, "name").cloned();
                entry.is_object().then(|| {
                    (
                        id.clone(),
                        name.unwrap_or_else(|| Value::String(id.clone())),
                    )
                })
            })
            .collect::<Option<Map<String, Value>>>()
            .map(Value::Object)
    };
    let sub_style = match key(page, "runes") {
        Some(runes) if truthy(runes) => runes.as_object()?.get("subStyle").filter(|s| truthy(s)),
        _ => None,
    };
    let mut trimmed = Map::new();
    trimmed.insert(
        "firstItemStats".into(),
        Value::Object(Map::from_iter([("all".to_owned(), Value::Object(tabs))])),
    );
    trimmed.insert("patchStats".into(), key(page, "patchStats")?.clone());
    trimmed.insert("itemData".into(), names("itemData")?);
    trimmed.insert("summonerSpells".into(), names("summonerSpells")?);
    trimmed.insert(
        "runes".into(),
        Value::Object(Map::from_iter([(
            "subStyle".to_owned(),
            sub_style
                .cloned()
                .unwrap_or_else(|| Value::Object(Map::new())),
        )])),
    );
    if let Some(summary) = key(page, "matchupSummary").filter(|s| s.is_object())
        && let Some(selected) = key(summary, "selected").filter(|s| s.is_object())
    {
        let frames = match key(summary, "charts") {
            Some(charts) if truthy(charts) => key(charts, "frames"),
            _ => None,
        }
        .filter(|f| truthy(f));
        let frame = frames
            .and_then(Value::as_object)
            .zip(key(selected, "id").and_then(Value::as_str))
            .and_then(|(frames, id)| frames.get(id))
            .cloned()
            .unwrap_or(Value::Null);
        let mut duel = Map::new();
        duel.insert("selected".into(), selected.clone());
        duel.insert("frame".into(), frame);
        trimmed.insert("matchupSummary".into(), Value::Object(duel));
    }
    Some(Value::Object(trimmed))
}

// ---------- objets ----------

/// Suites du core (3e à 5e items), de la plus à la moins prise (SPEC-31 §4.2) : `stats` est l'agrégat
/// ALL, `games` ses parties. Le core est repéré par égalité exacte dans `popCore`, son indice donne
/// l'entrée de `popPath`. `None` si `popPath` est absent, si le core n'est pas listé ou si la
/// structure est inattendue.
fn core_path(stats: &Value, games: i64, core: &[i64]) -> Option<Vec<PathItem>> {
    let options = core_options(stats)?;
    let index = options
        .iter()
        .position(|(known, _)| known.as_slice() == core)?;
    let core_share = options[index].1;
    let mut totals: Vec<(i64, f64)> = Vec::new();
    for rank in nth(key(stats, "popPath")?, index)?.as_array()? {
        for entry in rank.as_array()? {
            let (raw, share) = pair(entry)?;
            let (item, share) = (py_int(raw)?, py_float(share)?);
            match totals.iter_mut().find(|(known, _)| *known == item) {
                Some(total) => total.1 += share,
                None => totals.push((item, share)),
            }
        }
    }
    if core_share == 0.0 && !totals.is_empty() {
        return None;
    }
    // `Counter.most_common()` : tri stable, du plus au moins pris.
    totals.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    totals
        .into_iter()
        .map(|(item, total)| Some((item, total / core_share, py_round(total * to_f64(games))?)))
        .collect::<Option<Vec<PathItem>>>()
        .map(|path| {
            path.into_iter()
                .filter(|(_, share, games)| {
                    *share >= LOADOUT_PATH_MIN_SHARE && *games >= LOADOUT_PATH_MIN_GAMES
                })
                .collect()
        })
}

/// `[(_option(raw), float(share)) for raw, share in stats["popCore"]]`.
fn core_options(stats: &Value) -> Option<Shares> {
    key(stats, "popCore")?
        .as_array()?
        .iter()
        .map(|entry| {
            let (raw, share) = pair(entry)?;
            Some((option(raw)?, py_float(share)?))
        })
        .collect()
}

/// Chemin du core sur l'agrégat, avec les parties du core derrière ; `None` si la page ne le publie
/// pas (`_read_path` sur une seule page).
fn read_path(stats: &Value, games: i64, core: &[i64]) -> Option<(Vec<PathItem>, i64)> {
    let path = core_path(stats, games, core)?;
    let share = core_options(stats)?
        .into_iter()
        .rev()
        .find(|(known, _)| known.as_slice() == core)?
        .1;
    Some((path, py_round(share * to_f64(games))?))
}

/// Ordre d'achat jusqu'aux bottes (`bootsTimingSequences`) ; `None` si la page ne le publie pas.
fn boots_sequence(stats: &Value, boots: i64) -> Option<Vec<i64>> {
    key(key(stats, "bootsTimingSequences")?, &boots.to_string())?
        .as_array()?
        .iter()
        .map(py_int)
        .collect()
}

/// Rang des bottes dans le core : objets achetés avant elles, hors composant Boots, plafonné au core.
fn boots_rank(sequence: &[i64], boots: i64, core_len: usize) -> usize {
    let Some(position) = sequence.iter().position(|item| *item == boots) else {
        return core_len;
    };
    let before = sequence[..position]
        .iter()
        .filter(|item| **item != BOOTS_COMPONENT)
        .count();
    before.min(core_len)
}

/// Bottes retenues puis alternatives publiées par la page, sans doublon.
fn boots_of(stats: &Value, chosen: &[i64]) -> Option<Vec<i64>> {
    let mut items = chosen.to_vec();
    if let Some(published) = key(stats, "boots").filter(|b| truthy(b)) {
        for entry in published.as_array()? {
            items.extend(option(pair(entry)?.0)?);
        }
    }
    Some(dedupe(items))
}

/// Items de `popularItems`, du plus au moins joué ; vide si absent ou illisible.
fn popular(stats: Option<&Value>) -> Vec<i64> {
    let read = || -> Option<Vec<i64>> {
        let Some(entries) = key(stats?, "popularItems").filter(|p| truthy(p)) else {
            return Some(Vec::new());
        };
        let mut ranked = entries
            .as_array()?
            .iter()
            .map(|entry| Some((py_float(nth(entry, 1)?)?, entry)))
            .collect::<Option<Vec<_>>>()?;
        ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut items = Vec::new();
        for (_, entry) in ranked {
            items.extend(option(pair(entry)?.0)?);
        }
        Some(items)
    };
    read().unwrap_or_default()
}

/// La première option d'une liste `[(option, part), …]` de l'onglet : `stats[name][0]`.
fn first_option(stats: &Value, name: &str) -> Option<(Vec<i64>, f64)> {
    let head = nth(key(stats, name)?, 0)?;
    Some((option(nth(head, 0)?)?, py_float(nth(head, 1)?)?))
}

/// Ce que `_set_blocks` lit sur un onglet.
struct SetBlocks {
    /// Départ, Core, Situationnels.
    blocks: Vec<Block>,
    /// Parties du core derrière « Situationnels » ; 0 = repli.
    path_games: i64,
    /// Bottes retenues puis alternatives.
    boots: Vec<i64>,
}

/// Blocs d'un set, parties du core et bottes, lus sur un onglet (ou ALL) : `games` ses parties.
/// Départ, core et bottes sont les premières options de `startingItems`, `popCore` et `boots`. Les
/// pourcentages des titres sont internes à l'onglet (part ÷ `playrate`, 1 pour ALL). Les bottes vont
/// à leur rang d'achat, après le core à défaut. « Situationnels » = suites du core, complétées par
/// les items les plus joués de l'onglet puis de `fallback` (onglet ALL de la page générale), sans
/// doublon hors départ, plafonné à `LOADOUT_SITUATIONAL_ITEMS`.
fn set_blocks(stats: &Value, games: i64, fallback: Option<&Value>) -> Option<SetBlocks> {
    let playrate = match key(stats, "playrate") {
        Some(rate) => py_float(rate)?,
        None => 1.0,
    };
    let (start, start_share) = first_option(stats, "startingItems")?;
    let (core, core_share) = first_option(stats, "popCore")?;
    let (boots, boots_share) = first_option(stats, "boots")?;
    let boots_item = *boots.first()?;
    let rank = boots_sequence(stats, boots_item).map_or(core.len(), |sequence| {
        boots_rank(&sequence, boots_item, core.len())
    });
    let mut with_boots = core[..rank].to_vec();
    with_boots.extend(&boots);
    with_boots.extend(&core[rank..]);
    let (path, path_games) = read_path(stats, games, &core).unwrap_or_default();
    let mut situational: Vec<i64> = path.iter().map(|(item, _, _)| *item).collect();
    situational.extend(popular(Some(stats)));
    situational.extend(popular(fallback));
    if playrate == 0.0 {
        return None;
    }
    let mut seen = start.clone();
    let mut blocks = vec![(
        format!("Départ ({})", percent(start_share / playrate)),
        start,
    )];
    let core_title = format!(
        "Core ({}, bottes {})",
        percent(core_share / playrate),
        percent(boots_share / playrate)
    );
    for (title, items, limit) in [
        (core_title, with_boots, usize::MAX),
        (
            "Situationnels".to_owned(),
            situational,
            LOADOUT_SITUATIONAL_ITEMS,
        ),
    ] {
        let kept: Vec<i64> = dedupe(items)
            .into_iter()
            .filter(|item| !seen.contains(item))
            .take(limit)
            .collect();
        seen.extend(&kept);
        blocks.push((title, kept));
    }
    Some(SetBlocks {
        blocks,
        path_games,
        boots: boots_of(stats, &boots)?,
    })
}

/// Onglets par premier objet de `firstItemStats["all"]`, dans l'ordre des clés ; vide si la page n'en
/// publie pas.
fn tabs(page: Option<&Value>) -> Vec<(i64, &Value)> {
    let Some(all) = page
        .and_then(|page| chain(page, &["firstItemStats", "all"]))
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    all.iter()
        .filter(|(name, tab)| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_digit()) && tab.is_object()
        })
        .filter_map(|(name, tab)| Some((name.parse().ok()?, tab)))
        .collect()
}

/// Playrate de chaque onglet lisible et non nul ; un onglet illisible est sauté.
fn playrates(tabs: &[(i64, &Value)]) -> Vec<(i64, f64)> {
    tabs.iter()
        .filter_map(|(item, tab)| {
            let rate = py_float(key(tab, "playrate")?)?;
            (rate > 0.0).then_some((*item, rate))
        })
        .collect()
}

/// Un set classé : le set, l'onglet qui porte son contenu et les parties de cet onglet.
struct Ranked<'a> {
    /// Le set d'objets.
    set: ItemSet,
    /// L'onglet dont il est lu.
    tab: &'a Value,
    /// Parties de l'onglet.
    games: i64,
}

/// Sans onglet général : un seul set, lu sur l'onglet ALL.
fn single_set(general: &Value, games: i64) -> Option<Vec<Ranked<'_>>> {
    let stats = all_all(general)?;
    let first = *option(nth(nth(key(stats, "popCore")?, 0)?, 0)?)?.first()?;
    let blocks = set_blocks(stats, games, None)?.blocks;
    Some(vec![Ranked {
        set: ItemSet {
            first_item: first,
            blocks,
            share: 1.0,
            ratio: None,
            duel_games: None,
        },
        tab: stats,
        games,
    }])
}

/// Sets classés (SPEC-60 §4.1). Contenu lu sur l'onglet général s'il existe, sinon sur celui du duel.
/// Sans onglet général, un seul set, lu sur l'onglet ALL. Un onglet illisible est sauté.
#[allow(clippy::too_many_lines)]
fn ranked_sets<'a>(general: &'a Value, duel: Option<&'a Value>, count: usize) -> Vec<Ranked<'a>> {
    let Some(games) = chain(general, &["patchStats", "all"]).and_then(py_int) else {
        return Vec::new();
    };
    let gen_tabs = tabs(Some(general));
    if gen_tabs.is_empty() {
        return single_set(general, games).unwrap_or_default();
    }
    let general_all = chain(general, &["firstItemStats", "all"]).and_then(|all| key(all, "all"));
    let gen_rates = playrates(&gen_tabs);
    let rates: Vec<f64> = gen_rates.iter().map(|(_, rate)| *rate).collect();
    let Some(ceiling) = ceiling_of(&rates, games) else {
        return Vec::new();
    };
    let duel_games = duel
        .and_then(|duel| chain(duel, &["patchStats", "all"]))
        .and_then(py_int)
        .unwrap_or(0);
    let duel_tabs = tabs(duel);
    let duel_rates = playrates(&duel_tabs);
    // Onglets du duel assez joués, par ratio ; un onglet absent en général est majoré.
    let mut picks: Vec<(i64, Option<f64>, Option<i64>)> = Vec::new();
    for (item, rate) in &duel_rates {
        let Some(picked) = py_round(rate * to_f64(duel_games)) else {
            continue;
        };
        if picked >= LOADOUT_BUILD_MIN_DUEL_GAMES {
            let general_rate = dict_get(&gen_rates, item).copied().unwrap_or(ceiling);
            picks.push((*item, Some(rate / general_rate), Some(picked)));
        }
    }
    picks.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut complement: Vec<(i64, f64)> = gen_rates
        .iter()
        .copied()
        .filter(|(item, _)| !picks.iter().any(|pick| pick.0 == *item))
        .collect();
    complement.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    picks.extend(complement.into_iter().map(|(item, _)| (item, None, None)));
    let mut ranked = Vec::new();
    for (item, ratio, picked_games) in picks {
        if ranked.len() == count {
            break;
        }
        let (tab, tab_games, share) =
            if let Some((_, tab)) = gen_tabs.iter().find(|(id, _)| *id == item) {
                match dict_get(&gen_rates, &item) {
                    Some(rate) => (*tab, games, *rate),
                    None => continue,
                }
            } else {
                let (Some((_, tab)), Some(rate)) = (
                    duel_tabs.iter().find(|(id, _)| *id == item),
                    dict_get(&duel_rates, &item),
                ) else {
                    continue;
                };
                (*tab, duel_games, *rate)
            };
        let Some(blocks) = set_blocks(tab, tab_games, general_all).map(|set| set.blocks) else {
            continue;
        };
        let set = ItemSet {
            first_item: item,
            blocks,
            share,
            ratio,
            duel_games: picked_games,
        };
        ranked.push(Ranked {
            set,
            tab,
            games: tab_games,
        });
    }
    ranked
}

/// Les `count` builds les plus jouées de la page, classées au duel (SPEC-60 §4.1). Sans duel :
/// onglets généraux par playrate. Avec duel : onglets du duel assez joués, par ratio (part au duel ÷
/// part générale), complétés par les onglets généraux les plus joués.
#[must_use]
pub fn rank_builds(general: &Value, duel: Option<&Value>, count: usize) -> Vec<ItemSet> {
    ranked_sets(general, duel, count)
        .into_iter()
        .map(|ranked| ranked.set)
        .collect()
}

// ---------- compétences ----------

/// Touche de compétence d'un indice du Python (`SKILL_KEYS[i]`, les négatifs comptent depuis la fin).
fn skill_key(index: i64) -> Option<&'static str> {
    let index = if index < 0 { index + 4 } else { index };
    SKILL_KEYS.get(usize::try_from(index).ok()?).copied()
}

/// Ordres de maximisation publiés (`maxSkillOrders`) -> (part, montée), du plus au moins joué. La
/// montée est lue dans le `skillPaths` de l'ordre lui-même, à défaut dans celui de la page. Vide si la
/// page ne publie rien ou si la structure est inattendue.
fn skill_options(stats: &Value) -> Vec<SkillOption> {
    let read = || -> Option<Vec<SkillOption>> {
        let stats = stats.as_object()?;
        let mut options = Vec::new();
        let Some(entries) = stats.get("maxSkillOrders").filter(|e| truthy(e)) else {
            return Some(options);
        };
        for entry in entries.as_array()? {
            let entry_paths = entry.as_object()?.get("skillPaths").filter(|p| truthy(p));
            let paths = match entry_paths {
                Some(paths) => paths,
                None => stats.get("skillPaths")?,
            };
            let levels = nth(nth(paths, 0)?, 0)?
                .as_array()?
                .iter()
                .map(|step| {
                    let slot = py_int(key(nth(step, 0)?, "skillSlot")?)?;
                    skill_key(slot - 1).map(str::to_owned)
                })
                .collect::<Option<Vec<_>>>()?;
            let order = key(entry, "order")?
                .as_array()?
                .iter()
                .map(py_int)
                .collect::<Option<Vec<_>>>()?;
            dict_set(
                &mut options,
                order,
                (py_float(key(entry, "playrate")?)?, levels),
            );
        }
        Some(options)
    };
    read().unwrap_or_default()
}

/// L'ordre des compétences le plus joué de la page, `None` si elle n'en publie pas.
fn top_skills(stats: &Value) -> Option<Skills> {
    let (order, (share, levels)) = skill_options(stats).into_iter().next()?;
    Some((order, share, levels))
}

/// Ordre de maximisation que le duel sur-représente (SPEC-56), avec l'ordre complet du duel. Le
/// `None` extérieur est l'exception du Python (structure inattendue).
#[allow(clippy::option_option)]
fn skill_substitution(
    build: &Build,
    general: &Value,
    duel: &Value,
    duel_games: i64,
) -> Option<Option<(Substitution, Skills)>> {
    let general_options = skill_options(all_all(general)?);
    let duel_options = skill_options(all_all(duel)?);
    let skills = match &build.skills {
        Some(skills) if !general_options.is_empty() && !duel_options.is_empty() => skills,
        _ => return Some(None),
    };
    let shares: Shares = general_options
        .iter()
        .map(|(order, (share, _))| (order.clone(), *share))
        .collect();
    let values: Vec<f64> = shares.iter().map(|(_, share)| *share).collect();
    let games = chain(general, &["patchStats", "all"]).and_then(py_int)?;
    let ceiling = ceiling_of(&values, games)?;
    let duel_shares: Shares = duel_options
        .iter()
        .map(|(order, (share, _))| (order.clone(), *share))
        .collect();
    let Some(sub) = best_option(
        "Compétences",
        &skills.0,
        &shares,
        &duel_shares,
        ceiling,
        duel_games,
    ) else {
        return Some(None);
    };
    let levels = dict_get(&duel_options, &sub.new)?.1.clone();
    let new_skills = (sub.new.clone(), sub.duel_share, levels);
    Some(Some((sub, new_skills)))
}

// ---------- la build ----------

/// La build la plus jouée de la page : keystone, page de runes, sets d'objets, sorts.
#[must_use]
pub fn pick_build(page: &Value) -> Option<Build> {
    let stats = all_all(page)?;
    let keystone = nth(nth(key(stats, "popKeystone")?, 0)?, 0)?;
    let (perks, _, styles) = triple(nth(key(key(stats, "popRunes")?, &py_str(keystone)?)?, 0)?)?;
    let (primary_style, sub_style, _) = triple(styles)?;
    let (spell1, spell2) = pair(nth(nth(key(stats, "sSpells")?, 0)?, 0)?)?;
    let games = chain(page, &["patchStats", "all"]).and_then(py_int)?;
    let ranked = ranked_sets(page, None, LOADOUT_ITEM_SETS);
    let head = ranked.first()?;
    let content = set_blocks(head.tab, head.games, None)?;
    Some(Build {
        primary_style: py_int(primary_style)?,
        sub_style: py_int(sub_style)?,
        perks: perks
            .as_array()?
            .iter()
            .map(py_int)
            .collect::<Option<_>>()?,
        shards: key(stats, "popStat")?
            .as_array()?
            .iter()
            .map(py_int)
            .collect::<Option<_>>()?,
        item_blocks: head.set.blocks.clone(),
        spells: [py_int(spell1)?, py_int(spell2)?],
        games,
        path_games: content.path_games,
        skills: top_skills(stats),
        boots: content.boots,
        item_sets: ranked.iter().map(|ranked| ranked.set.clone()).collect(),
    })
}

// ---------- pages de runes au choix (SPEC-38) ----------

/// Une page publiée : ((principal, secondaire, runes triées), part).
type Published = ((i64, i64, Vec<i64>), f64);

/// Pages publiées (toutes keystones), par part décroissante.
fn published_pages(page: &Value) -> Option<Vec<Published>> {
    let mut entries = Vec::new();
    for keystone_pages in key(all_all(page)?, "popRunes")?.as_object()?.values() {
        for entry in keystone_pages.as_array()? {
            let (perks, share, styles) = triple(entry)?;
            let (primary, sub, _) = triple(styles)?;
            let mut perks = perks
                .as_array()?
                .iter()
                .map(py_int)
                .collect::<Option<Vec<_>>>()?;
            perks.sort_unstable();
            entries.push(((py_int(primary)?, py_int(sub)?, perks), py_float(share)?));
        }
    }
    entries.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    Some(entries)
}

/// La page de `first` puis les pages publiées les plus jouées, sans doublon ; vide si la page est
/// illisible.
#[must_use]
pub fn rune_pages(
    general: &Value,
    first: &Build,
    duel: Option<&Value>,
    count: usize,
) -> Vec<RunePage> {
    let read = || -> Option<Vec<RunePage>> {
        let published = published_pages(general)?;
        let shares = dict_of(published.iter().cloned());
        let duel_shares = match duel.filter(|d| truthy(d)) {
            Some(duel) => dict_of(published_pages(duel)?),
            None => Vec::new(),
        };
        let mut first_perks = first.perks.clone();
        first_perks.sort_unstable();
        let first_key = (first.primary_style, first.sub_style, first_perks);
        let mut keys = vec![first_key.clone()];
        keys.extend(
            published
                .iter()
                .map(|(page, _)| page.clone())
                .filter(|page| *page != first_key),
        );
        Some(
            keys.into_iter()
                .take(count)
                .map(|page| RunePage {
                    share: dict_get(&shares, &page).copied(),
                    duel_share: dict_get(&duel_shares, &page).copied(),
                    primary_style: page.0,
                    sub_style: page.1,
                    perks: page.2,
                })
                .collect(),
        )
    };
    read().unwrap_or_default()
}

// ---------- affinage au duel ----------

/// `P(X >= k)` du Python avec `n`, `k` entiers : un effectif négatif compte pour nul.
pub(super) fn tail(n: i64, p: f64, k: i64) -> f64 {
    binomial_tail(
        u32::try_from(n).unwrap_or(0),
        p,
        u32::try_from(k).unwrap_or(0),
    )
}

/// L'option que le duel sur-représente le plus (plus petite p-value, sous le seuil), hors choix actuel.
/// `general` et `duel` : part de chaque option publiée ; `ceiling` : majorant de la part générale d'une
/// option non publiée.
///
/// La part au duel ne décide de rien : une option minoritaire remplace si le duel la joue nettement plus
/// que la page générale. Le Python départageait les options significatives par leur part.
fn best_option(
    category: &str,
    chosen: &[i64],
    general: &[(Vec<i64>, f64)],
    duel: &[(Vec<i64>, f64)],
    ceiling: f64,
    duel_games: i64,
) -> Option<Substitution> {
    let mut best: Option<(f64, Substitution)> = None;
    for (option, share) in duel {
        if option.as_slice() == chosen {
            continue;
        }
        let listed = dict_get(general, option);
        let p0 = listed.copied().unwrap_or(ceiling);
        let Some(k) = py_round(share * to_f64(duel_games)) else {
            continue;
        };
        let p_value = tail(duel_games, p0, k);
        if p_value >= LOADOUT_MATCHUP_ALPHA
            || best.as_ref().is_some_and(|(known, _)| *known <= p_value)
        {
            continue;
        }
        let substitution = Substitution {
            category: category.to_owned(),
            old: chosen.to_vec(),
            new: option.clone(),
            duel_share: *share,
            general_share: p0,
            general_listed: listed.is_some(),
            duel_games,
        };
        best = Some((p_value, substitution));
    }
    best.map(|(_, substitution)| substitution)
}

/// Les parts `{option: part}` d'une catégorie publiée comme options (keystone, sorts).
fn option_shares(options: &Value) -> Option<Shares> {
    let pairs = options
        .as_array()?
        .iter()
        .map(|entry| {
            let (raw, share) = pair(entry)?;
            Some((option(raw)?, share.as_f64()?))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(dict_of(pairs))
}

/// Substitution d'une catégorie publiée comme options (keystone, sorts). Le `None` extérieur est
/// l'exception du Python.
#[allow(clippy::option_option)]
fn significant(
    category: &str,
    name: &str,
    general: &Value,
    duel: &Value,
    duel_games: i64,
) -> Option<Option<Substitution>> {
    let general_options = key(all_all(general)?, name)?;
    let shares = option_shares(general_options)?;
    // Option non publiée : majorée par la plus petite part publiée et par la masse restante, et
    // jamais sous la résolution de l'échantillon général.
    let values: Vec<f64> = shares.iter().map(|(_, share)| *share).collect();
    let games = chain(general, &["patchStats", "all"]).and_then(py_int)?;
    let ceiling = ceiling_of(&values, games)?;
    let duel_shares = option_shares(key(all_all(duel)?, name)?)?;
    let chosen = option(nth(nth(general_options, 0)?, 0)?)?;
    Some(best_option(
        category,
        &chosen,
        &shares,
        &duel_shares,
        ceiling,
        duel_games,
    ))
}

/// Rune -> (arbre, rangée, nom) ; la rangée 0 est celle des keystones.
type RuneTable = BTreeMap<i64, (i64, usize, String)>;

/// La table des runes de la page ; vide si la page n'en publie pas.
fn rune_table(page: &Value) -> Option<RuneTable> {
    let trees = match key(page, "runes") {
        Some(runes) if truthy(runes) => runes.as_object()?.get("subStyle").filter(|t| truthy(t)),
        _ => None,
    };
    let mut table = RuneTable::new();
    let Some(trees) = trees else {
        return Some(table);
    };
    for (style, tree) in trees.as_object()? {
        let style = style.trim().parse::<i64>().ok()?;
        for (row, slot) in key(tree, "slots")?.as_array()?.iter().enumerate() {
            for rune in key(slot, "runes")?.as_array()? {
                let id = key(rune, "id")?.as_i64()?;
                let name = key(rune, "name")
                    .and_then(Value::as_str)
                    .map_or_else(|| id.to_string(), str::to_owned);
                table.insert(id, (style, row, name));
            }
        }
    }
    Some(table)
}

/// Choix d'une page pour chaque emplacement de `RUNE_SLOTS` et `SECONDARY`.
fn rune_choices(
    perks: &[i64],
    primary: i64,
    table: &RuneTable,
) -> Option<BTreeMap<String, Vec<i64>>> {
    let mut choices = BTreeMap::new();
    for perk in perks {
        let (style, row, _) = table.get(perk)?;
        if *style == primary && *row != 0 {
            choices.insert((*RUNE_SLOTS.get(row - 1)?).to_owned(), vec![*perk]);
        }
    }
    let mut secondary = Vec::new();
    for perk in perks {
        if table.get(perk)?.0 != primary {
            secondary.push(*perk);
        }
    }
    secondary.sort_unstable();
    choices.insert(SECONDARY.to_owned(), secondary);
    Some(choices)
}

/// Part de chaque option d'emplacement, déduite des pages publiées.
///
/// ponytail : `OneTricks` ne publie que ~4 pages par keystone (un tiers des parties de Yorick en
/// Conqueror) ; les parts sont renormalisées par leur somme, en supposant que le non-publié se répartit
/// comme le publié. Le test ne compte donc que les parties publiées ([`rune_substitutions`]).
fn rune_shares(pages: &[Value], table: &RuneTable) -> Option<BTreeMap<String, Shares>> {
    let mut entries = Vec::new();
    for page in pages {
        let (perks, share, styles) = triple(page)?;
        let perks = perks
            .as_array()?
            .iter()
            .map(Value::as_i64)
            .collect::<Option<Vec<_>>>()?;
        entries.push((perks, share.as_f64()?, py_int(triple(styles)?.0)?));
    }
    let coverage = py_sum(entries.iter().map(|(_, share, _)| *share));
    let mut shares: BTreeMap<String, Shares> = RUNE_SLOTS
        .iter()
        .chain([&SECONDARY])
        .map(|category| ((*category).to_owned(), Vec::new()))
        .collect();
    for (perks, share, primary) in &entries {
        if coverage == 0.0 {
            return None;
        }
        for (category, option) in rune_choices(perks, *primary, table)? {
            let counter = shares.entry(category).or_default();
            match counter.iter_mut().find(|(known, _)| *known == option) {
                Some(total) => total.1 += share / coverage,
                None => counter.push((option, share / coverage)),
            }
        }
    }
    Some(shares)
}

/// Part de chaque page de runes publiée.
fn page_shares(pages: &[Value]) -> Option<Vec<f64>> {
    pages.iter().map(|page| triple(page)?.1.as_f64()).collect()
}

/// Emplacements de la page générale que le duel change, à keystone égale.
fn rune_substitutions(
    build: &Build,
    general: &Value,
    duel: &Value,
    duel_games: i64,
) -> Option<Vec<Substitution>> {
    let table = rune_table(general)?;
    let general_stats = all_all(general)?;
    let duel_stats = all_all(duel)?;
    let keystone = py_str(nth(nth(key(general_stats, "popKeystone")?, 0)?, 0)?)?;
    let general_pages = key(key(general_stats, "popRunes")?, &keystone)?.as_array()?;
    let duel_pages = key(duel_stats, "popRunes")?
        .as_object()?
        .get(&keystone)
        .filter(|pages| truthy(pages));
    let Some(duel_pages) = duel_pages.filter(|_| !table.is_empty()) else {
        return Some(Vec::new());
    };
    // Le test porte sur les parties des pages publiées, les seules dont on connaisse les runes. Le
    // Python comptait toutes celles de la keystone : 3 parties vues sur 6 en devenaient 11 sur 23.
    let duel_pages = duel_pages.as_array()?;
    let duel_shares = page_shares(duel_pages)?;
    let published_games = py_round(to_f64(duel_games) * py_sum(duel_shares.iter().copied()))?;
    // Rune non publiée : pas plus jouée que la moins jouée des pages publiées.
    let general_shares = page_shares(general_pages)?;
    let total = py_sum(general_shares.iter().copied());
    if total == 0.0 {
        return None;
    }
    let games = chain(general, &["patchStats", "all"]).and_then(py_int)?;
    if games == 0 {
        return None;
    }
    let low = py_min(&general_shares)? / total;
    let floor = 1.0 / to_f64(games);
    let ceiling = if floor > low { floor } else { low };
    let chosen = rune_choices(&build.perks, build.primary_style, &table)?;
    let general_options = rune_shares(general_pages, &table)?;
    let duel_options = rune_shares(duel_pages, &table)?;
    let mut substitutions = Vec::new();
    for category in RUNE_SLOTS.iter().chain([&SECONDARY]) {
        let sub = best_option(
            category,
            chosen.get(*category).map_or(&[][..], Vec::as_slice),
            general_options.get(*category)?,
            duel_options.get(*category)?,
            ceiling,
            published_games,
        );
        substitutions.extend(sub);
    }
    Some(substitutions)
}

/// Build générale : sets classés au duel (SPEC-60), runes, sorts et compétences affinés (§3.2.1).
/// `None` si la page générale ou le duel est illisible.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn adapt_to_matchup(general: &Value, duel: &Value) -> Option<(Build, Vec<Substitution>)> {
    let mut build = pick_build(general)?;
    let duel_games = chain(duel, &["patchStats", "all"]).and_then(py_int)?;
    let mut substitutions = Vec::new();
    for (category, name) in CATEGORIES {
        substitutions.extend(significant(category, name, general, duel, duel_games)?);
    }
    if substitutions.iter().all(|sub| sub.category != "Keystone") {
        let mut runes = rune_substitutions(&build, general, duel, duel_games)?;
        runes.append(&mut substitutions);
        substitutions = runes;
    }
    let table = rune_table(general)?;
    let mut runes = if table.is_empty() {
        BTreeMap::new()
    } else {
        rune_choices(&build.perks, build.primary_style, &table)?
    };
    for sub in &substitutions {
        if sub.category == "Keystone" {
            let keystone_pages = key(all_all(duel)?, "popRunes")?;
            let page = nth(key(keystone_pages, &sub.new.first()?.to_string())?, 0)?;
            let (perks, _, styles) = triple(page)?;
            let (primary_style, sub_style, _) = triple(styles)?;
            build.primary_style = py_int(primary_style)?;
            build.sub_style = py_int(sub_style)?;
            build.perks = perks
                .as_array()?
                .iter()
                .map(py_int)
                .collect::<Option<_>>()?;
        } else if sub.category == "Sorts" {
            build.spells = sub.new.as_slice().try_into().ok()?;
        } else if runes.contains_key(&sub.category) {
            runes.insert(sub.category.clone(), sub.new.clone());
            let mut keystone = None;
            for perk in &build.perks {
                if table.get(perk)?.1 == 0 {
                    keystone = Some(*perk);
                    break;
                }
            }
            let secondary = *runes.get(SECONDARY)?.first()?;
            build.sub_style = table.get(&secondary)?.0;
            let mut perks = vec![keystone?];
            perks.extend(runes.values().flatten());
            perks.sort_unstable();
            build.perks = perks;
        }
    }
    if let Some((sub, skills)) = skill_substitution(&build, general, duel, duel_games)? {
        substitutions.push(sub);
        build.skills = Some(skills);
    }
    let ranked = ranked_sets(general, Some(duel), LOADOUT_ITEM_SETS);
    let head = ranked.first()?;
    let content = set_blocks(head.tab, head.games, None)?;
    build.item_blocks.clone_from(&head.set.blocks);
    build.path_games = content.path_games;
    build.boots = content.boots;
    build.item_sets = ranked.iter().map(|ranked| ranked.set.clone()).collect();
    Some((build, substitutions))
}

/// La build cible d'un tick (`LoadoutImporter._compute`, sans lecture ni écriture) : la build
/// générale, adaptée au duel quand sa page est là et lisible. `None` si la page générale est
/// illisible. Les pages sont celles que rend `get_page` (`trim` appliqué).
#[must_use]
pub fn build_for(general: &Value, duel: Option<&Value>) -> Option<(Build, Vec<Substitution>)> {
    let build = pick_build(general)?;
    Some(
        duel.filter(|duel| truthy(duel))
            .and_then(|duel| adapt_to_matchup(general, duel))
            .unwrap_or((build, Vec::new())),
    )
}

/// Nom lisible d'une option, pour la console (ids en repli). `None` : le Python lèverait (indice de
/// compétence hors de « QWER », table illisible, nom qui n'est pas une chaîne).
#[must_use]
pub fn option_name(page: &Value, category: &str, option: &[i64]) -> Option<String> {
    if category == "Compétences" {
        let keys = option
            .iter()
            .map(|index| skill_key(*index))
            .collect::<Option<Vec<_>>>()?;
        return Some(keys.join(" > "));
    }
    let names: BTreeMap<String, String> =
        if category == "Keystone" || RUNE_SLOTS.contains(&category) || category == SECONDARY {
            rune_table(page)?
                .into_iter()
                .map(|(rune, (_, _, name))| (rune.to_string(), name))
                .collect()
        } else {
            let field = if category == "Sorts" {
                "summonerSpells"
            } else {
                "itemData"
            };
            match key(page, field) {
                Some(table) => table
                    .as_object()?
                    .iter()
                    .map(|(id, name)| Some((id.clone(), name.as_str()?.to_owned())))
                    .collect::<Option<_>>()?,
                None => BTreeMap::new(),
            }
        };
    let words: Vec<String> = option
        .iter()
        .map(|item| {
            let id = item.to_string();
            names.get(&id).cloned().unwrap_or(id)
        })
        .collect();
    Some(words.join("+"))
}
