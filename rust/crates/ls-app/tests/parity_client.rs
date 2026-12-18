//! Parité des écrans Profil, Historique, Collection et Social (SPEC-68 tâche 373 a) : sonde `client_lol`,
//! écrite par `scripts/parity/client_lol.py`. Chaque écran lit ce que lit son pendant de `src/client/`
//! (`read_profile`, `read_history`, `read_game`, `read_collection`, `read_social`) sur les réponses du
//! client que le cas décrit, servies par un enregistrement ; sa vue doit être égale, ou « indisponible »
//! quand le Python l'est. Le client est ouvert : le cas « client fermé » est un test de `ls-app`.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use ls_app::views::Champions;
use ls_app::{collection_screen, game_screen, history_screen, profile_screen, social_screen};
use ls_lcu::ReplayLcu;
use ls_parity::{cases, check_output};
use serde_json::{Value, json, to_value};

/// Le client du cas : une réponse par chemin, rien pour les autres (404).
fn client(input: &Value) -> ReplayLcu {
    let mut lines = vec![json!({"v": 1, "start_ms": 0}).to_string()];
    for (path, body) in input["replies"].as_object().unwrap() {
        lines.push(json!({"t": 0, "get": path, "status": 200, "body": body}).to_string());
    }
    ReplayLcu::from_jsonl(&lines.join("\n")).unwrap()
}

/// Les champions connus du cas, `[clé, id Data Dragon, nom]`.
fn champions(input: &Value) -> Champions {
    Champions::new(input["champions"].as_array().unwrap().iter().map(|row| {
        (
            row[0].as_i64().unwrap(),
            row[1].as_str().unwrap().to_owned(),
            row[2].as_str().unwrap().to_owned(),
        )
    }))
}

async fn view(input: &Value) -> Value {
    let lcu = client(input);
    let champions = champions(input);
    let captured: BTreeSet<i64> = input["captured"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_i64().unwrap())
        .collect();
    let now_s = input["now_s"].as_i64().unwrap();
    let id = input["game_id"].as_i64().unwrap();
    let (view, role) = (input["view"].as_str(), input["role"].as_str());
    let screen = match input["op"].as_str().unwrap() {
        "profile" => to_value(profile_screen(&lcu, true).await),
        "history" => to_value(history_screen(&lcu, true, &captured, &champions, now_s).await),
        "game" => to_value(game_screen(&lcu, true, id, &captured, &champions, now_s).await),
        "collection" => to_value(collection_screen(&lcu, true, view, role, &champions).await),
        "social" => to_value(social_screen(&lcu, true, &champions).await),
        other => panic!("op inconnue : {other}"),
    };
    screen.unwrap()
}

#[tokio::test]
async fn les_ecrans_rendent_ce_que_rend_le_client_python() {
    let all = cases("client_lol");
    let mut gaps = Vec::new();
    for case in &all {
        let actual = view(&case.input).await;
        if let Err(gap) = check_output(case, &actual) {
            gaps.push(format!(
                "{} {} ({}) : {gap}",
                case.input["op"].as_str().unwrap(),
                case.input["label"].as_str().unwrap(),
                case.file.display()
            ));
        }
    }
    assert!(all.len() >= 50, "les cas : {}", all.len());
    assert!(
        gaps.is_empty(),
        "{} écart(s) de parité :\n{}",
        gaps.len(),
        gaps.join("\n")
    );
}
