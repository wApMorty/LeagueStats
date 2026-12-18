//! Parité de la fin de draft (SPEC-65 §4.4, tâche 345) : sonde `final_analysis`, écrite par
//! `scripts/parity/dump.py`. Un champ `kind` par famille de cas : `analysis` (`build_final_analysis`
//! et ses dépendances), `reality` (postes réels en partie), `outcome` (rapprochement des prédictions
//! et des parties) et `calibration` (avis de calibration). La matrice est relue de la copie en
//! mémoire du référentiel de `parity.db`.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};
use ls_domain::config::analysis::MASTERY_K;
use ls_domain::{ChampionId, Role};
use ls_draft::calibration_notice::{diagnose, format_proposal, next_version, should_trigger};
use ls_draft::final_analysis::{
    FinalInput, Models, build_final_analysis, build_plan, duel_cell, evaluation_of, face_offs,
    my_champion, plan_target,
};
use ls_draft::outcome::{
    PendingPrediction, RecentMatch, closest_first, composition_confirms, parse_created_utc,
    temporal_candidates,
};
use ls_draft::parse::parse_session;
use ls_draft::reality::{RosterEntry, compare, real_lanes, resolve_champions};
use ls_model::MatchupMatrix;
use ls_model::calibration::Calibration;
use ls_model::game_eval::{GameEvaluator, Placed};
use ls_model::lane_indices::LaneIndices;
use ls_model::mastery::{MasteryTerm, masteries};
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

/// Matrice du référentiel de `parity.db`, importé dans une base en mémoire.
async fn matrix() -> MatchupMatrix {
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
    MatchupMatrix::load(&dst).await.unwrap()
}

fn id(value: &Value) -> ChampionId {
    ChampionId(u32::try_from(value.as_u64().unwrap()).unwrap())
}

fn ids(value: &Value) -> Vec<ChampionId> {
    value.as_array().unwrap().iter().map(id).collect()
}

