//! Propriétés des pools et de l'ordre hors parité (SPEC-64 §4.7, tâche 334) : ce que les cas réels
//! n'exercent pas (matrice vide, égalités, valeurs invalides) et la section « WEAK AGAINST » du
//! Python, qui ne s'imprimait jamais.

#![allow(clippy::unwrap_used, clippy::float_cmp)]

use std::collections::HashMap;

use ls_domain::{ChampionId, Role};
use ls_model::MatchupMatrix;
use ls_model::blindability::RoleMatrix;
use ls_model::game_eval::GameEvaluator;
use ls_model::matrix::RawPair;
use ls_model::pick_order::{
    PICK_SEQUENCE, Side, from_meta, pick_order, swap_gains, to_meta, turn_of,
};
use ls_model::pool::generator::generate_pool;
use ls_model::pool::swipe::{PoolScorer, expected_min, swap_cards};
use ls_model::pool::value::PoolEvaluator;
use ls_model::trio::tactics::{CoverageLevel, analyze};

fn champion(n: u32) -> ChampionId {
    ChampionId(n)
}

/// Une ligne de matchup du poste top : assez de parties et de pickrate pour être retenue partout.
fn row(champion: u32, enemy: u32, winrate: f64, delta2: f64) -> RawPair {
    RawPair {
        champion: ChampionId(champion),
        peer: ChampionId(enemy),
        role: Role::Top,
        winrate,
        delta1: 0.0,
        delta2,
        pickrate: 5.0,
        games: 1000,
    }
}

fn matrix_of(count: u32, matchups: Vec<RawPair>) -> MatchupMatrix {
    MatchupMatrix::from_rows(
        (1..=count)
            .map(|n| (ChampionId(n), format!("Champion{n}")))
            .collect(),
        vec![],
        matchups,
        vec![],
    )
}

/// Trois champions : le 1 domine, le 3 est dominé partout (winrate bas, delta2 négatif).
fn three_champions() -> MatchupMatrix {
    matrix_of(
        3,
        vec![
            row(1, 2, 55.0, 3.0),
            row(1, 3, 56.0, 3.0),
            row(2, 1, 50.0, -3.0),
            row(2, 3, 53.0, 1.0),
            row(3, 1, 44.0, -3.0),
            row(3, 2, 45.0, -1.0),
        ],
    )
}

#[test]
fn pick_order_sur_matrice_vide_rend_une_ligne_vide() {
    assert!(pick_order(&RoleMatrix::new(), &RoleMatrix::new()).is_empty());
}

#[test]
fn pick_order_a_egalite_prend_le_premier_poste() {
    // Tous les gains sont nuls : chaque camp pose les postes dans l'ordre de `Role::ALL`.
    let matchups = [(Role::Top, [(Role::Jungle, 0.0)].into_iter().collect())]
        .into_iter()
        .collect();
    let line = pick_order(&matchups, &RoleMatrix::new());
    assert_eq!(line.len(), PICK_SEQUENCE.len());
    assert_eq!(line[0].lane, Role::Top);
    for side in [Side::Blue, Side::Red] {
        let lanes: Vec<Role> = line
            .iter()
            .filter(|p| p.side == side)
            .map(|p| p.lane)
            .collect();
        assert_eq!(lanes, Role::ALL, "ordre des postes de {}", side.as_str());
    }
}

