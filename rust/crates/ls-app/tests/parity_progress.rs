//! Parité des écrans Rang, Progression et Calibration (SPEC-68 tâche 372 b) : sonde `client_progress`,
//! écrite par `scripts/parity/client_progress.py`. `rank_view`, `progression_view` et `calibration_view`
//! doivent rendre ce que rendent ceux de `src/client/data.py`, au caractère près (SVG compris), sur les photos,
//! l'historique et les prédictions fictives du cas.

#![allow(clippy::unwrap_used)]

use ls_app::views::calibration::{Reading, calibration_view, chosen_version};
use ls_app::views::progression::{progression_view, shown_role};
use ls_app::views::rank::rank_view;
use ls_db::repo::coaching::HistoryRow;
use ls_db::repo::ranks::RankShot;
use ls_model::calibration::{Calibration, Row};
use ls_parity::{cases, check_output};
use serde_json::Value;

/// Les photos de rang du cas.
fn photos(input: &Value) -> Vec<RankShot> {
    input["photos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| RankShot {
            captured: p["captured"].as_str().unwrap().to_owned(),
            queue: p["queue"].as_str().unwrap().to_owned(),
            tier: p["tier"].as_str().unwrap().to_owned(),
            division: p["division"].as_str().map(str::to_owned),
            lp: p["lp"].as_i64().unwrap(),
            wins: p["wins"].as_i64(),
            losses: p["losses"].as_i64(),
            lp_delta: p["lp_delta"].as_i64(),
            game_id: p["game_id"].as_i64(),
        })
        .collect()
}

/// Les lignes d'historique du cas, de la plus récente à la plus ancienne.
fn history(input: &Value) -> Vec<HistoryRow> {
    input["history"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| HistoryRow {
            game_id: r["game_id"].as_i64().unwrap(),
            created_ms: 0,
            role: None,
            champion_id: None,
            metric: r["metric"].as_str().unwrap().to_owned(),
            value: r["value"].as_f64().unwrap(),
            norm_mean: r["norm_mean"].as_f64(),
            norm_n: r["norm_n"].as_i64(),
            z_norm: r["z_norm"].as_f64(),
            objective_value: r["objective_value"].as_f64(),
            z_objective: r["z_objective"].as_f64(),
        })
        .collect()
}

fn progression(input: &Value) -> Value {
    let roles: Vec<(String, i64)> = input["roles"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(role, n)| (role.clone(), n.as_i64().unwrap()))
        .collect();
    let shown = shown_role(&roles, input["role"].as_str());
    serde_json::to_value(progression_view(&roles, &history(input), shown)).unwrap()
}

/// L'écran Calibration : les versions comptées sur leurs issues connues, comme `labelled_versions`.
fn calibration(input: &Value) -> Value {
    let current = Calibration::from_json(&input["current"].to_string()).unwrap();
    let known = |version: &str| -> Vec<Row> {
        input["rows"][version]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| Some((r[0].as_f64()?, r[1].as_i64()?)))
            .collect()
    };
    let mut versions: Vec<(String, i64)> = input["rows"]
        .as_object()
        .unwrap()
        .keys()
        .map(|version| {
            (
                version.clone(),
                i64::try_from(known(version).len()).unwrap(),
            )
        })
        .filter(|(_, count)| *count > 0)
        .collect();
    versions.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let chosen = chosen_version(&versions, input["version"].as_str(), &current.version);
    let rows = chosen.as_deref().map(known).unwrap_or_default();
    let (view, _) = calibration_view(&Reading {
        versions: &versions,
        chosen: chosen.as_deref(),
        rows: &rows,
        current: &current,
        phase_kind: input["phase"].as_str().unwrap(),
    });
    serde_json::to_value(view).unwrap()
}

#[test]
fn les_ecrans_rendent_ce_que_rend_le_client_python() {
    let all = cases("client_progress");
    let mut gaps = Vec::new();
    for case in &all {
        let input = &case.input;
        let actual = match input["op"].as_str().unwrap() {
            "rank" => serde_json::to_value(rank_view(&photos(input))).unwrap(),
            "progression" => progression(input),
            "calibration" => calibration(input),
            other => panic!("op inconnue : {other}"),
        };
        if let Err(gap) = check_output(case, &actual) {
            gaps.push(format!(
                "{} ({}) : {gap}",
                input["label"].as_str().unwrap(),
                case.file.display()
            ));
        }
    }
    assert!(all.len() >= 20, "les cas : {}", all.len());
    assert!(
        gaps.is_empty(),
        "{} écart(s) de parité :\n{}",
        gaps.len(),
        gaps.join("\n")
    );
}
