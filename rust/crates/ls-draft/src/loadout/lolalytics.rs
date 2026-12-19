//! Build de repli, calculée sur les pick rates `LoLalytics` quand `OneTricks` ne répond pas : la même
//! [`Build`] que [`super::build`], composée option par option puisque `LoLalytics` ne publie pas les
//! pages de runes complètes.

use std::collections::BTreeMap;

use ls_domain::config::draft::{
    LOADOUT_ITEM_SETS, LOADOUT_MATCHUP_ALPHA, LOADOUT_MIN_RATIO_TO_CURRENT,
    LOADOUT_SITUATIONAL_ITEMS,
};
use ls_domain::lolalytics::{BuildStats, Counts};
use serde_json::Value;

use super::build::{
    BOOTS_COMPONENT, Block, Build, ItemSet, RUNE_SLOTS, SECONDARY, SKILL_KEYS, Skills,
    Substitution, dedupe, percent, tail, to_f64,
};

/// Rune -> (arbre, rangée) ; la rangée 0 est celle des keystones.
pub type Trees = BTreeMap<i64, (i64, usize)>;

/// Fragments de la rangée offensive ; les autres fragments hors rangée flexible sont défensifs.
const OFFENSE_SHARDS: [i64; 3] = [5005, 5007, 5008];
/// « Aucune bottes » dans la table des bottes.
const NO_BOOTS: i64 = 9999;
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
    let runes = pick_runes(stats, trees)?;
    let offense = top(&stats.shards, |id| OFFENSE_SHARDS.contains(id))?;
    let defense = top(&stats.shards, |id| !OFFENSE_SHARDS.contains(id))?;
    let flex = top(&stats.flex_shards, |_| true)?;
    let mut build = Build {
        primary_style: runes.styles.0,
        sub_style: runes.styles.1,
        perks: perks(&runes),
        shards: vec![*offense, *flex, *defense],
        item_blocks: Vec::new(),
        spells: *top(&stats.spells, |_| true)?,
        games: stats.games,
        path_games: 0,
        skills: top(&stats.skills, |_| true).and_then(|order| skills(order, &[stats])),
        boots: boots(stats),
        item_sets: Vec::new(),
    };
    set_items(&mut build, rank_sets(stats, None));
    Some(build)
}

/// La build générale, adaptée au duel si sa page est là. `None` si la page générale ne suffit pas.
///
/// Un composant change quand l'option actuelle recule au duel, qu'une autre y monte et y est assez
/// jouée à côté d'elle ([`rising`]). Les fragments restent ceux de la page générale.
#[must_use]
pub fn build_for(
    general: &BuildStats,
    duel: Option<&BuildStats>,
    trees: &Trees,
) -> Option<(Build, Vec<Substitution>)> {
    let mut build = pick_build(general, trees)?;
    let Some(duel) = duel else {
        return Some((build, Vec::new()));
    };
    let (runes, mut substitutions) = adapt_runes(pick_runes(general, trees)?, general, duel, trees);
    (build.primary_style, build.sub_style) = runes.styles;
    build.perks = perks(&runes);
    if let Some(shift) = rising(&build.spells, &general.spells, &duel.spells) {
        substitutions.push(shift.substitution("Sorts", &build.spells, &shift.new));
        build.spells = shift.new;
    }
    let order = top(&general.skills, |_| true);
    if let Some((order, shift)) =
        order.and_then(|order| Some((order, rising(order, &general.skills, &duel.skills)?)))
        && let (Some(old), Some(new)) = (
            skills(order, &[general]),
            skills(&shift.new, &[duel, general]),
        )
    {
        substitutions.push(shift.substitution("Compétences", &old.0, &new.0));
        build.skills = Some(new);
    }
    set_items(&mut build, rank_sets(general, Some(duel)));
    Some((build, substitutions))
}

