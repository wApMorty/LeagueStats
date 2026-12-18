//! Parité du cœur (SPEC-64 §4.5, tâche 332) : sondes `shrink`, `champion_scores`, `scoring`,
//! `calibration`, écrites par `scripts/parity/dump.py`. Les noms de champions des cas sont résolus
//! en `ChampionId` par la matrice chargée depuis une copie en mémoire de `parity.db`.

#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::path::PathBuf;

use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};
use ls_db::repo::derived::{DerivedKey, put_derived};
use ls_domain::{ChampionId, Role};
use ls_model::MatchupMatrix;
use ls_model::calibration::{
    Calibration, auc, brier_score, calibration_buckets, scale_interval, suggest_scale,
};
use ls_model::champion_scores::compute_all;
use ls_model::scoring::{
    ChampionScorer, ScoreContext, calculate_team_winrate, estimate_win_probability,
};
use ls_model::shrink::{
    PairKind, estimate_shrink_k, estimate_signal_variance, lane_strength, read_shrink_k, samples,
    shrunk_lane_winrates,
};
use ls_parity::{Case, cases, check_output};
use serde_json::{Map, Value, json};

/// `parity.db` du dépôt, depuis le `CARGO_MANIFEST_DIR` de ce crate.
fn parity_db() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("parity")
        .join("parity.db")
}

/// Base en mémoire contenant le référentiel de `parity.db`.
async fn imported() -> Db {
    let dst = Db::open_in_memory().await.expect("base en mémoire");
    let src = LegacySource {
        db: parity_db(),
        json_dir: None,
        model: None,
    };
    let scope = Scope {
        reference: true,
        personal: false,
    };
    import(&src, &dst, scope)
        .await
        .expect("import du référentiel de parity.db");
    dst
}

/// Champion d'un nom de cas (casse ignorée).
fn id(matrix: &MatchupMatrix, name: &Value) -> ChampionId {
    let name = name.as_str().expect("nom de champion textuel");
    matrix
        .id_of(name)
        .unwrap_or_else(|| panic!("champion inconnu : {name}"))
}

/// Liste de champions d'un tableau de noms de cas.
fn ids(matrix: &MatchupMatrix, names: &Value) -> Vec<ChampionId> {
    names
        .as_array()
        .expect("liste de noms")
        .iter()
        .map(|n| id(matrix, n))
        .collect()
}

/// Poste d'une valeur de cas (`null` : toutes lanes).
fn role(value: &Value) -> Option<Role> {
    value
        .as_str()
        .map(|s| s.parse::<Role>().expect("poste valide"))
}

/// Nom affiché d'un champion.
fn name(matrix: &MatchupMatrix, champion: ChampionId) -> String {
    matrix
        .name(champion)
        .expect("champion du référentiel")
        .to_owned()
}

/// Accumule les écarts de tous les cas, puis échoue une seule fois.
fn assert_all(probe: &str, outputs: &[(Case, Value)]) {
    let ecarts: Vec<String> = outputs
        .iter()
        .filter_map(|(case, actual)| {
            check_output(case, actual)
                .err()
                .map(|e| format!("{}: {e}", case.file.display()))
        })
        .collect();
    assert!(!cases(probe).is_empty(), "aucun cas dans cases/{probe}");
    assert!(
        ecarts.is_empty(),
        "{} écart(s) de parité ({probe}) :\n{}",
        ecarts.len(),
        ecarts.join("\n")
    );
}

#[tokio::test]
async fn shrink_match_python() {
    let db = imported().await;
    let matrix = MatchupMatrix::load(&db).await.unwrap();
    let mut outputs = Vec::new();
    for case in cases("shrink") {
        let part = case.input["part"].as_str().unwrap();
        let actual = match part {
            "signal" => {
                let kind = match case.input["table"].as_str().unwrap() {
                    "matchups" => PairKind::Matchups,
                    _ => PairKind::Synergies,
                };
                let table = samples(&matrix, kind);
                json!({
                    "k": estimate_shrink_k(&table),
                    "signal_variance": estimate_signal_variance(&table),
                })
            }
            "shrunk_lane_winrates" | "lane_strength" => {
                let lane = role(&case.input["lane"]);
                let values = if part == "lane_strength" {
                    lane_strength(&matrix, lane)
                } else {
                    shrunk_lane_winrates(&matrix, lane)
                };
                let map: Map<String, Value> = values
                    .into_iter()
                    .map(|(champion, value)| {
                        let key = if part == "lane_strength" {
                            name(&matrix, champion).to_ascii_lowercase()
                        } else {
                            name(&matrix, champion)
                        };
                        (key, json!(value))
                    })
                    .collect();
                Value::Object(map)
            }
            "stored" => {
                // Le Rust ne lit jamais db_meta : les K de la base Python sont écrits ici dans
                // `derived_values` (valeurs invalides ou absentes : clé omise, comme `_stored_k`).
                let mut stored = Map::new();
                let meta = case.input["db_meta"].as_object().unwrap();
                for (key, table) in [
                    ("shrink_k_matchup", "matchups"),
                    ("shrink_k_synergy", "synergies"),
                ] {
                    let parsed = meta
                        .get(key)
                        .and_then(Value::as_str)
                        .and_then(|s| s.parse::<f64>().ok())
                        .filter(|k| k.is_finite() && *k > 0.0);
                    if let Some(k) = parsed {
                        stored.insert(table.to_owned(), json!(k));
                    }
                }
                let mut conn = db.pool().acquire().await.unwrap();
                put_derived(&mut conn, DerivedKey::ShrinkK, &Value::Object(stored), 0)
                    .await
                    .unwrap();
                drop(conn);
                let k = read_shrink_k(&db).await.unwrap();
                json!({
                    "matchups": k.matchup_or_fallback(),
                    "synergies": k.synergy_or_fallback(),
                    "measured": k.is_measured(),
                })
            }
            other => panic!("partie inconnue : {other}"),
        };
        outputs.push((case, actual));
    }
    assert_all("shrink", &outputs);
}

