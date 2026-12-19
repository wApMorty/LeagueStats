//! Règles de la build de repli sur des comptes écrits à la main.

#![allow(clippy::unwrap_used)]

use ls_domain::lolalytics::BuildStats;
use ls_domain::{ChampionId, Role};
use ls_draft::loadout::lolalytics::{Trees, pick_build, rune_trees};
use serde_json::{Value, json};

/// Deux arbres : runes `<arbre><rangée><rang>`, trois par rangée ; 100 à 132 et 200 à 232.
fn styles() -> Vec<Value> {
    let slots = |tree: i64| -> Vec<Value> {
        let row = |row: i64| {
            (0..3)
                .map(|rune| tree + row * 10 + rune)
                .collect::<Vec<_>>()
        };
        (0..4).map(|index| json!({"perks": row(index)})).collect()
    };
    [100, 200, 300]
        .map(|tree| json!({"id": tree, "slots": slots(tree)}))
        .to_vec()
}

fn trees() -> Trees {
    rune_trees(&styles())
}

/// 1 000 parties : keystone 100, runes 110, 120 et 130, secondaires 210 et 220.
fn general() -> BuildStats {
    BuildStats {
        champion: ChampionId(1),
        lane: Role::Top,
        versus: None,
        games: 1000,
        primary: vec![
            (100, 700),
            (200, 300),
            (110, 600),
            (111, 100),
            (120, 400),
            (121, 300),
            (130, 500),
            (131, 200),
            (210, 290),
            (220, 280),
            (230, 270),
        ],
        secondary: vec![
            (210, 500),
            (211, 450),
            (220, 300),
            (230, 250),
            (310, 100),
            (110, 290),
            (120, 280),
        ],
        shards: vec![(5008, 300), (5005, 700), (5001, 600), (5011, 400)],
        flex_shards: vec![(5008, 900), (5010, 100)],
        spells: vec![([4, 12], 800), ([4, 14], 200)],
        skills: vec![("QEW".into(), 900), ("EQW".into(), 100)],
        levels: vec![
            ("313233343311122".into(), 500),
            ("132114131343322".into(), 400),
        ],
        starts: vec![(vec![1054, 2003], 1000)],
        boots: vec![(3047, 600), (3111, 300), (1001, 900), (9999, 50)],
        items: [
            vec![(1, 500), (2, 300), (3, 200)],
            vec![(2, 400), (4, 100)],
            vec![(5, 300), (4, 250)],
            vec![],
            vec![],
        ],
        cores: vec![(vec![1, 3047, 2], 200), (vec![3047, 2, 1], 150)],
    }
}

#[test]
fn les_arbres_se_lisent_au_format_du_client_et_de_data_dragon() {
    let ddragon: Vec<Value> = styles()
        .iter()
        .map(|style| {
            let slots = style["slots"].as_array().unwrap().iter().map(|slot| {
                let runes = slot["perks"].as_array().unwrap().iter();
                json!({"runes": runes.map(|id| json!({"id": id})).collect::<Vec<_>>()})
            });
            json!({"id": style["id"], "slots": slots.collect::<Vec<_>>()})
        })
        .collect();
    assert_eq!(rune_trees(&ddragon), trees());
    assert_eq!(trees()[&121], (100, 2));
}

#[test]
fn chaque_composant_est_le_plus_joue() {
    let build = pick_build(&general(), &trees()).unwrap();
    assert_eq!((build.primary_style, build.sub_style), (100, 200));
    // 211 est plus jouée que 220, mais elle partage la rangée de 210.
    assert_eq!(build.perks, [100, 110, 120, 130, 210, 220]);
    assert_eq!(build.shards, [5005, 5008, 5001]);
    assert_eq!(build.spells, [4, 12]);
    // La montée est celle de l'ordre choisi, pas la plus jouée de toutes.
    let (order, share, levels) = build.skills.unwrap();
    assert_eq!((order, share), (vec![0, 2, 1], 0.9));
    assert_eq!(levels.concat(), "QEWQQRQEQEREEWW");
}

#[test]
fn une_page_sans_rune_dans_une_rangee_ne_donne_pas_de_build() {
    let mut stats = general();
    stats.primary.retain(|(id, _)| !(120..130).contains(id));
    assert!(pick_build(&stats, &trees()).is_none());
    assert!(pick_build(&general(), &Trees::new()).is_none());
}