/// Les sets classés, le premier étant celui de la build.
fn set_items(build: &mut Build, sets: Vec<ItemSet>) {
    build.item_blocks = sets.first().map_or(Vec::new(), |set| set.blocks.clone());
    build.item_sets = sets;
}

/// Un set par premier objet, du plus au moins joué. Au duel, ceux qui y sont joués au moins
/// 1/[`LOADOUT_MIN_RATIO_TO_CURRENT`] fois autant que le premier passent devant, par ratio part au duel
/// ÷ part générale. Le contenu vient toujours de la page générale : le duel ne publie pas de core.
fn rank_sets(general: &BuildStats, duel: Option<&BuildStats>) -> Vec<ItemSet> {
    let share = |stats: &BuildStats, games: i64| to_f64(games) / to_f64(stats.games);
    let mut popular: Vec<(i64, i64)> = general.items[0].clone();
    popular.sort_by_key(|(_, games)| -games);
    let mut picks: Vec<(i64, f64, f64, i64)> = Vec::new();
    if let Some(duel) = duel {
        let most = duel.items[0].iter().map(|(_, games)| *games).max();
        for (item, general_games) in &popular {
            let found = duel.items[0].iter().find(|(known, _)| known == item);
            if let Some((_, games)) = found
                && Some(games * LOADOUT_MIN_RATIO_TO_CURRENT) >= most
            {
                let general_share = share(general, *general_games);
                let ratio = share(duel, *games) / general_share;
                picks.push((*item, general_share, ratio, *games));
            }
        }
        picks.sort_by(|a, b| b.2.total_cmp(&a.2));
    }
    let rest = popular
        .iter()
        .filter(|(item, _)| picks.iter().all(|pick| pick.0 != *item))
        .map(|(item, games)| (*item, share(general, *games), None, None));
    let ranked = picks
        .iter()
        .map(|(item, share, ratio, games)| (*item, *share, Some(*ratio), Some(*games)));
    ranked
        .chain(rest)
        .take(LOADOUT_ITEM_SETS)
        .map(|(first_item, share, ratio, duel_games)| ItemSet {
            first_item,
            blocks: blocks(general, first_item),
            share,
            ratio,
            duel_games,
        })
        .collect()
}

/// Blocs du set de `first` : le départ le plus joué, le core le plus joué qui commence par cet objet
/// (bottes à leur rang d'achat), puis les objets les plus joués ensuite, tous sets confondus. Un départ ou
/// des bottes que la page ne publie pas manquent au set, rien de plus.
fn blocks(stats: &BuildStats, first: i64) -> Vec<Block> {
    let is_boots = |item: &i64| stats.boots.iter().any(|(boots, _)| boots == item);
    let opens = |core: &Vec<i64>| core.iter().find(|item| !is_boots(item)) == Some(&first);
    let start = top(&stats.starts, |_| true);
    let published = top(&stats.cores, opens);
    let mut core = published.cloned().unwrap_or(vec![first]);
    let worn = core.iter().copied().find(is_boots);
    let worn = worn.or_else(|| boots(stats).first().copied());
    core.extend(worn);
    let core = dedupe(core);
    let core_share = published.map(|core| {
        let first_games = total(&among(&stats.items[0], |item| *item == first));
        percent(share(&stats.cores, core, first_games))
    });
    let boots_share = worn.map(|boots| {
        let share = percent(share(&stats.boots, &boots, stats.games));
        format!("bottes {share}")
    });
    let shares: Vec<String> = core_share.into_iter().chain(boots_share).collect();
    let core_title = if shares.is_empty() {
        "Core".to_owned()
    } else {
        format!("Core ({})", shares.join(", "))
    };
    let start = start.map(|start| {
        let share = percent(share(&stats.starts, start, total(&stats.starts)));
        (format!("Départ ({share})"), start.clone())
    });
    let mut later: BTreeMap<i64, i64> = BTreeMap::new();
    for (item, games) in stats.items[1..].iter().flatten() {
        *later.entry(*item).or_insert(0) += games;
    }
    let started = |item: &i64| start.iter().any(|(_, items)| items.contains(item));
    later.retain(|item, _| !core.contains(item) && !started(item));
    let mut later: Vec<(i64, i64)> = later.into_iter().collect();
    later.sort_by_key(|(_, games)| -games);
    later.truncate(LOADOUT_SITUATIONAL_ITEMS);
    let later = later.into_iter().map(|(item, _)| item).collect();
    let rest = [(core_title, core), ("Situationnels".to_owned(), later)];
    start.into_iter().chain(rest).collect()
}

