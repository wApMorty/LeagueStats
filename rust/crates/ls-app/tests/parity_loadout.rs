//! Parité de la colonne loadout (SPEC-67 tâche 363) : sonde `client_loadout`, écrite par
//! `scripts/parity/client_loadout.py`. Les arbres de runes sont ceux du LCU relevé, les pages `OneTricks`
//! les `tests/fixtures/onetricks_*.json` (réduites par `trim` comme `get_page`), les instantanés ceux de
//! la sonde `snapshot` (référencés, pas recopiés) ; les fiches de plan sont celles du cas.

#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::path::PathBuf;

use ls_app::views::loadout::{normalize_page, pages, plan, runes_payload, validate_page};
use ls_app::views::plan::{plan_view, resolve};
use ls_db::repo::plans::GamePlanRow;
use ls_domain::view::RunePage;
use ls_draft::duel;
use ls_draft::loadout::build::trim;
use ls_draft::snapshot::DraftSnapshot;
use ls_model::lane_indices::Expected;
use ls_parity::{Case, cases, check_output};
use serde_json::{Value, json};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
}

/// La fixture `name`, réduite par `trim` quand elle est brute, telle quelle sinon (comme la sonde).
fn page(name: &Value) -> Option<Value> {
    let name = name.as_str()?;
    let path = root()
        .join("tests")
        .join("fixtures")
        .join(format!("{name}.json"));
    let raw: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    Some(trim(&raw).unwrap_or(raw))
}

/// Les arbres de Data Dragon que la sonde reconstruit depuis le LCU relevé.
fn styles() -> Vec<Value> {
    let path = root().join("tests/fixtures/lcu_forms/styles.json");
    let raw: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    raw.iter()
        .map(|style| {
            let (id, key) = (
                style["id"].as_i64().unwrap(),
                style["idName"].as_str().unwrap(),
            );
            let slots: Vec<Value> = style["slots"]
                .as_array()
                .unwrap()
                .iter()
                .take(4)
                .map(|slot| {
                    let runes: Vec<Value> = slot["perks"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|rune| {
                            json!({
                                "id": rune,
                                "name": format!("Rune {rune}"),
                                "icon": format!("perk-images/Styles/{key}/{rune}.png"),
                            })
                        })
                        .collect();
                    json!({ "runes": runes })
                })
                .collect();
            json!({
                "id": id,
                "key": key,
                "name": style["name"],
                "icon": format!("perk-images/Styles/{id}_{key}.png"),
                "slots": slots,
            })
        })
        .collect()
}

fn ints(value: &Value) -> Vec<i64> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_i64().unwrap())
        .collect()
}

/// L'instantané qu'un cas référence, avec la build écrite que la sonde lui donne.
fn snapshot_of(input: &Value, sources: &[Case]) -> DraftSnapshot {
    let stem = input["snapshot"].as_str().unwrap();
    let source = sources
        .iter()
        .find(|source| source.file.file_stem().and_then(|name| name.to_str()) == Some(stem))
        .unwrap();
    let mut raw = source.output.clone();
    if !input["loadout"].is_null() {
        raw["loadout"] = input["loadout"].clone();
    }
    serde_json::from_value(raw).unwrap()
}

fn rows(input: &Value) -> Vec<GamePlanRow> {
    let text = |row: &Value, key: &str| row[key].as_str().map(str::to_owned);
    input["rows"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(index, row)| GamePlanRow {
            id: i64::try_from(index).unwrap(),
            champion_id: row["champion"].as_i64().unwrap(),
            role: row["role"].as_str().unwrap().to_owned(),
            opponent_id: row["opponent"].as_i64().unwrap(),
            identity: text(row, "identity"),
            power_spikes: text(row, "power_spikes"),
            prio_1: text(row, "prio_1"),
            prio_2: text(row, "prio_2"),
            prio_3: text(row, "prio_3"),
            prio_note: text(row, "prio_note"),
            wave_plan: text(row, "wave_plan"),
            wave_note: text(row, "wave_note"),
            threats: text(row, "threats"),
            mid_game: text(row, "mid_game"),
            source: text(row, "source"),
            updated_ms: 0,
        })
        .collect()
}

fn opponent(input: &Value) -> Option<i64> {
    input["opponent"].as_i64()
}

