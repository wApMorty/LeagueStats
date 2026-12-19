//! Build de repli, calculée sur les pick rates `LoLalytics` quand `OneTricks` ne répond pas : la même
//! [`Build`] que [`super::build`], composée option par option puisque `LoLalytics` ne publie pas les
//! pages de runes complètes.

use std::collections::BTreeMap;

use ls_domain::lolalytics::BuildStats;
use serde_json::Value;

use super::build::{Build, SKILL_KEYS, Skills, to_f64};

/// Rune -> (arbre, rangée) ; la rangée 0 est celle des keystones.
pub type Trees = BTreeMap<i64, (i64, usize)>;

/// Fragments de la rangée offensive ; les autres fragments hors rangée flexible sont défensifs.
const OFFENSE_SHARDS: [i64; 3] = [5005, 5007, 5008];
/// Points d'une compétence de base au maximum.
const MAX_RANK: usize = 5;

/// Les runes d'une page, par emplacement.
struct Runes {
    keystone: i64,
    rows: [i64; 3],
    subs: [i64; 2],
    /// Arbre primaire puis secondaire.
    styles: (i64, i64),
}

/// La table des runes, lue dans les arbres du client (`/lol-perks/v1/styles` : `perks`) ou de Data
/// Dragon (`runes`). Une entrée illisible est sautée.
#[must_use]
pub fn rune_trees(styles: &[Value]) -> Trees {
    let mut trees = Trees::new();
    for style in styles {
        let (Some(id), Some(slots)) = (style["id"].as_i64(), style["slots"].as_array()) else {
            continue;
        };
        // Les rangées suivantes du client sont celles des fragments.
        for (row, slot) in slots.iter().take(4).enumerate() {
            let runes = slot["perks"]
                .as_array()
                .or_else(|| slot["runes"].as_array());
            for rune in runes.into_iter().flatten() {
                if let Some(rune) = rune.as_i64().or_else(|| rune["id"].as_i64()) {
                    trees.insert(rune, (id, row));
                }
            }
        }
    }
    trees
}

/// Build générale : chaque composant est le plus joué de la page. `None` si une rangée de runes, un
/// fragment ou les sorts manquent.
#[must_use]
pub fn pick_build(stats: &BuildStats, trees: &Trees) -> Option<Build> {
    let keystone = top(&stats.primary, |rune| {
        trees.get(rune).is_some_and(|(_, row)| *row == 0)
    })?;
    let runes = compose(stats, trees, *keystone)?;
    let offense = top(&stats.shards, |id| OFFENSE_SHARDS.contains(id))?;
    let defense = top(&stats.shards, |id| !OFFENSE_SHARDS.contains(id))?;
    let flex = top(&stats.flex_shards, |_| true)?;
    Some(Build {
        primary_style: runes.styles.0,
        sub_style: runes.styles.1,
        perks: perks(&runes),
        shards: vec![*offense, *flex, *defense],
        item_blocks: Vec::new(),
        spells: *top(&stats.spells, |_| true)?,
        games: stats.games,
        path_games: 0,
        skills: top(&stats.skills, |_| true).and_then(|order| skills(order, &[stats])),
        boots: Vec::new(),
        item_sets: Vec::new(),
    })
}

/// La page autour de `keystone` : la rune la plus jouée de chaque rangée de son arbre, puis les deux
/// plus jouées de l'arbre secondaire le plus pris, dans deux rangées.
fn compose(stats: &BuildStats, trees: &Trees, keystone: i64) -> Option<Runes> {
    let primary = trees.get(&keystone)?.0;
    let row = |row| {
        top(&stats.primary, |rune| {
            trees.get(rune) == Some(&(primary, row))
        })
    };
    let rows = [*row(1)?, *row(2)?, *row(3)?];
    let secondary = *top(&secondary_trees(stats, trees, primary), |_| true)?;
    let place = |rune: &i64| trees.get(rune).filter(|(style, _)| *style == secondary);
    let first = *top(&stats.secondary, |rune| place(rune).is_some())?;
    let second = *top(&stats.secondary, |rune| {
        place(rune).is_some() && place(rune) != place(&first)
    })?;
    Some(Runes {
        keystone,
        rows,
        subs: [first, second],
        styles: (primary, secondary),
    })
}

/// Arbre secondaire -> parties, hors arbre `primary`. Chaque joueur y prend deux runes.
fn secondary_trees(stats: &BuildStats, trees: &Trees, primary: i64) -> Vec<(i64, i64)> {
    let mut totals = BTreeMap::new();
    for (rune, games) in &stats.secondary {
        if let Some((style, _)) = trees.get(rune).filter(|(style, _)| *style != primary) {
            *totals.entry(*style).or_insert(0) += games;
        }
    }
    totals
        .into_iter()
        .map(|(style, games)| (style, games / 2))
        .collect()
}

/// Runes dans l'ordre des emplacements.
fn perks(runes: &Runes) -> Vec<i64> {
    [&[runes.keystone][..], &runes.rows, &runes.subs].concat()
}

/// Ordre de maximisation (« QEW »), sa part sur la première page, et la montée la plus jouée qui le
/// suit, cherchée dans chaque page à son tour.
fn skills(order: &str, pages: &[&BuildStats]) -> Option<Skills> {
    let keys = order
        .chars()
        .map(|key| {
            let slot = SKILL_KEYS.iter().position(|known| known.starts_with(key))?;
            i64::try_from(slot).ok()
        })
        .collect::<Option<Vec<_>>>()?;
    let levels = pages
        .iter()
        .find_map(|page| top(&page.levels, |levels| max_order(levels) == keys))
        .map_or(Vec::new(), |levels| {
            slots(levels)
                .map(|slot| SKILL_KEYS[slot].to_owned())
                .collect()
        });
    let options = &pages.first()?.skills;
    let games = options.iter().find(|(known, _)| known == order)?.1;
    Some((keys, to_f64(games) / to_f64(total(options)), levels))
}

/// Compétences d'une montée (« 1321… »), en indices de `SKILL_KEYS`.
fn slots(levels: &str) -> impl Iterator<Item = usize> {
    levels
        .chars()
        .filter_map(|level| level.to_digit(10))
        .filter_map(|level| usize::try_from(level).ok()?.checked_sub(1))
        .filter(|slot| *slot < SKILL_KEYS.len())
}

/// Ordre dans lequel une montée porte Q, W et E au maximum ; une compétence inachevée vient après.
fn max_order(levels: &str) -> Vec<i64> {
    let slots: Vec<usize> = slots(levels).collect();
    let mut order = [0, 1, 2];
    order.sort_by_key(|skill| {
        let ranks = slots.iter().enumerate().filter(|(_, slot)| *slot == skill);
        ranks
            .map(|(level, _)| level)
            .nth(MAX_RANK - 1)
            .unwrap_or(usize::MAX)
    });
    order
        .iter()
        .filter_map(|slot| i64::try_from(*slot).ok())
        .collect()
}

/// Parties de toutes les options.
fn total<K>(options: &[(K, i64)]) -> i64 {
    options.iter().map(|(_, games)| games).sum()
}

/// L'option la plus jouée parmi celles que `keep` garde ; la première de la page à égalité.
fn top<K>(options: &[(K, i64)], keep: impl Fn(&K) -> bool) -> Option<&K> {
    let kept = options.iter().filter(|(option, _)| keep(option));
    kept.rev()
        .max_by_key(|(_, games)| *games)
        .map(|(option, _)| option)
}
