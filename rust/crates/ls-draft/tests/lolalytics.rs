//! Règles de la build de repli sur des comptes écrits à la main.

#![allow(clippy::unwrap_used)]

use ls_domain::lolalytics::BuildStats;
use ls_domain::{ChampionId, Role};
use ls_draft::loadout::build::{Build, Substitution};
use ls_draft::loadout::lolalytics::{Trees, build_for, pick_build, rune_trees};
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

// ---------- duel ----------

/// Un duel de 1 000 parties aux mêmes parts que la page générale, puis `change`.
fn against(change: impl Fn(&mut BuildStats)) -> (Build, Vec<Substitution>) {
    let mut duel = general();
    duel.versus = Some(ChampionId(2));
    change(&mut duel);
    build_for(&general(), Some(&duel), &trees()).unwrap()
}

fn categories(substitutions: &[Substitution]) -> Vec<&str> {
    let names = substitutions.iter().map(|sub| sub.category.as_str());
    names.collect()
}

#[test]
fn sans_duel_ou_aux_memes_parts_la_build_generale_reste() {
    let expected = pick_build(&general(), &trees()).unwrap();
    let alone = build_for(&general(), None, &trees()).unwrap();
    assert_eq!(alone, (expected.clone(), Vec::new()));
    // Aux mêmes parts, seuls les ratios des sets s'ajoutent, tous à 1.
    let (mut same, substitutions) = against(|_| ());
    for set in &mut same.item_sets {
        assert_eq!(set.ratio.take(), Some(1.0));
        set.duel_games = None;
    }
    assert_eq!((same, substitutions), (expected, Vec::new()));
}

#[test]
fn la_nouvelle_option_passe_sans_etre_la_plus_jouee() {
    // Flash + Téléport recule de 80 à 60 %, Flash + Embrasement monte de 20 à 40 %.
    let (build, subs) = against(|duel| duel.spells = vec![([4, 12], 600), ([4, 14], 400)]);
    assert_eq!(build.spells, [4, 14]);
    let sub = &subs[0];
    assert_eq!(
        (sub.old.as_slice(), sub.new.as_slice()),
        (&[4, 12][..], &[4, 14][..])
    );
    assert_eq!((sub.duel_share, sub.general_share), (0.4, 0.2));
    assert_eq!((sub.general_listed, sub.duel_games), (true, 1000));
    assert_eq!(categories(&subs), ["Sorts"]);
}

#[test]
fn l_option_actuelle_qui_ne_recule_pas_reste() {
    // [4, 6] monte de 0 à 20 %, mais aux dépens de [4, 14] : Flash + Téléport est stable.
    let (build, subs) = against(|duel| duel.spells = vec![([4, 12], 800), ([4, 6], 200)]);
    assert_eq!(build.spells, [4, 12]);
    assert!(subs.is_empty());
}

#[test]
fn une_option_qui_ne_monte_pas_ne_remplace_rien() {
    // Le recul de Flash + Téléport profite à dix paires : Flash + Embrasement reste à 20 %.
    let (build, subs) = against(|duel| {
        duel.spells = vec![([4, 12], 500), ([4, 14], 200)];
        duel.spells.extend((20..30).map(|spell| ([4, spell], 30)));
    });
    assert_eq!(build.spells, [4, 12]);
    assert!(subs.is_empty());
}

#[test]
fn une_option_sous_le_tiers_de_l_actuelle_ne_la_remplace_pas() {
    let spells = |games| against(move |duel| duel.spells = vec![([4, 12], 600), ([4, 6], games)]);
    assert_eq!(spells(199).0.spells, [4, 12]);
    assert_eq!(spells(200).0.spells, [4, 6]);
}

#[test]
fn entre_deux_options_qui_montent_la_plus_jouee_gagne() {
    let (build, _) = against(|duel| {
        duel.spells = vec![([4, 12], 400), ([4, 6], 250), ([4, 14], 350)];
    });
    assert_eq!(build.spells, [4, 14]);
}

#[test]
fn une_keystone_d_un_autre_arbre_recompose_la_page_avec_le_duel() {
    let (build, subs) = against(|duel| {
        duel.primary = vec![
            (100, 400),
            (200, 600),
            (110, 400),
            (120, 400),
            (130, 400),
            (210, 300),
            (212, 310),
            (221, 600),
            (232, 600),
        ];
        duel.secondary = vec![(110, 350), (131, 340), (310, 100), (320, 90)];
    });
    assert_eq!((build.primary_style, build.sub_style), (200, 100));
    assert_eq!(build.perks, [200, 212, 221, 232, 110, 131]);
    assert_eq!(categories(&subs), ["Keystone"]);
}

