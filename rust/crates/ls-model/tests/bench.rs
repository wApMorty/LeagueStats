//! Bench de la phase 3 (SPEC-64 §4.8) : `cargo test --release -p ls-model --test bench -- --ignored
//! --nocapture`. Mêmes entrées que `python -m scripts.parity.baseline --model` : `parity.db` et
//! `crawl_parity.db` des fixtures, même draft. Résultats dans `docs/migration/BASELINE.md`.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ls_db::legacy::{LegacySource, Scope, import, import_crawl};
use ls_db::{CrawlDb, Db};
use ls_domain::Role;
use ls_domain::config::winprob::WINPROB_MAX_ROWS;
use ls_model::MatchupMatrix;
use ls_model::game_eval::GameEvaluator;
use ls_model::refresh::after_scrape;
use ls_model::shrink::read_shrink_k;
use ls_model::winprob::train::report;

/// Draft complète du bench, `(nom, poste)` : alliés puis ennemis (même liste que `baseline.py`).
const ALLIES: [(&str, Role); 5] = [
    ("Aatrox", Role::Top),
    ("Vi", Role::Jungle),
    ("Ahri", Role::Middle),
    ("Jinx", Role::Bottom),
    ("Thresh", Role::Support),
];
const ENEMIES: [(&str, Role); 5] = [
    ("Darius", Role::Top),
    ("Graves", Role::Jungle),
    ("Yasuo", Role::Middle),
    ("Ezreal", Role::Bottom),
    ("Lulu", Role::Support),
];
/// Répétitions de chaque mesure ; la médiane est retenue.
const LOAD_RUNS: usize = 5;
const EVAL_RUNS: usize = 1000;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/parity")
}

fn median(mut values: Vec<Duration>) -> Duration {
    values.sort();
    values[values.len() / 2]
}

#[tokio::test]
#[ignore = "bench chronométré, lancé à la main en --release"]
async fn bench_phase_3() {
    let db = Db::open_in_memory().await.unwrap();
    let src = LegacySource {
        db: fixtures().join("parity.db"),
        json_dir: None,
        model: None,
    };
    let scope = Scope {
        reference: true,
        personal: false,
    };
    import(&src, &db, scope).await.unwrap();
    // L'import ne reporte pas les K de `db_meta` : `after_scrape` les recalcule, comme le pipeline.
    after_scrape(&db, None).await;

    // Chargement : matrice puis évaluateur (le `GameEvaluator(db)` + `warm` du Python).
    let mut loads = Vec::new();
    let mut loaded = None;
    for _ in 0..LOAD_RUNS {
        let start = Instant::now();
        let matrix = MatchupMatrix::load(&db).await.unwrap();
        let evaluator = GameEvaluator::load(&db, &matrix).await.unwrap();
        loads.push(start.elapsed());
        loaded = Some((matrix, evaluator));
    }
    let (matrix, evaluator) = loaded.unwrap();
    println!(
        "[DATA] K de shrink : {:?}",
        read_shrink_k(&db).await.unwrap()
    );

    let placed = |team: &[(&str, Role)]| {
        team.iter()
            .map(|(name, role)| (matrix.id_of(name).unwrap(), Some(*role)))
            .collect::<Vec<_>>()
    };
    let (allies, enemies) = (placed(&ALLIES), placed(&ENEMIES));
    let mut evals = Vec::new();
    let mut logit = 0.0;
    for _ in 0..EVAL_RUNS {
        let start = Instant::now();
        logit = std::hint::black_box(evaluator.team_logit(&allies, &enemies));
        evals.push(start.elapsed());
    }

    let crawl = CrawlDb::open_in_memory().await.unwrap();
    import_crawl(&fixtures().join("crawl_parity.db"), &crawl)
        .await
        .unwrap();
    let start = Instant::now();
    let trained = report(&crawl, WINPROB_MAX_ROWS, None).await.unwrap();
    let training = start.elapsed();

    println!(
        "[DATA] chargement matrice + évaluateur : {:?} (médiane de {LOAD_RUNS})",
        median(loads)
    );
    println!(
        "[DATA] évaluation d'une draft complète : {:?} (médiane de {EVAL_RUNS}), logit {logit:.6}",
        median(evals)
    );
    println!(
        "[DATA] entraînement sur crawl_parity.db : {training:?} ({} images d'entraînement)",
        trained.train_images
    );
}