/// Part de `wanted` sur `of` parties.
fn share<K: PartialEq>(options: &[(K, i64)], wanted: &K, of: i64) -> f64 {
    let found = options.iter().find(|(option, _)| option == wanted);
    to_f64(found.map_or(0, |(_, games)| *games)) / to_f64(of)
}

/// Bottes terminées, de la plus à la moins jouée.
fn boots(stats: &BuildStats) -> Vec<i64> {
    let mut worn = among(&stats.boots, |item| {
        ![BOOTS_COMPONENT, NO_BOOTS].contains(item)
    });
    worn.sort_by_key(|(_, games)| -games);
    worn.into_iter().map(|(item, _)| item).collect()
}

/// Une option que le duel met à la place de l'actuelle.
struct Shift<K> {
    new: K,
    duel_share: f64,
    general_share: f64,
    general_listed: bool,
    duel_games: i64,
}

impl<K> Shift<K> {
    fn substitution(&self, category: &str, old: &[i64], new: &[i64]) -> Substitution {
        Substitution {
            category: category.to_owned(),
            old: old.to_vec(),
            new: new.to_vec(),
            duel_share: self.duel_share,
            general_share: self.general_share,
            general_listed: self.general_listed,
            duel_games: self.duel_games,
        }
    }
}

/// L'option qui remplace `current` au duel : `current` recule significativement, la nouvelle monte
/// significativement et atteint 1/[`LOADOUT_MIN_RATIO_TO_CURRENT`] de ses parties ; entre plusieurs, la
/// plus jouée. Les parts se comptent sur les options passées, en concurrence entre elles.
fn rising<K: PartialEq + Clone>(
    current: &K,
    general: &[(K, i64)],
    duel: &[(K, i64)],
) -> Option<Shift<K>> {
    let (all, games) = (total(general), total(duel));
    if all == 0 || games == 0 {
        return None;
    }
    let count = |options: &[(K, i64)], wanted: &K| {
        let found = options.iter().find(|(option, _)| option == wanted);
        found.map(|(_, games)| *games)
    };
    let share = |games: i64, of: i64| to_f64(games) / to_f64(of);
    let before = share(count(general, current)?, all);
    let now = count(duel, current).unwrap_or(0);
    // P(X ≤ now), par symétrie.
    if tail(games, 1.0 - before, games - now) >= LOADOUT_MATCHUP_ALPHA {
        return None;
    }
    // Une option absente de la page générale y a été prise moins d'une fois.
    let expected = |option: &K| share(count(general, option).unwrap_or(1), all);
    let (new, picked) = duel
        .iter()
        .filter(|(option, picked)| {
            option != current
                && picked * LOADOUT_MIN_RATIO_TO_CURRENT >= now
                && tail(games, expected(option), *picked) < LOADOUT_MATCHUP_ALPHA
        })
        .rev()
        .max_by_key(|(_, picked)| *picked)?;
    Some(Shift {
        new: new.clone(),
        duel_share: share(*picked, games),
        general_share: expected(new),
        general_listed: count(general, new).is_some(),
        duel_games: games,
    })
}