#[test]
fn une_rune_change_dans_sa_rangee() {
    let (build, subs) = against(|duel| {
        for (rune, games) in &mut duel.primary {
            match rune {
                120 => *games = 250,
                121 => *games = 450,
                _ => {}
            }
        }
    });
    assert_eq!(build.perks, [100, 110, 121, 130, 210, 220]);
    assert_eq!(categories(&subs), ["Rune 2"]);
    // La part est celle de la rangée : 450 sur 700.
    assert!((subs[0].duel_share - 450.0 / 700.0).abs() < 1e-12);
}

#[test]
fn les_runes_secondaires_changent_par_arbre_ou_par_rune() {
    // Même arbre : 220 recule au profit de 230, l'autre rangée restante.
    let (build, subs) = against(|duel| {
        duel.secondary = vec![(210, 700), (211, 250), (220, 100), (230, 450), (310, 100)];
    });
    assert_eq!(build.perks[4..], [210, 230]);
    assert_eq!(
        (subs[0].old.as_slice(), subs[0].new.as_slice()),
        (&[220][..], &[230][..])
    );
    // Autre arbre : ses deux runes les plus jouées.
    let (build, subs) = against(|duel| {
        duel.secondary = vec![(210, 400), (220, 400), (310, 500), (321, 450), (320, 50)];
    });
    assert_eq!((build.primary_style, build.sub_style), (100, 300));
    assert_eq!(build.perks[4..], [310, 321]);
    assert_eq!(categories(&subs), ["Secondaire"]);
}

#[test]
fn l_ordre_des_competences_prend_la_montee_du_duel() {
    let (build, subs) = against(|duel| {
        duel.skills = vec![("QEW".into(), 500), ("EQW".into(), 500)];
        duel.levels = vec![("321333343131122".into(), 90)];
    });
    let (order, share, levels) = build.skills.unwrap();
    assert_eq!((order, share), (vec![2, 0, 1], 0.5));
    assert_eq!(levels.concat(), "EWQEEEEREQEQQWW");
    assert_eq!(categories(&subs), ["Compétences"]);
}

// ---------- sets d'objets ----------

fn firsts(build: &Build) -> Vec<i64> {
    build.item_sets.iter().map(|set| set.first_item).collect()
}

#[test]
fn sans_duel_les_sets_suivent_la_popularite_generale() {
    let build = pick_build(&general(), &trees()).unwrap();
    assert_eq!(firsts(&build), [1, 2, 3]);
    let first = &build.item_sets[0];
    assert_eq!(
        (first.share, first.ratio, first.duel_games),
        (0.5, None, None)
    );
    // Bottes à leur rang d'achat ; les suites du plus au moins joué, sans l'objet déjà listé.
    let expected = [
        ("Départ (100%)".to_owned(), vec![1054, 2003]),
        ("Core (40%, bottes 60%)".to_owned(), vec![1, 3047, 2]),
        ("Situationnels".to_owned(), vec![4, 5]),
    ];
    assert_eq!(first.blocks, expected);
    assert_eq!(build.item_blocks, expected);
    // Bottes avant le premier objet : le core est celui de l'objet 2.
    assert_eq!(build.item_sets[1].blocks[1].1, [3047, 2, 1]);
    // Aucun core publié pour l'objet 3 : lui, puis les bottes les plus jouées.
    let alone = ("Core (bottes 60%)".to_owned(), vec![3, 3047]);
    assert_eq!(build.item_sets[2].blocks[1], alone);
    // Ni le composant ni l'absence de bottes.
    assert_eq!(build.boots, [3047, 3111]);
}

#[test]
fn au_duel_les_sets_se_classent_au_ratio() {
    // Ratios 0,9, 1,0 et 1,25.
    let (build, _) = against(|duel| duel.items[0] = vec![(1, 450), (2, 300), (3, 250)]);
    assert_eq!(firsts(&build), [3, 2, 1]);
    let first = &build.item_sets[0];
    assert_eq!(
        (first.share, first.ratio, first.duel_games),
        (0.2, Some(1.25), Some(250))
    );
    assert_eq!(build.item_blocks, first.blocks);
}

#[test]
fn un_premier_objet_sous_le_tiers_du_plus_joue_n_est_pas_classe() {
    // L'objet 9 a le meilleur ratio, 60 fois sa part générale, pour 60 parties sur 1 000.
    let (build, _) = against(|duel| {
        duel.items[0] = vec![(1, 600), (2, 210), (3, 130), (9, 60)];
    });
    // Classés au ratio : 1 (1,2) et 2 (0,7) ; complété par la popularité générale.
    assert_eq!(firsts(&build), [1, 2, 3]);
    assert_eq!(build.item_sets[2].ratio, None);
}

#[test]
fn trois_sets_au_plus() {
    let mut stats = general();
    stats.items[0].push((4, 100));
    assert_eq!(firsts(&pick_build(&stats, &trees()).unwrap()), [1, 2, 3]);
}
