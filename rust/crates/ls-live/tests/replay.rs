//! Rejeu (SPEC-66, tâche 357) : les enregistrements de `tests/fixtures/parity/lcu/` dans la boucle Rust, à
//! raison d'un tour par seconde simulée. Les décisions horodatées doivent être celles du Python (sonde
//! `live_replay`, `scripts/parity/live_replay.py`) : écritures vers le client, prédictions, issues,
//! captures, photos de rang, lignes « draft vue ».
//!
//! Comme côté Python, la collecte, l'éclaireur et la partie en cours ne tournent pas, et le survol du ban
//! est coupé. Les postes adverses d'une prédiction, que le Python ne range pas, ne sont pas comparés.

#![allow(clippy::unwrap_used)]

mod common;

use std::collections::BTreeSet;

use common::fixtures;
use common::recorded::{PROBE, Recorded, file_of};
use ls_parity::{Case, Tolerance, cases, check};
use serde_json::Value;

/// Décisions de la boucle Rust sur l'enregistrement du cas, horodatées (`t`, ms).
async fn replay(case: &Case) -> Vec<Value> {
    let recorded = Recorded::new(case, |replay| replay).await;
    let end = recorded.replay.end_ms() + case.input["tail_ms"].as_i64().unwrap();
    recorded.decisions(end, |_, _| {}).await
}

/// Une décision en quelques mots : son instant et ce qu'elle fait.
fn describe(decision: &Value) -> String {
    let what = decision["what"].as_str().unwrap_or("?");
    let detail = ["method", "path", "line", "game_id", "queue"]
        .iter()
        .filter_map(|key| match &decision[*key] {
            Value::Null => None,
            Value::String(text) => Some(text.clone()),
            other => Some(other.to_string()),
        })
        .collect::<Vec<_>>()
        .join(" ");
    format!("t = {} ms, {what} {detail}", decision["t"])
}

/// Premier écart entre les décisions du Python et du Rust : fichier, instant, décision.
fn compare(file: &str, expected: &[Value], actual: &[Value], tol: Tolerance) -> Result<(), String> {
    for index in 0..expected.len().max(actual.len()) {
        match (expected.get(index), actual.get(index)) {
            (Some(python), Some(rust)) => {
                let (wanted, got) = (describe(python), describe(rust));
                if wanted != got {
                    return Err(format!(
                        "{file} : Python « {wanted} », Rust « {got} » (décision {index})"
                    ));
                }
                check(python, rust, &tol).map_err(|gap| format!("{file} : {wanted} : {gap}"))?;
            }
            (Some(python), None) => {
                return Err(format!("{file} : absente du Rust : {}", describe(python)));
            }
            (None, Some(rust)) => {
                return Err(format!("{file} : absente du Python : {}", describe(rust)));
            }
            (None, None) => {}
        }
    }
    Ok(())
}

#[tokio::test]
async fn le_rust_prend_les_decisions_du_python() {
    let mut gaps = Vec::new();
    for case in cases(PROBE) {
        let actual = replay(&case).await;
        let expected = case.output.as_array().unwrap();
        assert!(!expected.is_empty(), "{} sans décision", file_of(&case));
        if let Err(gap) = compare(file_of(&case), expected, &actual, case.tolerance) {
            gaps.push(gap);
        }
    }
    assert!(gaps.is_empty(), "{}", gaps.join("\n"));
}

#[test]
fn une_decision_supprimee_nomme_le_fichier_et_l_instant() {
    for case in cases(PROBE) {
        let full = case.output.as_array().unwrap().clone();
        for index in 0..full.len() {
            let mut cut = full.clone();
            let removed = cut.remove(index);
            for (expected, actual) in [(&cut, &full), (&full, &cut)] {
                let gap = compare(file_of(&case), expected, actual, case.tolerance).unwrap_err();
                assert!(gap.contains(file_of(&case)), "{gap}");
                assert!(gap.contains(&format!("t = {} ms", removed["t"])), "{gap}");
            }
        }
    }
}

#[test]
fn chaque_enregistrement_a_son_cas() {
    let recorded: BTreeSet<String> = std::fs::read_dir(fixtures().join("parity/lcu"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.contains(".jsonl"))
        .collect();
    let replayed: BTreeSet<String> = cases(PROBE)
        .iter()
        .map(|case| file_of(case).to_owned())
        .collect();
    assert_eq!(
        recorded, replayed,
        "enregistrements et cas `{PROBE}` dépareillés"
    );
}
