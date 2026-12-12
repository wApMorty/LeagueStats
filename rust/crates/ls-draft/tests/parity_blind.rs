//! Parité du premier survol (SPEC-66, tâche 354) : sonde `blind_pick`, écrite par
//! `scripts/parity/dump.py`. Chaque cas est un pool, un poste, une stratégie et une maîtrise ; la sortie
//! est le champion survolé sans ban, puis avec ce champion banni.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};
use ls_domain::ChampionId;
use ls_domain::config::analysis::MASTERY_K;
use ls_draft::blind_pick::best_blind_pick;
use ls_draft::recommend::Context;
use ls_model::MatchupMatrix;
use ls_model::mastery::{MasteryTerm, masteries};
use ls_model::strategy::find_strategy;
use ls_parity::{cases, check_output};
use serde_json::{Value, json};

async fn matrix() -> MatchupMatrix {
    let dst = Db::open_in_memory().await.unwrap();
    let src = LegacySource {
        db: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../tests/fixtures/parity/parity.db"),
        json_dir: None,
        model: None,
    };
    let scope = Scope {
        reference: true,
        personal: false,
    };
    import(&src, &dst, scope).await.unwrap();
    MatchupMatrix::load(&dst).await.unwrap()
}

fn context_of(matrix: &MatchupMatrix, input: &Value) -> Context {
    let games: Vec<(String, f64)> = input["mastery_games"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (g[0].as_str().unwrap().to_owned(), g[1].as_f64().unwrap()))
        .collect();
    let pool = input["pool"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| ChampionId(u32::try_from(id.as_u64().unwrap()).unwrap()))
        .collect();
    Context::new(
        matrix.clone(),
        input["k_matchup"].as_f64().unwrap(),
        input["k_synergy"].as_f64().unwrap(),
        pool,
        find_strategy(input["strategy"].as_str(), &[]),
        MasteryTerm::new(masteries(&games, MASTERY_K, None)),
    )
}

#[tokio::test]
async fn blind_pick() {
    let matrix = matrix().await;
    let all = cases("blind_pick");
    assert!(!all.is_empty(), "aucun cas dans cases/blind_pick");
    for case in &all {
        let ctx = context_of(&matrix, &case.input);
        let lane = case.input["lane"].as_str().map(|r| r.parse().unwrap());
        let first = best_blind_pick(&ctx, lane, &[]).unwrap();
        let second = best_blind_pick(&ctx, lane, &[first]).unwrap();
        if let Err(e) = check_output(case, &json!([first.0, second.0])) {
            panic!("{}: {e}", case.file.display());
        }
    }
}

#[test]
fn pool_vide_rien_a_survoler() {
    let ctx = Context::new(
        MatchupMatrix::default(),
        1.0,
        1.0,
        vec![],
        find_strategy(None, &[]),
        MasteryTerm::default(),
    );
    assert_eq!(best_blind_pick(&ctx, None, &[]), None);
}
