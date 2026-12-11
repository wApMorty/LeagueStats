//! Recalcul du coaching sur l'import à blanc de la vraie base (SPEC-64 §6, critère 8), lancé à la
//! main par @pj35 :
//!
//! ```text
//! cargo run --release -p import-legacy -- --db <data/db.db> --json-dir <data> --out <tmp>/import.db
//! LSC_RECOMPUTE_DB=<tmp>/import.db cargo test --release -p ls-model --test recompute_coaching -- --ignored --nocapture
//! ```
//!
//! Travaille sur une copie de la base (l'original n'est pas modifié) : vide `game_metrics` et
//! `game_findings`, les recalcule depuis `games`, puis compare aux lignes importées (comptes, et
//! valeurs à 1e-9). Les objectifs `OneTricks` ne se rejouent pas (la page a changé depuis) : ceux
//! de chaque partie sont repris des lignes importées.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use ls_db::Db;
use ls_db::repo::coaching::{GameFindingRow, clear_analysis, list_game_findings, unanalyzed_games};
use ls_db::repo::games::{GameMetricRow, list_game_metrics};
use ls_domain::Role;
use ls_model::coaching::findings::{Objectives, analyze_game};
use ls_model::coaching::grid::Reference;

const TOLERANCE: f64 = 1e-9;
/// Écarts imprimés au plus, par table.
const SHOWN: usize = 20;

fn close(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => (x - y).abs() <= TOLERANCE,
        (None, None) => true,
        _ => false,
    }
}

/// Différences entre deux lignes de métriques de même clé, `None` si égales.
fn metric_diff(old: &GameMetricRow, new: &GameMetricRow) -> Option<String> {
    let same = old.is_player == new.is_player
        && old.role == new.role
        && old.champion_id == new.champion_id
        && close(Some(old.value), Some(new.value))
        && close(old.norm_mean, new.norm_mean)
        && close(old.norm_sd, new.norm_sd)
        && old.norm_n.unwrap_or(0) == new.norm_n.unwrap_or(0)
        && close(old.z_norm, new.z_norm)
        && close(old.objective_value, new.objective_value)
        && close(old.objective_sd, new.objective_sd)
        && old.objective_source == new.objective_source
        && close(old.z_objective, new.z_objective);
    (!same).then(|| format!("importée {old:?}\n      recalculée {new:?}"))
}

/// Objectifs de chaque partie (`metric -> référence`), repris des lignes importées du joueur.
fn imported_objectives(rows: &[GameMetricRow]) -> BTreeMap<i64, Objectives> {
    let mut out: BTreeMap<i64, Objectives> = BTreeMap::new();
    for row in rows.iter().filter(|r| r.is_player) {
        if let Some(mean) = row.objective_value {
            out.entry(row.game_id).or_default().insert(
                row.metric.clone(),
                Reference {
                    mean,
                    sd: row.objective_sd,
                    n: 0,
                    source: row.objective_source.clone().unwrap_or_default(),
                },
            );
        }
    }
    out
}

#[tokio::test]
#[ignore = "lancé à la main sur l'import à blanc de la vraie base (LSC_RECOMPUTE_DB)"]
async fn recompute_coaching_matches_import() {
    let source = PathBuf::from(
        std::env::var("LSC_RECOMPUTE_DB")
            .expect("LSC_RECOMPUTE_DB : base produite par import-legacy"),
    );
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("recompute.db");
    std::fs::copy(&source, &copy).unwrap();
    let db = Db::open(&copy).await.unwrap();

    let key_m = |r: &GameMetricRow| (r.game_id, r.participant_id, r.metric.clone());
    let key_f = |r: &GameFindingRow| (r.game_id, r.polarity.clone(), r.rank);
    let old_metrics = list_game_metrics(&db).await.unwrap();
    let old_findings = list_game_findings(&db).await.unwrap();
    let objectives = imported_objectives(&old_metrics);

    clear_analysis(&db).await.unwrap();
    let (mut analyzed, mut skipped) = (0, 0);
    for record in unanalyzed_games(&db).await.unwrap() {
        let game = objectives.get(&record.game_id).cloned().unwrap_or_default();
        let objective_fn = move |_: i64, _: Role| game.clone();
        match analyze_game(&db, &record, &objective_fn).await {
            Ok(Some(_)) => analyzed += 1,
            _ => skipped += 1,
        }
    }
    let new_metrics = list_game_metrics(&db).await.unwrap();
    let new_findings = list_game_findings(&db).await.unwrap();
    db.pool().close().await;

    let old_m: BTreeMap<_, _> = old_metrics.iter().map(|r| (key_m(r), r)).collect();
    let new_m: BTreeMap<_, _> = new_metrics.iter().map(|r| (key_m(r), r)).collect();
    let mut metric_gaps = Vec::new();
    for (key, old) in &old_m {
        match new_m.get(key) {
            None => metric_gaps.push(format!("{key:?} absente du recalcul")),
            Some(new) => {
                metric_gaps.extend(metric_diff(old, new).map(|d| format!("{key:?} : {d}")));
            }
        }
    }
    metric_gaps.extend(
        new_m
            .keys()
            .filter(|k| !old_m.contains_key(*k))
            .map(|k| format!("{k:?} absente de l'import")),
    );

    let old_f: BTreeMap<_, _> = old_findings.iter().map(|r| (key_f(r), r)).collect();
    let new_f: BTreeMap<_, _> = new_findings.iter().map(|r| (key_f(r), r)).collect();
    let mut finding_gaps = Vec::new();
    for key in old_f
        .keys()
        .chain(new_f.keys().filter(|k| !old_f.contains_key(*k)))
    {
        let (old, new) = (old_f.get(key), new_f.get(key));
        let same = matches!((old, new), (Some(a), Some(b))
            if a.metric == b.metric && a.reference == b.reference && (a.z - b.z).abs() <= TOLERANCE);
        if !same {
            finding_gaps.push(format!("{key:?} : importé {old:?}, recalculé {new:?}"));
        }
    }

    println!("[DATA] parties analysées {analyzed}, passées {skipped}");
    println!(
        "[DATA] game_metrics : {} importées, {} recalculées, {} écarts",
        old_metrics.len(),
        new_metrics.len(),
        metric_gaps.len()
    );
    println!(
        "[DATA] game_findings : {} importés, {} recalculés, {} écarts",
        old_findings.len(),
        new_findings.len(),
        finding_gaps.len()
    );
    for gap in metric_gaps.iter().chain(&finding_gaps).take(2 * SHOWN) {
        println!("  {gap}");
    }
    assert!(
        metric_gaps.is_empty() && finding_gaps.is_empty(),
        "écarts entre le recalcul et l'import (détail ci-dessus)"
    );
}
