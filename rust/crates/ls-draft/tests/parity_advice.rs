//! Parité des conseils et de l'instantané (SPEC-65 §4.4, tâche 346) : sondes `pick_advice`,
//! `swap_advice`, `duel_summary` et `snapshot`, écrites par `scripts/parity/dump.py`. La matrice est
//! relue de la copie en mémoire du référentiel de `parity.db`.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};
use ls_domain::config::analysis::MASTERY_K;
use ls_domain::config::draft::SNAPSHOT_BAN_COUNT;
use ls_domain::{ChampionId, Role};
use ls_draft::bans::BanAdvice;
use ls_draft::duel;
use ls_draft::final_analysis::Models;
use ls_draft::parse::parse_session;
use ls_draft::pick_advice::{self, pick_advice, request_effect};
use ls_draft::recommend::{Context, recommend};
use ls_draft::snapshot::{SnapshotInput, build_snapshot};
use ls_draft::state::Swap;
use ls_draft::swap_advice::{self, has_open_swap, role_swaps};
use ls_model::MatchupMatrix;
use ls_model::game_eval::{GameEvaluator, Placed};
use ls_model::mastery::{MasteryTerm, masteries};
use ls_model::pick_order::from_meta;
use ls_model::strategy::find_strategy;
use ls_parity::{Case, cases, check_output};
use serde_json::{Value, json};

/// Racine du dépôt, depuis le `CARGO_MANIFEST_DIR` de ce crate.
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
}