/// Les runes de la page générale, changées là où le duel le demande. Une nouvelle keystone recompose
/// toute la page avec les comptes du duel.
fn adapt_runes(
    mut runes: Runes,
    general: &BuildStats,
    duel: &BuildStats,
    trees: &Trees,
) -> (Runes, Vec<Substitution>) {
    let keystones = |stats: &BuildStats| {
        among(&stats.primary, |rune| {
            trees.get(rune).is_some_and(|(_, row)| *row == 0)
        })
    };
    if let Some(shift) = rising(&runes.keystone, &keystones(general), &keystones(duel))
        && let Some(page) = compose(duel, trees, shift.new)
    {
        let change = shift.substitution("Keystone", &[runes.keystone], &[shift.new]);
        return (page, vec![change]);
    }
    let mut substitutions = Vec::new();
    for (index, category) in RUNE_SLOTS.iter().enumerate() {
        let place = (runes.styles.0, index + 1);
        let row =
            |stats: &BuildStats| among(&stats.primary, |rune| trees.get(rune) == Some(&place));
        if let Some(shift) = rising(&runes.rows[index], &row(general), &row(duel)) {
            substitutions.push(shift.substitution(category, &[runes.rows[index]], &[shift.new]));
            runes.rows[index] = shift.new;
        }
    }
    let styles = |stats: &BuildStats| secondary_trees(stats, trees, runes.styles.0);
    if let Some(shift) = rising(&runes.styles.1, &styles(general), &styles(duel))
        && let Some(subs) = secondary_runes(duel, trees, shift.new)
    {
        substitutions.push(shift.substitution(SECONDARY, &runes.subs, &subs));
        runes.styles.1 = shift.new;
        runes.subs = subs;
        return (runes, substitutions);
    }
    for index in 0..2 {
        // Les runes de l'arbre, hors de la rangée que l'autre rune occupe.
        let taken = trees.get(&runes.subs[1 - index]);
        let rest = |stats: &BuildStats| {
            among(&stats.secondary, |rune| {
                let place = trees.get(rune);
                place != taken && place.is_some_and(|(style, _)| *style == runes.styles.1)
            })
        };
        if let Some(shift) = rising(&runes.subs[index], &rest(general), &rest(duel)) {
            substitutions.push(shift.substitution(SECONDARY, &[runes.subs[index]], &[shift.new]));
            runes.subs[index] = shift.new;
        }
    }
    (runes, substitutions)
}

/// La page de runes la plus jouée, rune par rune.
fn pick_runes(stats: &BuildStats, trees: &Trees) -> Option<Runes> {
    let keystone = top(&stats.primary, |rune| {
        trees.get(rune).is_some_and(|(_, row)| *row == 0)
    })?;
    compose(stats, trees, *keystone)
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
    Some(Runes {
        keystone,
        rows,
        subs: secondary_runes(stats, trees, secondary)?,
        styles: (primary, secondary),
    })
}

/// Les deux runes les plus jouées de l'arbre secondaire `style`, dans deux rangées.
fn secondary_runes(stats: &BuildStats, trees: &Trees, style: i64) -> Option<[i64; 2]> {
    let place = |rune: &i64| trees.get(rune).filter(|(tree, _)| *tree == style);
    let first = *top(&stats.secondary, |rune| place(rune).is_some())?;
    let second = *top(&stats.secondary, |rune| {
        place(rune).is_some() && place(rune) != place(&first)
    })?;
    Some([first, second])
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

/// Les options que `keep` garde, avec leurs parties.
fn among<K: Clone>(options: &[(K, i64)], keep: impl Fn(&K) -> bool) -> Counts<K> {
    let kept = options.iter().filter(|(option, _)| keep(option));
    kept.cloned().collect()
}

/// L'option la plus jouée parmi celles que `keep` garde ; la première de la page à égalité.
fn top<K>(options: &[(K, i64)], keep: impl Fn(&K) -> bool) -> Option<&K> {
    let kept = options.iter().filter(|(option, _)| keep(option));
    kept.rev()
        .max_by_key(|(_, games)| *games)
        .map(|(option, _)| option)
}
