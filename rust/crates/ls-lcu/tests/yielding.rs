//! `Yielding` rend la main tant que la draft est en cours.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ls_lcu::{Lcu, Method, ReplayLcu, Reply, Yielding};
use serde_json::json;

const RECORD: &str = concat!(
    r#"{"v":1,"start_ms":0}"#,
    "\n",
    r#"{"t":0,"get":"/lol-gameflow/v1/gameflow-phase","status":200,"body":"Lobby"}"#,
    "\n",
    r#"{"t":0,"get":"live:allgamedata","status":200,"body":{"gameData":{}}}"#,
);

#[tokio::test]
async fn les_requetes_sont_abandonnees_tant_que_la_draft_a_commence() {
    let drafting = Arc::new(AtomicBool::new(true));
    let flag = Arc::clone(&drafting);
    let lcu = Yielding::new(ReplayLcu::from_jsonl(RECORD).unwrap(), move || {
        flag.load(Ordering::SeqCst)
    });

    let reply = lcu.get("/lol-gameflow/v1/gameflow-phase").await;
    assert_eq!(reply, Reply::Yielded);
    assert!(reply.unanswered());
    assert_eq!(lcu.gameflow_phase().await, None);
    assert!(
        lcu.live().await.is_some(),
        "la Live Client API n'est pas concernée"
    );

    // Une écriture est abandonnée sans être envoyée : l'enregistrement ne la voit pas.
    assert_eq!(
        lcu.request(Method::Post, "/x", Some(&json!({}))).await,
        Reply::Yielded
    );

    drafting.store(false, Ordering::SeqCst);
    assert_eq!(lcu.gameflow_phase().await.as_deref(), Some("Lobby"));
}