/// Matrice du référentiel de `parity.db`, importé dans une base en mémoire.
async fn matrix() -> MatchupMatrix {
    let dst = Db::open_in_memory().await.expect("base en mémoire");
    let src = LegacySource {
        db: root()
            .join("tests")
            .join("fixtures")
            .join("parity")
            .join("parity.db"),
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

fn lane(value: &Value) -> Option<Role> {
    value.as_str().map(|text| text.parse().unwrap())
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn float(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

fn swaps_of(value: &Value) -> Vec<Swap> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|swap| Swap {
            kind: text(&swap["kind"]).to_owned(),
            id: swap["id"].as_i64(),
            cell_id: swap["cell_id"].as_i64(),
            state: text(&swap["state"]).to_owned(),
        })
        .collect()
}

/// Les cas d'une sonde, comparés un à un ; les écarts sont rapportés ensemble.
fn check(probe: &str, run: impl Fn(&Case) -> Value) {
    let all = cases(probe);
    assert!(!all.is_empty(), "aucun cas dans cases/{probe}");
    let ecarts: Vec<String> = all
        .iter()
        .filter_map(|case| {
            check_output(case, &run(case))
                .err()
                .map(|e| format!("{}: {e}", case.file.display()))
        })
        .collect();
    assert!(
        ecarts.is_empty(),
        "{} écart(s) de parité ({probe}) :\n{}",
        ecarts.len(),
        ecarts[..ecarts.len().min(20)].join("\n")
    );
}

#[test]
fn pick_advice_sonde() {
    check("pick_advice", |case| {
        let input = &case.input;
        let ranks: BTreeMap<i64, u32> = input["ranks"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(cell, rank)| {
                (
                    cell.parse().unwrap(),
                    u32::try_from(rank.as_u64().unwrap()).unwrap(),
                )
            })
            .collect();
        let advice = pick_advice(
            &from_meta(input["meta"].as_str()),
            lane(&input["lane"]),
            input["my_cell"].as_i64(),
            &ranks,
            &swaps_of(&input["swaps"]),
        );
        let effects: serde_json::Map<String, Value> = advice
            .iter()
            .flat_map(|advice| {
                let ranks = &ranks;
                (0..10)
                    .chain([99])
                    .map(move |cell| (cell.to_string(), json!(request_effect(advice, ranks, cell))))
            })
            .collect();
        json!({
            "advice": advice.map(|a| json!({
                "lane": a.lane.as_str(),
                "side": a.side.as_str(),
                "mode": a.mode,
                "target": a.target,
                "current": a.current,
                "cell_id": a.cell_id,
                "target_cell": a.target_cell,
            })),
            "effects": effects,
        })
    });
}

/// Équipes de la sonde `swap_advice` : `[cellule, champion, poste]` côté allié.
fn placed_of(entry: &Value) -> Placed {
    (
        id(&entry[entry.as_array().unwrap().len() - 2]),
        lane(&entry[entry.as_array().unwrap().len() - 1]),
    )
}

#[tokio::test]
async fn swap_advice_sonde() {
    let matrix = matrix().await;
    let first = &cases("swap_advice")[0].input;
    let evaluator = GameEvaluator::new(
        &matrix,
        float(&first["k_matchup"]),
        float(&first["k_synergy"]),
    );
    let mastery = MasteryTerm::default();
    let models = Models {
        evaluator: &evaluator,
        matrix: &matrix,
        mastery: &mastery,
    };
    check("swap_advice", |case| {
        let input = &case.input;
        let allies: Vec<(i64, Placed)> = input["allies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| (entry[0].as_i64().unwrap(), placed_of(entry)))
            .collect();
        let enemies: Vec<Placed> = input["enemies"]
            .as_array()
            .unwrap()
            .iter()
            .map(placed_of)
            .collect();
        let swaps = swaps_of(&input["swaps"]);
        json!({
            "open_position": has_open_swap(&swaps, "position"),
            "open_pick_order": has_open_swap(&swaps, "pick_order"),
            "advice": role_swaps(&models, &allies, &enemies, input["me"].as_i64(), &swaps),
        })
    });
}

/// Applique `[chemin, valeur]` à `data` (`{"__delete__": true}` supprime la clé).
fn apply_edits(data: &mut Value, edits: &Value) {
    for edit in edits.as_array().unwrap() {
        let path = edit[0].as_array().unwrap();
        let (last, parents) = path.split_last().unwrap();
        let mut node = &mut *data;
        for key in parents {
            node = match key {
                Value::String(k) => node.get_mut(k.as_str()).unwrap(),
                other => node
                    .get_mut(usize::try_from(other.as_u64().unwrap()).unwrap())
                    .unwrap(),
            };
        }
        let value = &edit[1];
        let delete = value.get("__delete__").is_some();
        match (last, delete) {
            (Value::String(k), true) => {
                node.as_object_mut().unwrap().remove(k.as_str());
            }
            (Value::String(k), false) => node[k.as_str()] = value.clone(),
            (index, _) => node[usize::try_from(index.as_u64().unwrap()).unwrap()] = value.clone(),
        }
    }
}

#[test]
fn duel_summary_sonde() {
    check("duel_summary", |case| {
        let input = &case.input;
        let page = if let Some(name) = input["fixture"].as_str() {
            let path = root()
                .join("tests")
                .join("fixtures")
                .join(format!("{name}.json"));
            let fixture: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
            let mut page = json!({"matchupSummary": fixture["matchupSummary"]});
            apply_edits(&mut page, &input["edits"]);
            Some(page)
        } else {
            Some(input["page"].clone()).filter(|page| !page.is_null())
        };
        json!(duel::read(page.as_ref()))
    });
}

/// Le contexte d'une draft de la sonde `snapshot` : K, pool, stratégie et maîtrise.
fn context_of(matrix: &MatchupMatrix, input: &Value) -> Context {
    let games: Vec<(String, f64)> = input["mastery_games"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (text(&g[0]).to_owned(), float(&g[1])))
        .collect();
    Context::new(
        matrix.clone(),
        float(&input["k_matchup"]),
        float(&input["k_synergy"]),
        ids(&input["pool"]),
        find_strategy(input["strategy"].as_str(), &[]),
        MasteryTerm::new(masteries(&games, MASTERY_K, None)),
    )
}

#[tokio::test]
async fn snapshot_sonde() {
    let matrix = matrix().await;
    check("snapshot", |case| {
        let input = &case.input;
        let ctx = context_of(&matrix, input);
        let state =
            parse_session(&input["session"], &mut BTreeMap::new(), ctx.distributions()).state;
        let recommendation = recommend(&ctx, &state);
        let line = from_meta(input["pick_order_meta"].as_str());
        let rows: Vec<BanAdvice> = input["ban_rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| BanAdvice {
                champion: id(&row[0]),
                gain: float(&row[1]),
                best_response: id(&row[2]),
                best_response_value: float(&row[3]),
                matchups: usize::try_from(row[4].as_u64().unwrap()).unwrap(),
            })
            .collect();
        let snapshot = build_snapshot(
            &ctx,
            &state,
            &recommendation,
            SnapshotInput {
                swap_advice: swap_advice::for_state(&ctx.models(), &state),
                pick_advice: pick_advice::for_state(&state, &line),
                ban_gains: rows.iter().map(|row| (row.champion, row.gain)).collect(),
                ban_advice: rows.into_iter().take(SNAPSHOT_BAN_COUNT).collect(),
                pool_name: input["pool_name"].as_str().map(str::to_owned),
                pool: ids(&input["pool"]),
                loadout: Some(input["loadout"].clone()).filter(|v| !v.is_null()),
                strategies: input["strategies"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|name| text(name).to_owned())
                    .collect(),
            },
        );
        serde_json::to_value(&snapshot).unwrap()
    });
}
