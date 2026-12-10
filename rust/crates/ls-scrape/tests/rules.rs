//! Règles pures du scrape : postes retenus, un matchup par adversaire, filtre et complétude.

#![allow(clippy::unwrap_used)]

use std::collections::HashMap;

use ls_domain::{ChampionId, Role};
use ls_scrape::qwik::{BuildPage, Stat, parse_build_page};
use ls_scrape::rules::{
    Thresholds, grade_completeness, matchups_for, one_per_opponent, select_lanes,
};

const MALPHITE_HTML: &str = include_str!("fixtures/malphite_top.html");

/// Statistique de test : seuls l'identifiant, le taux de victoire, le pick et les parties comptent.
fn stat(id: u32, winrate: f64, pickrate: f64, games: i64) -> Stat {
    Stat {
        id: ChampionId(id),
        winrate,
        delta1: 0.0,
        delta2: 0.0,
        pickrate,
        games,
    }
}

fn ids(stats: &[Stat]) -> Vec<u32> {
    stats.iter().map(|s| s.id.0).collect()
}

#[test]
fn filtre_avant_la_regle_direct_sous_le_seuil_cede_a_l_indirect() {
    let page = BuildPage {
        champion_id: ChampionId(54),
        lane: Role::Top,
        default_lane: Role::Top,
        lane_shares: Vec::new(),
        enemies: [
            vec![stat(1, 50.0, 0.2, 900)],
            vec![stat(1, 51.0, 3.0, 50)],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ],
    };
    let kept = matchups_for(&page, 0.5);
    assert_eq!(kept, vec![stat(1, 51.0, 3.0, 50)]);
}

#[test]
fn egalite_de_parties_garde_le_premier_rencontre() {
    let indirect = [stat(7, 50.0, 1.0, 100), stat(7, 52.0, 1.0, 100)];
    let out = one_per_opponent(&[], &indirect);
    assert_eq!(out, vec![stat(7, 50.0, 1.0, 100)]);
}

#[test]
fn ordre_de_sortie_indirects_d_abord_nouveaux_directs_en_fin() {
    let direct = [stat(2, 60.0, 1.0, 10), stat(3, 61.0, 1.0, 10)];
    let indirect = [stat(1, 50.0, 1.0, 10), stat(2, 49.0, 1.0, 99)];
    let out = one_per_opponent(&direct, &indirect);
    assert_eq!(ids(&out), vec![1, 2, 3]);
    assert_eq!(
        out[1],
        stat(2, 60.0, 1.0, 10),
        "le direct remplace en place"
    );
}

#[test]
fn select_lanes_ordre_decroissant() {
    let shares = [(Role::Top, 20.0), (Role::Jungle, 60.0), (Role::Middle, 6.0)];
    assert_eq!(
        select_lanes(&shares, 5.0),
        vec![Role::Jungle, Role::Top, Role::Middle]
    );
}

#[test]
fn select_lanes_sans_poste_au_dessus_du_seuil_prend_le_premier_maximum() {
    let shares = [(Role::Top, 3.0), (Role::Jungle, 4.5), (Role::Middle, 2.0)];
    assert_eq!(select_lanes(&shares, 5.0), vec![Role::Jungle]);
    assert!(select_lanes(&[], 5.0).is_empty());
}

#[test]
fn select_lanes_egalite_de_parts_garde_l_ordre_d_entree() {
    let shares = [
        (Role::Jungle, 30.0),
        (Role::Top, 30.0),
        (Role::Middle, 40.0),
    ];
    assert_eq!(
        select_lanes(&shares, 5.0),
        vec![Role::Middle, Role::Jungle, Role::Top]
    );
}

#[test]
fn matchups_for_fixture_contient_wukong_du_jungle() {
    let page = parse_build_page(MALPHITE_HTML).unwrap();
    let kept = matchups_for(&page, 0.5);
    assert!(kept.iter().any(|s| s.id == ChampionId(62)), "62 absent");
    let mut seen = ids(&kept);
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), kept.len(), "un seul matchup par adversaire");
}

/// Seuils des tests de complétude : totaux nuls pour isoler les règles par champion.
fn no_totals() -> Thresholds {
    Thresholds {
        min_total_matchups: 0,
        min_total_synergies: 0,
        ..Thresholds::default()
    }
}

fn champions(n: u32) -> Vec<ChampionId> {
    (1..=n).map(ChampionId).collect()
}

fn counts(ids: impl IntoIterator<Item = u32>, n: usize) -> HashMap<ChampionId, usize> {
    ids.into_iter().map(|id| (ChampionId(id), n)).collect()
}

#[test]
fn completude_vide_est_bloquante() {
    let out = grade_completeness(
        &[],
        &HashMap::new(),
        &HashMap::new(),
        &Thresholds::default(),
    );
    assert_eq!(out.blocking.len(), 1);
    assert!(out.warnings.is_empty());
    assert!(out.incomplete.is_empty());
}

#[test]
fn completude_totaux_bloquants() {
    let out = grade_completeness(
        &champions(3),
        &HashMap::new(),
        &HashMap::new(),
        &Thresholds::default(),
    );
    // Totaux, puis ratio (3/3 incomplets) et ses deux problèmes par champion, tous bloquants.
    assert_eq!(out.blocking.len(), 5, "{:?}", out.blocking);
    assert!(out.blocking[0].starts_with("matchups total 0"));
    assert!(out.blocking[1].starts_with("synergies total 0"));
    assert!(out.warnings.is_empty());
}

#[test]
fn completude_sous_le_ratio_avertit() {
    // 1 champion sur 100 sans matchups (1 %, sous le ratio de 5 %) : avertissement seul.
    let champs = champions(100);
    let matchups = counts(2..=100, 75);
    let synergies = counts(1..=100, 50);
    let out = grade_completeness(&champs, &matchups, &synergies, &no_totals());
    assert!(out.blocking.is_empty(), "{:?}", out.blocking);
    assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
    assert_eq!(out.incomplete, vec![ChampionId(1)]);
}

#[test]
fn completude_au_dessus_du_ratio_bloque() {
    // 10 champions sur 100 sans matchups (10 %) : message de ratio plus le message par champion.
    let champs = champions(100);
    let matchups = counts(11..=100, 75);
    let synergies = counts(1..=100, 50);
    let out = grade_completeness(&champs, &matchups, &synergies, &no_totals());
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert_eq!(out.blocking.len(), 2, "{:?}", out.blocking);
    assert!(out.blocking[0].contains("10/100"), "{:?}", out.blocking);
    assert_eq!(out.incomplete.len(), 10);
}
