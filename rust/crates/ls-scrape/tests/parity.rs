//! Parité des règles du scrape avec Python (SPEC-63 §4.9, critère 7). Les cas sont écrits par
//! `scripts/parity/dump.py` : `one_per_opponent`, `select_lanes` et `completeness`.

#![allow(clippy::unwrap_used)]

use std::collections::HashMap;

use ls_domain::{ChampionId, Role};
use ls_parity::{Case, cases, check_output};
use ls_scrape::qwik::Stat;
use ls_scrape::rules::{Thresholds, grade_completeness, one_per_opponent, select_lanes};
use serde_json::{Value, json};

/// Ligne `[id, wr, d1, d2, pr, n]` des cas `one_per_opponent` vers une `Stat`.
fn stat_from_row(row: &Value) -> Stat {
    Stat {
        id: ChampionId(u32::try_from(row[0].as_u64().unwrap()).unwrap()),
        winrate: row[1].as_f64().unwrap(),
        delta1: row[2].as_f64().unwrap(),
        delta2: row[3].as_f64().unwrap(),
        pickrate: row[4].as_f64().unwrap(),
        games: row[5].as_i64().unwrap(),
    }
}

/// `Stat` vers la ligne `[id, wr, d1, d2, pr, n]` de la sortie Python.
fn row_from_stat(stat: &Stat) -> Value {
    json!([
        stat.id.0,
        stat.winrate,
        stat.delta1,
        stat.delta2,
        stat.pickrate,
        stat.games
    ])
}

/// Lignes `Stat` d'une liste JSON.
fn stats(value: &Value) -> Vec<Stat> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(stat_from_row)
        .collect()
}

/// Poste à partir de son nom en base (`top`, `jungle`, ...).
fn role_from_str(name: &str) -> Role {
    Role::ALL
        .into_iter()
        .find(|role| role.as_str() == name)
        .unwrap_or_else(|| panic!("poste inconnu : {name}"))
}

/// Comptes par champion (`{"id": n}`) d'un cas `completeness`.
fn counts(value: &Value) -> HashMap<ChampionId, usize> {
    value
        .as_object()
        .unwrap()
        .iter()
        .map(|(id, n)| {
            (
                ChampionId(id.parse().unwrap()),
                usize::try_from(n.as_u64().unwrap()).unwrap(),
            )
        })
        .collect()
}

/// Joint les écarts de tous les cas, avec le chemin du fichier et le chemin JSON de l'écart.
fn assert_all(ecarts: &[String]) {
    assert!(
        ecarts.is_empty(),
        "{} écart(s) de parité :\n{}",
        ecarts.len(),
        ecarts.join("\n")
    );
}

fn record(ecarts: &mut Vec<String>, case: &Case, actual: &Value) {
    if let Err(message) = check_output(case, actual) {
        ecarts.push(format!("{}: {message}", case.file.display()));
    }
}

#[test]
fn one_per_opponent_match_python() {
    let cases = cases("one_per_opponent");
    assert!(!cases.is_empty(), "aucun cas dans cases/one_per_opponent");

    let mut ecarts = Vec::new();
    for case in &cases {
        let direct = stats(&case.input["direct"]);
        let indirect = stats(&case.input["indirect"]);
        let actual: Vec<Value> = one_per_opponent(&direct, &indirect)
            .iter()
            .map(row_from_stat)
            .collect();
        record(&mut ecarts, case, &json!(actual));
    }
    assert_all(&ecarts);
}

#[test]
fn select_lanes_match_python() {
    let cases = cases("select_lanes");
    assert!(!cases.is_empty(), "aucun cas dans cases/select_lanes");

    let threshold = Thresholds::default().lane_share;
    let mut ecarts = Vec::new();
    for case in &cases {
        let shares: Vec<(Role, f64)> = case.input["pairs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pair| {
                (
                    role_from_str(pair[0].as_str().unwrap()),
                    pair[1].as_f64().unwrap(),
                )
            })
            .collect();
        let actual: Vec<&str> = select_lanes(&shares, threshold)
            .into_iter()
            .map(Role::as_str)
            .collect();
        record(&mut ecarts, case, &json!(actual));
    }
    assert_all(&ecarts);
}

#[test]
fn completeness_match_python() {
    let cases = cases("completeness");
    assert!(!cases.is_empty(), "aucun cas dans cases/completeness");

    let thresholds = Thresholds::default();
    let mut ecarts = Vec::new();
    for case in &cases {
        let champions: Vec<ChampionId> = case.input["champions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| ChampionId(u32::try_from(id.as_u64().unwrap()).unwrap()))
            .collect();
        let report = grade_completeness(
            &champions,
            &counts(&case.input["matchups"]),
            &counts(&case.input["synergies"]),
            &thresholds,
        );
        let actual = json!({
            "passed": report.blocking.is_empty(),
            "blocking": report.blocking.len(),
            "warnings": report.warnings.len(),
            "incomplete": report.incomplete.iter().map(|c| c.0).collect::<Vec<u32>>(),
        });
        record(&mut ecarts, case, &actual);
    }
    assert_all(&ecarts);
}
