//! Parité de la file, de la partie trouvée et de l'écran « En partie » (SPEC-67 tâche 364) : sonde
//! `client_ingame`, écrite par `scripts/parity/client_ingame.py`. La partie, l'analyse, les objets, les
//! champions et la forme des joueurs sont ceux de l'entrée du cas ; les réponses du client sont données
//! par chemin.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use ls_app::views::Champions;
use ls_app::views::ingame::{ItemInfo, Items, en_partie_view};
use ls_app::views::queue::{QueueReads, file_state, found_state};
use ls_draft::final_analysis::FinalAnalysis;
use ls_live::{InGame, ScoutReport};
use ls_parity::{Case, cases, check_output};
use serde_json::{Value, json};

const PHASE: &str = "/lol-gameflow/v1/gameflow-phase";
const LOBBY: &str = "/lol-lobby/v2/lobby";
const SEARCH_STATE: &str = "/lol-lobby/v2/lobby/matchmaking/search-state";
const MATCHMAKING: &str = "/lol-matchmaking/v1/search";
const QUEUES: &str = "/lol-game-queues/v1/queues";
const READY_CHECK: &str = "/lol-matchmaking/v1/ready-check";

/// Les objets du cas : `{id: {name, base, parts}}`.
fn items(input: &Value) -> Items {
    input["items"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(id, item)| {
            let info = ItemInfo {
                name: item["name"].as_str().unwrap().to_owned(),
                base: item["base"].as_i64().unwrap(),
                parts: item["parts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|part| part.as_i64().unwrap())
                    .collect(),
            };
            (id.parse().unwrap(), info)
        })
        .collect()
}

fn ingame(input: &Value) -> Value {
    let game: Option<InGame> = serde_json::from_value(input["ingame"].clone()).unwrap();
    let analysis: Option<FinalAnalysis> =
        serde_json::from_value(input["analysis"].clone()).unwrap();
    let players: Option<ScoutReport> = serde_json::from_value(input["players"].clone()).unwrap();
    let champions = input["champions"].as_array().map(|rows| {
        Champions::new(rows.iter().map(|row| {
            (
                row[0].as_i64().unwrap(),
                row[1].as_str().unwrap().to_owned(),
                row[2].as_str().unwrap().to_owned(),
            )
        }))
    });
    json!(en_partie_view(
        game.as_ref(),
        analysis.as_ref(),
        Some(&items(input)),
        champions.as_ref(),
        players.as_ref(),
    ))
}

fn file(input: &Value) -> Value {
    let replies: &Value = &input["replies"];
    let read = |path: &str| replies.get(path);
    json!(file_state(&QueueReads {
        phase: read(PHASE).and_then(Value::as_str),
        lobby: read(LOBBY),
        search_state: read(SEARCH_STATE),
        matchmaking: read(MATCHMAKING),
        queues: read(QUEUES),
        auto_accept: input["auto_accept"].as_bool().unwrap(),
    }))
}

fn found(input: &Value) -> Value {
    let replies = &input["replies"];
    let phase = replies.get(PHASE).and_then(Value::as_str);
    // Comme la commande : le ready-check n'est lu qu'en `ReadyCheck`.
    json!(found_state(
        phase,
        replies.get(READY_CHECK),
        input["auto_accept"].as_bool().unwrap(),
    ))
}

fn run(case: &Case) -> Value {
    match case.input["op"].as_str().unwrap() {
        "ingame" => ingame(&case.input),
        "file" => file(&case.input),
        "found" => found(&case.input),
        other => panic!("opération inconnue : {other}"),
    }
}

#[test]
fn la_file_et_l_ecran_en_partie_sont_ceux_du_client_python() {
    let all = cases("client_ingame");
    assert!(all.len() >= 30, "{} cas", all.len());
    let mut by_op: BTreeMap<String, usize> = BTreeMap::new();
    let mut ecarts = Vec::new();
    for case in &all {
        *by_op
            .entry(case.input["op"].as_str().unwrap().to_owned())
            .or_default() += 1;
        if let Err(message) = check_output(case, &run(case)) {
            ecarts.push(format!("{} : {message}", case.file.display()));
        }
    }
    assert_eq!(by_op.len(), 3, "{by_op:?}");
    assert!(
        ecarts.is_empty(),
        "{} écart(s) de parité :\n{}",
        ecarts.len(),
        ecarts[..ecarts.len().min(20)].join("\n")
    );
}
