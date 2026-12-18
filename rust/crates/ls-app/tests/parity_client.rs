//! Parité des écrans Profil, Historique, Collection, Social et Lobby (SPEC-68 tâches 373 a et 373 b) : sonde
//! `client_lol`, écrite par `scripts/parity/client_lol.py`. Chaque écran lit ce que lit son pendant de `src/client/`
//! (`read_profile`, `read_history`, `read_game`, `read_collection`, `read_social`) sur les réponses du
//! client que le cas décrit, servies par un enregistrement ; sa vue doit être égale, ou « indisponible »
//! quand le Python l'est. Le client est ouvert : le cas « client fermé » est un test de `ls-app`. Les cas
//! du lobby rejouent aussi ses trois écritures : la réponse de la route et les écritures reçues par le
//! client (méthode, chemin, corps) sont comparées.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use ls_app::views::Champions;
use ls_app::{
    collection_screen, create_lobby, game_screen, history_screen, leave_lobby, lobby_screen,
    profile_screen, set_lobby_positions, social_screen,
};
use ls_domain::view::Refusal;
use ls_lcu::{ReplayLcu, Reply};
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

/// La réponse de la route d'écriture : `{"ok": true}`, ou le message du refus (`{"detail": …}`).
fn answer(result: Result<(), Refusal>) -> Value {
    match result {
        Ok(()) => json!({"ok": true}),
        Err(refusal) => json!({"detail": refusal.message}),
    }
}

/// Un cas du lobby : la vue, ou la réponse d'une écriture et les écritures reçues par le client.
async fn lobby(input: &Value) -> Value {
    let lcu = client(input);
    let op = input["op"].as_str().unwrap();
    let text = |key: &str| input[key].as_str().unwrap_or_default().to_owned();
    // Le client qui refuse l'écriture répond 500 sur son chemin (jamais lu en même temps).
    let refuse = |path: &str| {
        if !input["accepts"].as_bool().unwrap() {
            lcu.fail(path, Reply::Status(500));
        }
    };
    let result = match op {
        "lobby" => return to_value(lobby_screen(&lcu, true).await).unwrap(),
        "lobby_create" => {
            refuse("/lol-lobby/v2/lobby");
            create_lobby(&lcu, input["queue_id"].as_i64().unwrap()).await
        }
        "lobby_leave" => {
            refuse("/lol-lobby/v2/lobby");
            leave_lobby(&lcu).await
        }
        "lobby_positions" => {
            refuse("/lol-lobby/v2/lobby/members/localMember/position-preferences");
            set_lobby_positions(&lcu, &text("first"), &text("second")).await
        }
        other => panic!("op inconnue : {other}"),
    };
    let writes: Vec<Value> = lcu
        .writes()
        .into_iter()
        .map(|write| json!([write.method.as_str(), write.path, write.body]))
        .collect();
    json!({"result": answer(result), "writes": writes})
}

async fn view(input: &Value) -> Value {
    if input["op"].as_str().unwrap().starts_with("lobby") {
        return lobby(input).await;
    }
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
    assert!(all.len() >= 140, "les cas : {}", all.len());
    assert!(
        gaps.is_empty(),
        "{} écart(s) de parité :\n{}",
        gaps.len(),
        gaps.join("\n")
    );
}