#[test]
fn from_meta_d_un_json_invalide_rend_une_ligne_vide() {
    assert!(from_meta(None).is_empty());
    assert!(from_meta(Some("pas du json")).is_empty());
    assert!(from_meta(Some("[]")).is_empty());
    assert!(from_meta(Some(r#"[["blue", "top"]]"#)).is_empty());
    // Un seul camp inconnu parmi dix paires invalide toute la ligne.
    let mut pairs = [r#"["red", "jungle"]"#; 10];
    pairs[3] = r#"["green", "jungle"]"#;
    assert!(from_meta(Some(&format!("[{}]", pairs.join(",")))).is_empty());
}

#[test]
fn to_meta_et_from_meta_font_l_aller_retour() {
    let matchups = [(Role::Top, [(Role::Support, 1.5)].into_iter().collect())]
        .into_iter()
        .collect();
    let line = pick_order(&matchups, &RoleMatrix::new());
    let meta = to_meta(&line);
    assert!(meta.starts_with(r#"[["blue", ""#), "{meta}");
    assert_eq!(from_meta(Some(&meta)), line);
}

/// Matrices des postes du scrape du 18 décembre 2026 : adversaires, alliés.
fn december_matrices() -> (RoleMatrix, RoleMatrix) {
    let raw = include_str!("fixtures/role_matrices_2026-12-18.json");
    let value: serde_json::Value = serde_json::from_str(raw).unwrap();
    let read = |key: &str| serde_json::from_value(value[key].clone()).unwrap();
    (read("matchups"), read("synergies"))
}

#[test]
fn deux_picks_d_affilee_du_meme_camp_sont_le_meme_tour() {
    for (a, b) in [(2, 3), (4, 5), (6, 7), (8, 9)] {
        assert_eq!(turn_of(a), turn_of(b), "{a}-{b}");
    }
    let turns: std::collections::BTreeSet<_> =
        (1..=10).map(|rank| turn_of(rank).unwrap()).collect();
    assert_eq!(turns.len(), 6);
    assert_eq!((turn_of(0), turn_of(11)), (None, None));
}

#[test]
fn le_gain_d_un_echange_compte_ma_place_et_celle_de_l_allie() {
    use Role::{Bottom, Jungle, Middle, Support, Top};
    let (matchups, synergies) = december_matrices();
    let gains = |side, lanes, mine| swap_gains(&matchups, &synergies, side, lanes, mine);
    let close = |found: [f64; 5], wanted: [f64; 5]| {
        assert!(
            found.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 0.01),
            "{found:?} au lieu de {wanted:?}"
        );
    };
    // Top n° 1 côté bleu ; ADC 4, support 5, jungle 8, mid 9.
    close(
        gains(Side::Blue, [Top, Bottom, Support, Jungle, Middle], 0),
        [0.0, 0.26, -0.02, 0.16, 0.02],
    );
    // Top n° 8 côté bleu : personne n'améliore l'équipe.
    close(
        gains(Side::Blue, [Bottom, Support, Jungle, Top, Middle], 3),
        [-0.63, -0.22, -0.17, 0.0, 0.01],
    );
    // Top n° 2 côté rouge : support 3, jungle 6, mid 7, ADC 10.
    close(
        gains(Side::Red, [Top, Support, Jungle, Middle, Bottom], 0),
        [0.0, 0.01, 0.18, 0.06, 0.78],
    );
}

#[test]
fn top_premier_pick_gagne_le_plus_a_echanger_avec_l_adc_partout() {
    use Role::{Bottom, Jungle, Middle, Support, Top};
    let (matchups, synergies) = december_matrices();
    let others = [Bottom, Jungle, Middle, Support];
    let mut seen = 0;
    for a in others {
        for b in others {
            for c in others {
                for d in others {
                    let lanes = [Top, a, b, c, d];
                    let distinct: std::collections::BTreeSet<Role> = lanes.into();
                    if distinct.len() < 5 {
                        continue;
                    }
                    seen += 1;
                    let gains = swap_gains(&matchups, &synergies, Side::Blue, lanes, 0);
                    let best = (1..5).max_by(|&i, &j| gains[i].total_cmp(&gains[j]));
                    assert_eq!(lanes[best.unwrap()], Bottom, "{lanes:?} {gains:?}");
                }
            }
        }
    }
    assert_eq!(seen, 24);
}

#[test]
fn expected_min_sans_poids_vaut_zero() {
    assert_eq!(expected_min(&[], 7), 0.0);
    assert_eq!(expected_min(&[(-2.0, 0.0), (1.0, 0.0)], 7), 0.0);
}

#[test]
fn expected_min_a_un_tirage_est_la_moyenne() {
    // Un tirage : l'espérance du minimum est l'espérance de la valeur.
    let value = expected_min(&[(-2.0, 1.0), (4.0, 3.0)], 1);
    assert!((value - (-2.0 * 0.25 + 4.0 * 0.75)).abs() < 1e-12);
}

#[test]
fn counter_value_d_un_champion_au_plancher() {
    let matrix = three_champions();
    let game = GameEvaluator::new(&matrix, 500.0, 500.0);
    let evaluator = PoolEvaluator::new(&matrix, &game, Some(Role::Top));
    let weakest = [champion(3)];
    // Dominé partout : sa valeur est négative face à chaque adversaire.
    assert!(
        evaluator
            .values(champion(3))
            .iter()
            .all(|&value| value < 0.0)
    );
    assert!(evaluator.counter_value(&weakest, None) < 0.0);
    // Au plancher de 0, on ne le joue nulle part : gain nul.
    assert_eq!(evaluator.counter_value(&weakest, Some(0.0)), 0.0);
    // Le plancher ne change rien pour un champion qui bat la moyenne.
    let strongest = [champion(1)];
    assert!(
        evaluator.counter_value(&strongest, Some(0.0)) >= evaluator.counter_value(&strongest, None)
    );
    assert_eq!(evaluator.counter_value(&[], None), 0.0);
}

#[test]
fn swap_cards_et_generate_pool_sans_pool_ou_sans_taille() {
    let matrix = three_champions();
    let game = GameEvaluator::new(&matrix, 500.0, 500.0);
    let evaluator = PoolEvaluator::new(&matrix, &game, Some(Role::Top));
    let draws = HashMap::new();
    let scorer = PoolScorer::new(&evaluator, &draws);
    assert!(swap_cards(&matrix, &scorer, &[], &[], &[]).is_empty());
    assert!(generate_pool(&matrix, std::slice::from_ref(&scorer), 0, &[]).is_none());
    assert!(generate_pool(&matrix, &[], 2, &[]).is_none());
    // Plus de places que de candidats (trois champions, un exclu).
    assert!(generate_pool(&matrix, &[scorer], 3, &[champion(1)]).is_none());
}

/// Champion 1 face à treize adversaires de delta2 connu, 300 parties chacun.
fn tactics_matrix() -> MatchupMatrix {
    let deltas = [
        3.0, 2.0, 1.5, 1.0, 0.5, 0.0, -0.5, -1.0, -1.5, -2.0, -3.0, -4.0, -5.0,
    ];
    let matchups = deltas
        .iter()
        .zip(2..)
        .map(|(&delta2, enemy)| RawPair {
            games: 300,
            ..row(1, enemy, 50.0 + delta2, delta2)
        })
        .collect();
    matrix_of(14, matchups)
}

#[test]
fn les_faiblesses_du_trio_sont_les_delta2_negatifs_parmi_les_dix_pires() {
    // Le Python levait `AttributeError` sur `m.winrate` : ni faiblesses ni neutres n'étaient
    // imprimés. Corrigé côté Rust (ADR-005).
    let matrix = tactics_matrix();
    let result = analyze(&matrix, [champion(1), champion(2), champion(3)], None);
    // Les champions 2 et 3 n'ont aucun matchup : seul le champion 1 a une entrée.
    assert_eq!(result.champions.len(), 1);
    let tactics = &result.champions[0];
    assert_eq!(tactics.champion, champion(1));
    let strong: Vec<f64> = tactics.strong_against.iter().map(|&(_, d)| d).collect();
    assert_eq!(strong, [3.0, 2.0, 1.5, 1.0, 0.5]);
    let weak: Vec<f64> = tactics.weak_against.iter().map(|&(_, d)| d).collect();
    assert_eq!(weak, [-5.0, -4.0, -3.0, -2.0, -1.5]);
    // 1,0 ; 0,5 ; 0 ; -0,5 ; -1,0 : les bornes -1 et 1 comptent.
    assert_eq!(tactics.neutral_count, 5);
}

#[test]
fn la_couverture_compte_les_champions_sans_matchup() {
    let matrix = tactics_matrix();
    let coverage = analyze(&matrix, [champion(1), champion(2), champion(3)], None).coverage;
    assert_eq!(coverage.total_enemies, 14);
    // Les adversaires 2 à 14 sont couverts ; le champion 1 lui-même ne l'est pas.
    assert_eq!(coverage.covered, 13);
    assert_eq!(coverage.uncovered, [champion(1)]);
    assert_eq!(coverage.level, CoverageLevel::Excellent);
    assert_eq!(coverage.excellent, 2);
    assert_eq!(coverage.struggling, 7);
    assert!(!coverage.aggressive);
    let worst: Vec<f64> = coverage.difficult.iter().map(|&(_, _, d)| d).collect();
    assert_eq!(worst, [-5.0, -4.0, -3.0]);
}