fn lane(input: &Value) -> &str {
    input["role"].as_str().unwrap()
}

/// Une fiche résolue, comme le dictionnaire de la sonde.
fn sheet(plan: Option<&ls_app::views::plan::GamePlan>) -> Value {
    let Some(plan) = plan else {
        return Value::Null;
    };
    let names = [
        "identity",
        "power_spikes",
        "prio_1",
        "prio_2",
        "prio_3",
        "prio_note",
        "wave_plan",
        "wave_note",
        "threats",
        "mid_game",
        "source",
    ];
    let mut out = json!({
        "champion": plan.champion,
        "role": plan.role,
        "opponent": plan.opponent,
    });
    for (name, value) in names.iter().zip(&plan.fields) {
        out[*name] = json!(value);
    }
    let mut inherited = plan.inherited.clone();
    inherited.sort_unstable();
    out["inherited"] = json!(inherited);
    out
}

fn indices(input: &Value) -> Vec<Expected> {
    input["indices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| Expected {
            metric: entry["metric"].as_str().unwrap().to_owned().into(),
            label: entry["label"].as_str().unwrap().to_owned().into(),
            value: entry["value"].as_f64().unwrap(),
            n_me: entry["n_me"].as_i64().unwrap(),
            n_them: entry["n_them"].as_i64().unwrap(),
        })
        .collect()
}

fn run(case: &Case, sources: &[Case], styles: &[Value]) -> Value {
    let input = &case.input;
    match input["op"].as_str().unwrap() {
        "runes" => {
            let styles = if input["name"] == "arbres" {
                styles
            } else {
                &[]
            };
            json!(runes_payload(styles))
        }
        "normalize" => json!(normalize_page(
            styles,
            input["primary"].as_i64().unwrap(),
            input["sub"].as_i64().unwrap(),
            &ints(&input["perks"]),
            &ints(&input["shards"]),
        )),
        "validate" => {
            let page: RunePage = serde_json::from_value(input["page"].clone()).unwrap();
            match validate_page(styles, &page) {
                Ok(()) => json!({"ok": true}),
                Err(refusal) => json!({"refusal": refusal.message}),
            }
        }
        "loadout" => {
            let snapshot = snapshot_of(input, sources);
            let champion_id = u32::try_from(input["champion_id"].as_u64().unwrap()).unwrap();
            let general = page(&input["general"]);
            let duel = page(&input["duel"]);
            // La sonde ne sert un duel que si l'instantané nomme un vis-à-vis.
            let duel = duel.filter(|_| snapshot.versus.is_some());
            json!({
                "plan": plan(&snapshot, champion_id, styles, general.as_ref(), duel.as_ref()),
                "pages": pages(&snapshot, champion_id, styles, general.as_ref(), duel.as_ref()),
            })
        }
        "resolve" => sheet(
            resolve(
                &rows(input),
                input["champion"].as_i64().unwrap(),
                lane(input),
                opponent(input),
            )
            .as_ref(),
        ),
        "sheet" => {
            let champion = input["champion"].as_i64().unwrap();
            let resolved = resolve(&rows(input), champion, lane(input), opponent(input));
            let names: HashMap<i64, String> = input["names"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(id, name)| (id.parse().unwrap(), name.as_str().unwrap().to_owned()))
                .collect();
            let summary = page(&input["duel"]).and_then(|page| duel::read(Some(&page)));
            json!(plan_view(
                resolved.as_ref(),
                &indices(input),
                &names,
                Some(champion),
                opponent(input),
                summary.as_ref(),
            ))
        }
        other => panic!("opération inconnue : {other}"),
    }
}

#[test]
fn la_colonne_loadout_est_celle_du_client_python() {
    let sources = cases("snapshot");
    let all = cases("client_loadout");
    assert!(all.len() > 250, "{} cas", all.len());
    let styles = styles();
    let mut ecarts = Vec::new();
    for case in &all {
        let actual = run(case, &sources, &styles);
        if let Err(message) = check_output(case, &actual) {
            ecarts.push(format!("{} : {message}", case.file.display()));
        }
    }
    assert!(
        ecarts.is_empty(),
        "{} écart(s) de parité :\n{}",
        ecarts.len(),
        ecarts[..ecarts.len().min(20)].join("\n")
    );
}