fn role(value: &Value) -> Role {
    value.as_str().unwrap().parse().unwrap()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

/// La valeur si elle n'est pas `null`.
fn some(value: &Value) -> Option<Value> {
    (!value.is_null()).then(|| value.clone())
}

fn float(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

/// Les `face_offs` d'une équipe en JSON : `[allié, ennemi, face à face]`.
fn face_offs_json(allies: &[Placed], enemies: &[Placed]) -> Value {
    face_offs(allies, enemies)
        .into_iter()
        .map(|(ally, enemy, paired)| json!([ally, enemy, paired]))
        .collect()
}

/// `analysis`, `part: draft` : `build_final_analysis` sur une draft déroulée jusqu'à son terme.
fn analysis_draft(matrix: &MatchupMatrix, input: &Value) -> Value {
    let evaluator = GameEvaluator::new(
        matrix,
        float(&input["k_matchup"]),
        float(&input["k_synergy"]),
    );
    let games: Vec<(String, f64)> = input["mastery_games"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (text(&g[0]).to_owned(), float(&g[1])))
        .collect();
    let mastery = MasteryTerm::new(masteries(&games, MASTERY_K, None));
    let state = parse_session(
        &input["session"],
        &mut BTreeMap::new(),
        &matrix.lane_distributions(),
    )
    .state;
    let lanes: BTreeMap<ChampionId, Role> = input["lanes"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(champion, r)| (ChampionId(champion.parse().unwrap()), role(r)))
        .collect();
    let indices: LaneIndices = serde_json::from_value(input["indices"].clone()).unwrap();
    let fallback = some(&input["fallback_lane"]).map(|r| role(&r));
    let plan = plan_target(&state, &state.enemy_picks, &lanes, fallback).and_then(|target| {
        build_plan(
            matrix,
            target,
            some(&input["fiche"]),
            &indices,
            some(&input["duel"]),
        )
    });
    let models = Models {
        evaluator: &evaluator,
        matrix,
        mastery: &mastery,
    };
    let placed = |picks: &[ChampionId]| -> Vec<Placed> {
        picks.iter().map(|&c| (c, lanes.get(&c).copied())).collect()
    };
    let (allies, enemies) = (placed(&state.ally_picks), placed(&state.enemy_picks));
    let analysis = build_final_analysis(
        &models,
        FinalInput {
            ally_picks: state.ally_picks.clone(),
            enemy_picks: state.enemy_picks.clone(),
            lanes: lanes.clone(),
            my_champion: my_champion(&state),
            loadout: some(&input["loadout"]),
            plan,
        },
    );
    json!({
        "analysis": serde_json::to_value(&analysis).unwrap(),
        "duel_cells": analysis.lines.iter().map(|l| duel_cell(l.duel)).collect::<Vec<_>>(),
        "evaluation_line": evaluation_of(analysis.draft_diff).1,
        "face_offs": face_offs_json(&allies, &enemies),
    })
}

/// `analysis`, `part: format` : `duel_cell` et `evaluation_of` sur des valeurs limites.
fn analysis_format(input: &Value) -> Value {
    json!({
        "duel_cells": input["points"].as_array().unwrap().iter()
            .map(|p| duel_cell(p.as_f64())).collect::<Vec<_>>(),
        "evaluations": input["diffs"].as_array().unwrap().iter()
            .map(|d| {
                let (label, line) = evaluation_of(float(d));
                json!([label, line])
            }).collect::<Vec<_>>(),
    })
}

/// `analysis`, `part: face_offs` : l'appariement d'équipes de 0 à 5 champions.
fn analysis_face_offs(input: &Value) -> Value {
    let team = |lanes: &Value, prefix: u32| -> Vec<Placed> {
        lanes
            .as_array()
            .unwrap()
            .iter()
            .zip(prefix..)
            .map(|(r, index)| (ChampionId(index), some(r).map(|r| role(&r))))
            .collect()
    };
    let rows: Vec<Value> = input["teams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| face_offs_json(&team(&t["allies"], 0), &team(&t["enemies"], 100)))
        .collect();
    json!({ "face_offs": rows })
}

/// `reality` : résolution des noms, postes réels et comparaison aux postes prédits.
fn reality(input: &Value) -> Value {
    let roster: Vec<RosterEntry> = serde_json::from_value(input["roster"].clone()).unwrap();
    let names: Vec<(ChampionId, String)> = input["names"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| (id(&n[0]), text(&n[1]).to_owned()))
        .collect();
    let predicted: Vec<(ChampionId, Role)> = input["predicted"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (id(&p[0]), role(&p[1])))
        .collect();
    let resolved = resolve_champions(&roster, &names);
    let real = real_lanes(&resolved);
    let comparison = compare(&predicted, &real);
    json!({
        "resolved": resolved.iter()
            .map(|(c, entry)| (c.0.to_string(), serde_json::to_value(entry).unwrap()))
            .collect::<Map<_, _>>(),
        "real": real.iter().map(|(c, r)| (c.0.to_string(), json!(r.as_str())))
            .collect::<Map<_, _>>(),
        "comparison": {
            "checked": comparison.checked,
            "mismatches": comparison.mismatches.iter().map(|m| json!({
                "champion_id": m.champion_id.0,
                "predicted": m.predicted.as_str(),
                "real": m.real.as_str(),
            })).collect::<Vec<_>>(),
            "unverified": comparison.unverified.iter().map(|c| c.0).collect::<Vec<_>>(),
        },
    })
}

/// `outcome`, `part: match` : paires temporelles, tri par écart, confirmation par composition.
fn outcome_match(input: &Value) -> Value {
    let pending: Vec<PendingPrediction> = input["pending"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| PendingPrediction {
            id: p["id"].as_i64().unwrap(),
            created_utc: p["created_utc"].as_str().map(str::to_owned),
            ally_champions: ids(&p["ally_champions"]),
            enemy_champions: ids(&p["enemy_champions"]),
        })
        .collect();
    let matches: Vec<RecentMatch> = input["matches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| RecentMatch {
            game_id: m["game_id"].as_i64().unwrap(),
            game_creation_ms: m["game_creation_ms"].as_i64(),
            team_id: m["team_id"].as_i64(),
            win: m["win"].as_bool().unwrap(),
        })
        .collect();
    let participants: BTreeMap<i64, Vec<(i64, Vec<ChampionId>)>> = input["participants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let teams = entry[1]
                .as_array()
                .unwrap()
                .iter()
                .map(|team| (team[0].as_i64().unwrap(), ids(&team[1])))
                .collect();
            (entry[0].as_i64().unwrap(), teams)
        })
        .collect();

    let mut candidates = temporal_candidates(&pending, &matches);
    let rows = |candidates: &[ls_draft::outcome::Candidate]| -> Value {
        candidates
            .iter()
            .map(|c| {
                json!([
                    pending[c.prediction].id,
                    matches[c.game].game_id,
                    c.delta_seconds
                ])
            })
            .collect()
    };
    let unsorted = rows(&candidates);
    closest_first(&mut candidates);
    let confirms: Vec<bool> = candidates
        .iter()
        .map(|c| {
            let game = &matches[c.game];
            composition_confirms(&pending[c.prediction], game, &participants[&game.game_id])
        })
        .collect();
    json!({ "pairs": unsorted, "sorted": rows(&candidates), "confirms": confirms })
}

/// `calibration` : `should_trigger`, `next_version` ou `diagnose` selon `part`.
fn calibration(input: &Value) -> Value {
    match text(&input["part"]) {
        "trigger" => json!({
            "triggers": input["pairs"].as_array().unwrap().iter()
                .map(|p| should_trigger(p[0].as_i64().unwrap(), p[1].as_i64().unwrap()))
                .collect::<Vec<_>>(),
        }),
        "version" => json!({
            "next": input["versions"].as_array().unwrap().iter()
                .map(|v| next_version(text(v))).collect::<Vec<_>>(),
        }),
        "diagnose" => {
            let rows: Vec<(f64, i64)> = input["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| (float(&r[0]), r[1].as_i64().unwrap()))
                .collect();
            let current = Calibration {
                version: text(&input["model_version"]).to_owned(),
                ..Calibration::default()
            };
            let diagnostic = diagnose(&rows, &current);
            json!({
                "n": diagnostic.n,
                "scale": diagnostic.scale,
                "low": diagnostic.low,
                "high": diagnostic.high,
                "proposal": diagnostic.proposal.as_ref().map(|p| json!({
                    "scale": p.scale,
                    "low": p.low,
                    "high": p.high,
                    "k_matchup": p.k_matchup,
                    "k_synergy": p.k_synergy,
                    "k_intrinsic": p.k_intrinsic,
                    "model_version": p.model_version,
                })),
                "refusal": diagnostic.refusal,
                "formatted": diagnostic.proposal.as_ref().map(|p| format_proposal(&current, p)),
            })
        }
        other => panic!("part inconnue : {other}"),
    }
}

/// La sortie Rust d'un cas, selon son `kind`.
fn run(matrix: &MatchupMatrix, case: &Case) -> Value {
    let input = &case.input;
    match (text(&input["kind"]), input["part"].as_str()) {
        ("analysis", Some("draft")) => analysis_draft(matrix, input),
        ("analysis", Some("format")) => analysis_format(input),
        ("analysis", Some("face_offs")) => analysis_face_offs(input),
        ("reality", _) => reality(input),
        ("outcome", Some("parse")) => json!({
            "seconds": input["created"].as_array().unwrap().iter()
                .map(|c| c.as_str().and_then(parse_created_utc)).collect::<Vec<_>>(),
        }),
        ("outcome", Some("match")) => outcome_match(input),
        ("calibration", _) => calibration(input),
        other => panic!("cas inconnu : {other:?} dans {}", case.file.display()),
    }
}

#[tokio::test]
async fn final_analysis() {
    let matrix = matrix().await;
    let all = cases("final_analysis");
    assert!(!all.is_empty(), "aucun cas dans cases/final_analysis");
    let mut ecarts = Vec::new();
    for case in &all {
        if let Err(e) = check_output(case, &run(&matrix, case)) {
            ecarts.push(format!("{}: {e}", case.file.display()));
        }
    }
    assert!(
        ecarts.is_empty(),
        "{} écart(s) de parité (final_analysis) :\n{}",
        ecarts.len(),
        ecarts[..ecarts.len().min(20)].join("\n")
    );
}
