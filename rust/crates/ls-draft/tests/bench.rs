//! Bench de la phase 4 (SPEC-65 §4.5) : `cargo test --release -p ls-draft --test bench -- --ignored
//! --nocapture`. Chronomètre `recommend` sur chaque préfixe des cas de la sonde `draft_recommend`
//! (`Context` construit une fois par draft, lecture de la session hors chrono). Même corpus et même
//! affichage que `python scripts/parity/baseline.py --draft`. Échoue si le p90 dépasse
//! `DRAFT_RECOMMEND_P90_MS`.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};
use ls_domain::ChampionId;
use ls_domain::config::analysis::MASTERY_K;
use ls_domain::config::draft::DRAFT_RECOMMEND_P90_MS;
use ls_draft::parse::parse_session;
use ls_draft::recommend::{Context, recommend};
use ls_model::MatchupMatrix;
use ls_model::mastery::{MasteryTerm, masteries};
use ls_model::strategy::find_strategy;
use ls_parity::cases;
use serde_json::Value;

/// Matrice du référentiel de `parity.db`, importé dans une base en mémoire.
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

/// Le contexte d'une draft de la sonde, ses K, son pool, sa stratégie et sa maîtrise.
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

/// Médiane et 90e centile (méthode « exclusive » de `statistics.quantiles(n=10)[8]`) d'une liste
/// triée de durées en ms.
fn median_p90(sorted: &[f64]) -> (f64, f64) {
    let n = sorted.len();
    let median = if n % 2 == 1 {
        sorted[n / 2]
    } else {
        f64::midpoint(sorted[n / 2 - 1], sorted[n / 2])
    };
    let m = n + 1;
    let j = (9 * m / 10).clamp(1, n - 1);
    let delta = f64::from(u32::try_from(9 * m - 10 * j).unwrap());
    let p90 = (sorted[j - 1] * (10.0 - delta) + sorted[j] * delta) / 10.0;
    (median, p90)
}

#[tokio::test]
#[ignore = "bench chronométré, lancé à la main en --release"]
async fn bench_recommend() {
    let matrix = matrix().await;
    let all = cases("draft_recommend");
    let mut times = Vec::new();
    for case in &all {
        let ctx = context_of(&matrix, &case.input);
        for session in case.input["sessions"].as_array().unwrap() {
            let parsed = parse_session(session, &mut BTreeMap::new(), ctx.distributions());
            let start = Instant::now();
            std::hint::black_box(recommend(&ctx, &parsed.state));
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    times.sort_by(f64::total_cmp);
    let (median, p90) = median_p90(&times);
    let max = times[times.len() - 1];
    println!(
        "[DATA] recommend : {} drafts, {} préfixes, médiane {median:.2} ms, p90 {p90:.2} ms, max {max:.2} ms",
        all.len(),
        times.len()
    );
    assert!(
        p90 <= DRAFT_RECOMMEND_P90_MS,
        "p90 {p90:.2} ms au-delà de {DRAFT_RECOMMEND_P90_MS} ms"
    );
}
