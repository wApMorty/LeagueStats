//! Parité des indices par poste (SPEC-64 §4.6, tâche 336) : sonde `lane_indices`, écrite par
//! `scripts/parity/dump.py` depuis `crawl_parity.db`, importé ici dans un `CrawlDb` en mémoire.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::str::FromStr;

use ls_db::CrawlDb;
use ls_db::legacy::import_crawl;
use ls_db::repo::crawl::read_games;
use ls_domain::Role;
use ls_model::lane_indices::{LaneIndices, compute, expected, lane_rows};
use ls_model::raw::{Game, Timeline};
use ls_model::winprob::crawl::unpack;
use ls_parity::{cases, check_output};
use serde_json::{Map, Value, json};

/// `crawl_parity.db` du dépôt, depuis le `CARGO_MANIFEST_DIR` de ce crate.
fn crawl_parity() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("parity")
        .join("crawl_parity.db")
}

/// `lane_rows` en `{poste: [bleu, rouge, {métrique: écart}]}`, comme la sonde.
fn rows_json(game: &Game, timeline: Option<&Timeline>) -> Value {
    let mut out = Map::new();
    for (lane, row) in lane_rows(game, timeline) {
        out.insert(
            lane.as_str().to_owned(),
            json!([
                row.blue,
                row.red,
                {"cs_5": row.diffs[0], "kills_6": row.diffs[1], "xp_3": row.diffs[2]}
            ]),
        );
    }
    Value::Object(out)
}

#[tokio::test]
async fn parite_lane_indices() {
    let db = CrawlDb::open_in_memory().await.unwrap();
    import_crawl(&crawl_parity(), &db).await.unwrap();
    let computed = compute(&db).await.unwrap();

    // Les parties du crawl, par identifiant.
    let mut by_id = BTreeMap::new();
    let mut after = None;
    loop {
        let batch = read_games(&db, after).await.unwrap();
        let Some(last) = batch.last() else { break };
        after = Some((last.created_ms, last.game_id));
        for game in batch {
            by_id.insert(game.game_id, game.json);
        }
    }

    let all = cases("lane_indices");
    assert!(all.len() >= 60, "{} cas", all.len());
    for case in &all {
        let input = &case.input;
        let actual = match input["part"].as_str().unwrap() {
            "compute" => serde_json::to_value(&computed).unwrap(),
            "lane_rows" => {
                let json = &by_id[&input["game_id"].as_i64().unwrap()];
                let packed = unpack(json).unwrap();
                rows_json(&packed.game, packed.timeline.as_ref())
            }
            "lane_rows_inline" => {
                let game: Game = serde_json::from_value(input["game"].clone()).unwrap();
                let timeline: Option<Timeline> =
                    serde_json::from_value(input["timeline"].clone()).unwrap();
                rows_json(&game, timeline.as_ref())
            }
            "expected" => {
                let role = Role::from_str(input["role"].as_str().unwrap()).unwrap();
                let indices: LaneIndices = if input["indices"].is_null() {
                    computed.clone()
                } else {
                    serde_json::from_value(input["indices"].clone()).unwrap()
                };
                let out = expected(
                    &indices,
                    role,
                    input["champion"].as_i64().unwrap(),
                    input["opponent"].as_i64().unwrap(),
                );
                serde_json::to_value(out).unwrap()
            }
            part => panic!("partie inconnue : {part}"),
        };
        if let Err(message) = check_output(case, &actual) {
            panic!("{} : {message}", case.file.display());
        }
    }
}
