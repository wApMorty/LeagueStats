//! Parité du loadout (SPEC-65 §4.5, tâche 347) : sondes `loadout_build` et `loadout_target`, écrites par
//! `scripts/parity/dump.py`. Les pages sont les `tests/fixtures/onetricks_*.json`, modifiées comme
//! dans le dump ; les sessions de `loadout_target` sont lues par `parse_session` sur les distributions
//! de postes du référentiel de `parity.db`.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};
use ls_domain::config::draft::{LOADOUT_ITEM_SETS, LOADOUT_RUNE_PAGES};
use ls_domain::{ChampionId, Role};
use ls_draft::loadout::build::{Build, build_for, option_name, rank_builds, rune_pages, trim};
use ls_draft::loadout::target::{Applied, Target, should_write};
use ls_draft::parse::parse_session;
use ls_model::MatchupMatrix;
use ls_parity::{Case, cases, check_output};
use serde_json::{Value, json};

/// Racine du dépôt, depuis le `CARGO_MANIFEST_DIR` de ce crate.
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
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

/// La fixture `name`, modifiée par `edits`, telle que le dump la lit avant `_trim`.
fn raw_page(spec: &Value) -> Value {
    let path = root()
        .join("tests")
        .join("fixtures")
        .join(format!("{}.json", spec["fixture"].as_str().unwrap()));
    let mut page: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    apply_edits(&mut page, &spec["edits"]);
    page
}

/// Page de `get_page` : réduite par `trim` quand elle est brute, sinon telle quelle.
fn page(spec: &Value) -> Value {
    let raw = raw_page(spec);
    trim(&raw).unwrap_or(raw)
}

fn json_of<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap()
}

#[test]
fn loadout_build_sonde() {
    check("loadout_build", |case| {
        let input = &case.input;
        let general = page(&input["general"]);
        let duel = (!input["duel"].is_null()).then(|| page(&input["duel"]));
        let duel = duel.as_ref();
        let plain = ls_draft::loadout::build::pick_build(&general);
        let mut names: Vec<Value> = Vec::new();
        let (mut pair, mut runes, mut runes_five) = (Value::Null, Value::Null, Value::Null);
        if let Some((build, subs)) = plain.clone().and(build_for(&general, duel)) {
            pair = json!([json_of(&build), json_of(&subs)]);
            let name =
                |category: &str, option: &[i64]| json!(option_name(&general, category, option));
            for sub in &subs {
                names.push(json!([
                    name(&sub.category, &sub.old),
                    name(&sub.category, &sub.new)
                ]));
            }
            let perks = &build.perks;
            let tail = perks.len().saturating_sub(2);
            let items: Vec<i64> = build.item_blocks[0]
                .1
                .iter()
                .chain(&build.boots)
                .copied()
                .collect();
            let order = build
                .skills
                .as_ref()
                .map_or_else(|| vec![0, 2, 1], |skills| skills.0.clone());
            names.extend([
                name("Sorts", &build.spells),
                name("Keystone", &perks[..1.min(perks.len())]),
                name("Rune 1", perks.get(1..2).unwrap_or(&[])),
                name("Secondaire", &perks[tail..]),
                name("Objets", &items),
                name("Compétences", &order),
                name("Compétences", &[4]),
            ]);
            runes = json_of(&rune_pages(&general, &build, duel, LOADOUT_RUNE_PAGES));
            runes_five = json_of(&rune_pages(&general, &build, duel, 5));
        }
        let trimmed = if input["with_trim"].as_bool().unwrap() {
            trim(&raw_page(&input["general"])).unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        json!({
            "build": plain.as_ref().map_or(Value::Null, json_of),
            "pair": pair,
            "ranked": json_of(&rank_builds(&general, duel, LOADOUT_ITEM_SETS)),
            "ranked_one": json_of(&rank_builds(&general, duel, 1)),
            "ranked_five": json_of(&rank_builds(&general, duel, 5)),
            "runes": runes,
            "runes_five": runes_five,
            "names": names,
            "trim": trimmed,
        })
    });
}

/// Distributions de postes du référentiel de `parity.db`, importé dans une base en mémoire.
async fn distributions() -> BTreeMap<ChampionId, BTreeMap<Role, f64>> {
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
    MatchupMatrix::load(&dst)
        .await
        .unwrap()
        .lane_distributions()
}

fn champion(value: &Value) -> ChampionId {
    ChampionId(u32::try_from(value.as_u64().unwrap()).unwrap())
}

fn lane(value: &Value) -> Option<Role> {
    value.as_str().map(|text| text.parse().unwrap())
}

#[tokio::test]
async fn loadout_target_sonde() {
    let distributions = distributions().await;
    check("loadout_target", |case| {
        let library: BTreeMap<(ChampionId, Option<Role>, Option<ChampionId>), Value> =
            case.input["pages"]
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| {
                    let key = (
                        champion(&entry[0]),
                        lane(&entry[1]),
                        (!entry[2].is_null()).then(|| champion(&entry[2])),
                    );
                    (key, page(&json!({"fixture": entry[3], "edits": []})))
                })
                .collect();
        let mut last: Option<Target> = None;
        let mut applied: Option<Applied> = None;
        let mut results = Vec::new();
        for step in case.input["steps"].as_array().unwrap() {
            let mut forced: BTreeMap<ChampionId, Role> = step["forced_roles"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(id, role)| (ChampionId(id.parse().unwrap()), lane(role).unwrap()))
                .collect();
            let state = parse_session(&step["session"], &mut forced, &distributions).state;
            let target = Target::next(
                &step["session"],
                &state,
                lane(&step["fallback_lane"]),
                last.as_ref(),
            );
            let mut written: Option<Build> = None;
            if let Some(target) = target {
                last = Some(target);
                // `LoadoutImporter._import` : page générale, puis duel, puis la garde d'écriture.
                let general = library.get(&(target.champion, target.lane, None));
                let duel = target
                    .opponent
                    .and_then(|o| library.get(&(target.champion, target.lane, Some(o))));
                if let Some((build, _)) = general.and_then(|general| build_for(general, duel)) {
                    let wanted = Applied {
                        champion: target.champion,
                        lane: target.lane,
                        build,
                    };
                    if should_write(&wanted, applied.as_ref()) {
                        written = Some(wanted.build.clone());
                        applied = Some(wanted);
                    }
                }
            }
            results.push(json!({
                "target": target.map(|t| json!([
                    t.champion.0,
                    t.lane.map(Role::as_str),
                    t.opponent.map(|o| o.0),
                ])),
                "written": written.as_ref().map(json_of),
            }));
        }
        Value::Array(results)
    });
}
