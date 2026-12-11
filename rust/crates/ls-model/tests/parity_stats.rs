//! Parité du générateur `random.Random` de `CPython` (SPEC-64 §4.5) : cas `mt_random` écrits par
//! `scripts/parity/dump.py`.

#![allow(clippy::unwrap_used)]

use ls_model::stats::PyRandom;
use ls_parity::{cases, check_output};
use serde_json::{Value, json};

fn draws(input: &Value) -> Value {
    let seed = input["seed"].as_u64().unwrap();
    let mut rng = PyRandom::new(seed);
    let n = input["n"].as_u64();
    match input["method"].as_str().unwrap() {
        "random" => json!((0..1000).map(|_| rng.random()).collect::<Vec<f64>>()),
        "randrange" => {
            let n = usize::try_from(n.unwrap()).unwrap();
            json!((0..200).map(|_| rng.randrange(n)).collect::<Vec<usize>>())
        }
        "choice" => {
            let population: Vec<u64> = (0..n.unwrap()).collect();
            json!(
                (0..50)
                    .map(|_| *rng.choice(&population).unwrap())
                    .collect::<Vec<u64>>()
            )
        }
        "sample" => {
            let population: Vec<u64> = (0..n.unwrap()).collect();
            let k = usize::try_from(input["k"].as_u64().unwrap()).unwrap();
            json!(rng.sample(&population, k))
        }
        other => panic!("méthode inconnue : {other}"),
    }
}

#[test]
fn mt_random_match_python() {
    let cases = cases("mt_random");
    assert!(!cases.is_empty(), "aucun cas dans cases/mt_random");
    let ecarts: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            check_output(case, &draws(&case.input))
                .err()
                .map(|e| format!("{}: {e}", case.file.display()))
        })
        .collect();
    assert!(
        ecarts.is_empty(),
        "{} écart(s) de parité :\n{}",
        ecarts.len(),
        ecarts.join("\n")
    );
}