#[tokio::test]
async fn champion_scores_match_python() {
    let db = imported().await;
    let matrix = MatchupMatrix::load(&db).await.unwrap();
    let rows = compute_all(&matrix, &Calibration::default());
    let mut outputs = Vec::new();
    for case in cases("champion_scores") {
        let champion = id(&matrix, &case.input["champion"]);
        let mut actual = Map::new();
        for row in rows.iter().filter(|r| r.champion == champion) {
            actual.insert(
                row.lane_key().to_owned(),
                json!({
                    "avg_delta2": row.avg_delta2,
                    "variance": row.variance,
                    "coverage": row.coverage,
                    "peak_impact": row.peak_impact,
                    "volatility": row.volatility,
                    "target_ratio": row.target_ratio,
                }),
            );
        }
        outputs.push((case, Value::Object(actual)));
    }
    assert_all("champion_scores", &outputs);
}

#[tokio::test]
async fn scoring_match_python() {
    let db = imported().await;
    let matrix = MatchupMatrix::load(&db).await.unwrap();
    let mut outputs = Vec::new();
    for case in cases("scoring") {
        let actual = match case.input["kind"].as_str().unwrap() {
            "score" => score_case(&matrix, &case.input),
            "team_winrate" => {
                let winrates: Vec<f64> = case.input["winrates"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_f64().unwrap())
                    .collect();
                json!({
                    "team_winrate": calculate_team_winrate(&winrates),
                    "estimate": estimate_win_probability(&winrates),
                })
            }
            other => panic!("genre inconnu : {other}"),
        };
        outputs.push((case, actual));
    }
    assert_all("scoring", &outputs);
}

/// Sortie d'un cas `kind: score` : scores du champion contre l'équipe partielle.
fn score_case(matrix: &MatchupMatrix, input: &Value) -> Value {
    let champion = id(matrix, &input["champion"]);
    let team = ids(matrix, &input["team"]);
    let banned = ids(matrix, &input["banned"]);
    let allies = ids(matrix, &input["allies"]);
    let lane = role(&input["lane"]);
    let player_lane = role(&input["player_lane"]);
    let enemy_lanes: Option<HashMap<ChampionId, Role>> =
        input["enemy_lanes"].as_object().map(|lanes| {
            lanes
                .iter()
                .map(|(enemy, lane)| (id(matrix, &json!(enemy)), role(lane).unwrap()))
                .collect()
        });
    let gate = input["gate"].as_bool().unwrap();
    let scorer = ChampionScorer::new(matrix, gate);
    let matchups = matrix.matchups_of(champion, lane);
    let ctx = ScoreContext {
        champion: Some(champion),
        team: &team,
        banned: &banned,
        lane,
        enemy_lanes: enemy_lanes.as_ref(),
        player_lane,
    };
    let score = scorer.score_against_team(&matchups, &ctx);
    json!({
        "avg_delta2": scorer.avg_delta2(&matchups),
        "avg_winrate": scorer.avg_winrate(&matchups),
        "score_against_team": score,
        "synergy_bonus": scorer.calculate_synergy_bonus(champion, &allies, lane),
        "final_score": scorer.calculate_final_score_with_synergies(score, champion, &allies),
    })
}

#[tokio::test]
async fn calibration_match_python() {
    let mut outputs = Vec::new();
    for case in cases("calibration") {
        let rows: Vec<(f64, i64)> = case.input["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pair| (pair[0].as_f64().unwrap(), pair[1].as_i64().unwrap()))
            .collect();
        let confidence = case.input["ci"][0].as_f64().unwrap();
        let resamples = usize::try_from(case.input["ci"][1].as_u64().unwrap()).unwrap();
        let seed = case.input["seed"].as_u64().unwrap();
        let buckets: Vec<Value> = calibration_buckets(&rows)
            .iter()
            .map(|b| {
                json!({
                    "lo": b.lo,
                    "hi": b.hi,
                    "n": b.n,
                    "predicted": b.predicted,
                    "observed": b.observed,
                })
            })
            .collect();
        let interval = scale_interval(&rows, confidence, resamples, seed)
            .map_or(Value::Null, |(low, high)| json!([low, high]));
        let actual = json!({
            "buckets": buckets,
            "brier": brier_score(&rows),
            "suggest_scale": suggest_scale(&rows),
            "auc": auc(&rows),
            "scale_interval": interval,
        });
        outputs.push((case, actual));
    }
    assert_all("calibration", &outputs);
}
