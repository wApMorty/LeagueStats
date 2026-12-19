//! Build de repli calculée sur de vraies pages `LoLalytics` (relevées le 2026-12-19, fixtures de
//! `ls-scrape`) : le décodage et le calcul ensemble.

#![allow(clippy::unwrap_used)]

use ls_domain::lolalytics::BuildStats;
use ls_domain::{ChampionId, Role};
use ls_draft::loadout::build::Build;
use ls_draft::loadout::lolalytics::{Trees, build_for, pick_build, rune_trees};
use ls_scrape::qwik::parse_build_stats;
use serde_json::Value;

const YORICK: &str = include_str!("../../ls-scrape/tests/fixtures/lolalytics_yorick.html");
const YORICK_VS_AATROX: &str =
    include_str!("../../ls-scrape/tests/fixtures/lolalytics_yorick_vs_aatrox.html");
const AMBESSA: &str = include_str!("../../ls-scrape/tests/fixtures/lolalytics_ambessa.html");
const AMBESSA_VS_RENEKTON: &str =
    include_str!("../../ls-scrape/tests/fixtures/lolalytics_ambessa_vs_renekton.html");
const OLAF: &str = include_str!("../../ls-scrape/tests/fixtures/lolalytics_olaf.html");
const OLAF_VS_MALPHITE: &str =
    include_str!("../../ls-scrape/tests/fixtures/lolalytics_olaf_vs_malphite.html");

/// Les arbres tels que le client les sert (`/lol-perks/v1/styles`).
fn trees() -> Trees {
    let raw = include_str!("../../../../tests/fixtures/lcu_forms/styles.json");
    let styles: Value = serde_json::from_str(raw).unwrap();
    rune_trees(styles.as_array().unwrap())
}

fn stats(html: &str, champion: u32, versus: Option<u32>) -> BuildStats {
    let versus = versus.map(ChampionId);
    parse_build_stats(html, ChampionId(champion), Role::Top, versus).unwrap()
}

/// Une page que le client accepte : une keystone et une rune par rangée de l'arbre primaire, deux
/// rangées différentes d'un autre arbre, trois fragments.
fn assert_valid(build: &Build, trees: &Trees) {
    assert_ne!(build.primary_style, build.sub_style);
    let places: Vec<(i64, usize)> = build.perks.iter().map(|perk| trees[perk]).collect();
    let primary: Vec<_> = (0..4).map(|row| (build.primary_style, row)).collect();
    assert_eq!(places[..4], primary, "{build:?}");
    assert_eq!(places.len(), 6);
    assert!(
        places[4..]
            .iter()
            .all(|(style, _)| *style == build.sub_style)
    );
    assert_ne!(places[4].1, places[5].1, "{build:?}");
    assert!([5005, 5007, 5008].contains(&build.shards[0]));
    assert!([5008, 5010, 5001].contains(&build.shards[1]));
    assert!([5011, 5013, 5001].contains(&build.shards[2]));
    assert_eq!(build.shards.len(), 3);
}

#[test]
fn build_generale_de_yorick() {
    let build = pick_build(&stats(YORICK, 83, None), &trees()).unwrap();
    // Volonté et Précision, autour de Grasp.
    assert_eq!((build.primary_style, build.sub_style), (8400, 8000));
    assert_eq!(build.perks[0], 8437);
    assert_eq!(build.spells, [4, 12]);
    assert_eq!(build.games, 77_893);
    let (order, share, levels) = build.skills.unwrap();
    assert_eq!(order, [0, 2, 1]);
    assert!((share - 64_582.0 / 77_893.0).abs() < 0.02, "{share}");
    assert_eq!(levels.join(""), "QEWQQRQEQEREEWW");
}

#[test]
fn toutes_les_pages_donnent_une_page_de_runes_valide() {
    let trees = trees();
    for (html, champion, versus, keystone) in [
        (YORICK, 83, None, 8437),
        (YORICK_VS_AATROX, 83, Some(266), 8437),
        (AMBESSA, 799, None, 8437),
        (AMBESSA_VS_RENEKTON, 799, Some(58), 8437),
        (OLAF, 2, None, 8010),
        (OLAF_VS_MALPHITE, 2, Some(54), 8010),
    ] {
        let build = pick_build(&stats(html, champion, versus), &trees).unwrap();
        assert_valid(&build, &trees);
        assert_eq!(build.perks[0], keystone, "{champion} {versus:?}");
    }
}

#[test]
fn les_trois_duels_de_l_etude() {
    let trees = trees();
    let build = |general: BuildStats, duel: BuildStats| {
        let (build, _) = build_for(&general, Some(&duel), &trees).unwrap();
        assert_valid(&build, &trees);
        build
    };
    // Grasp tombe de 48 à 40 %, Conqueror monte à 34 % ; Flash + Embrasement monte aussi.
    let yorick = build(
        stats(YORICK, 83, None),
        stats(YORICK_VS_AATROX, 83, Some(266)),
    );
    assert_eq!((yorick.perks[0], yorick.spells), (8010, [4, 14]));
    // Trinité d'abord, seul premier objet joué au moins un tiers aussi souvent que le plus joué.
    let firsts =
        |build: &Build| -> Vec<i64> { build.item_sets.iter().map(|set| set.first_item).collect() };
    assert_eq!(firsts(&yorick), [3078, 3071, 6699]);
    assert_eq!(yorick.item_blocks[1].1, [3078, 3047, 3161]);
    // Grasp monte de 52 à 71 % : rien à remplacer.
    let ambessa = build(
        stats(AMBESSA, 799, None),
        stats(AMBESSA_VS_RENEKTON, 799, Some(58)),
    );
    assert_eq!(ambessa.perks[0], 8437);
    let olaf = build(stats(OLAF, 2, None), stats(OLAF_VS_MALPHITE, 2, Some(54)));
    assert_eq!(olaf.perks[0], 8010);
    assert_eq!(firsts(&olaf), [3074, 6631, 3073]);
}
