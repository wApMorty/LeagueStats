//! `ReplayLcu` : un enregistrement servi comme un client `LoL`.

#![allow(clippy::unwrap_used)]

use std::io::Write as _;

use ls_lcu::{Lcu, LcuError, Method, ReplayLcu, Reply, Write};
use serde_json::json;

const PHASE: &str = "/lol-gameflow/v1/gameflow-phase";
const SESSION: &str = "/lol-champ-select/v1/session";

fn record() -> String {
    [
        r#"{"v":1,"start_ms":1700000000000}"#,
        r#"{"t":0,"get":"/lol-gameflow/v1/gameflow-phase","status":null,"body":null}"#,
        r#"{"t":1000,"get":"/lol-gameflow/v1/gameflow-phase","status":200,"body":"Lobby"}"#,
        r#"{"t":3000,"get":"/lol-gameflow/v1/gameflow-phase","status":200,"body":"ChampSelect"}"#,
        r#"{"t":3000,"ws":"/lol-gameflow/v1/gameflow-phase","type":"Update","data":"ChampSelect"}"#,
        r#"{"t":3000,"get":"/lol-champ-select/v1/session","status":200,"body":{"localPlayerCellId":0}}"#,
        r#"{"t":4000,"get":"/lol-champ-select/v1/session","status":429,"body":null}"#,
        r#"{"t":5000,"get":"/lol-champ-select/v1/session","status":404,"body":null}"#,
        r#"{"t":6000,"get":"/lol-ranked/v1/current-ranked-stats","status":204,"body":null}"#,
        r#"{"t":7000,"get":"live:allgamedata","status":200,"body":{"gameData":{"gameTime":1.5}}}"#,
        r#"{"t":8000,"get":"onetricks:Ahri:middle:","status":200,"body":{"page":"generale"}}"#,
        r#"{"t":8000,"get":"onetricks:Ahri:middle:Zed","status":200,"body":{"page":"duel"}}"#,
        r#"{"t":8000,"get":"onetricks:Ahri:middle:Vex","status":null,"body":null}"#,
    ]
    .join("\n")
}

#[tokio::test]
async fn la_reponse_suit_l_instant() {
    let lcu = ReplayLcu::from_jsonl(&record()).unwrap();
    assert_eq!(lcu.start_ms(), 1_700_000_000_000);
    assert_eq!(lcu.end_ms(), 8000);

    // Pas de réponse (status nul), puis 404 pour un chemin jamais lu.
    lcu.set_now(0);
    assert_eq!(lcu.get(PHASE).await, Reply::Unreachable);
    assert_eq!(lcu.get(SESSION).await, Reply::Status(404));
    lcu.set_now(999);
    assert_eq!(lcu.gameflow_phase().await, None);

    // La réponse change, une seule ligne par changement : elle tient jusqu'à la suivante.
    lcu.set_now(1000);
    assert_eq!(lcu.gameflow_phase().await.as_deref(), Some("Lobby"));
    lcu.set_now(2999);
    assert_eq!(lcu.gameflow_phase().await.as_deref(), Some("Lobby"));
    lcu.set_now(3000);
    assert_eq!(lcu.gameflow_phase().await.as_deref(), Some("ChampSelect"));
    assert_eq!(
        lcu.champ_select_session().await,
        Reply::Ok(json!({"localPlayerCellId": 0}))
    );

    lcu.set_now(4500);
    assert!(lcu.champ_select_session().await.throttled());
    lcu.set_now(5000);
    assert_eq!(lcu.champ_select_session().await, Reply::Status(404));
    assert_eq!(lcu.now(), 5000);
}

#[tokio::test]
async fn un_2xx_sans_corps_et_la_barre_oblique_de_tete() {
    let lcu = ReplayLcu::from_jsonl(&record()).unwrap();
    lcu.set_now(6000);
    assert_eq!(lcu.ranked_stats().await, Reply::Ok(json!({})));
    assert_eq!(
        lcu.get("lol-ranked/v1/current-ranked-stats").await,
        Reply::Ok(json!({}))
    );
}

#[tokio::test]
async fn la_live_client_api_et_les_pages_onetricks() {
    let lcu = ReplayLcu::from_jsonl(&record()).unwrap();
    lcu.set_now(6999);
    assert_eq!(lcu.live().await, None);
    lcu.set_now(7000);
    assert_eq!(
        lcu.live().await,
        Some(json!({"gameData": {"gameTime": 1.5}}))
    );

    // Les pages OneTricks ne dépendent pas de l'instant.
    lcu.set_now(0);
    assert_eq!(
        lcu.onetricks_page("Ahri", "middle", None),
        Some(json!({"page": "generale"}))
    );
    assert_eq!(
        lcu.onetricks_page("Ahri", "middle", Some("Zed")),
        Some(json!({"page": "duel"}))
    );
    assert_eq!(
        lcu.onetricks_page("Ahri", "middle", Some("Vex")),
        None,
        "page absente"
    );
    assert_eq!(lcu.onetricks_page("Ahri", "middle", Some("Inconnu")), None);
}

#[tokio::test]
async fn les_ecritures_sont_journalisees_et_reussissent() {
    let lcu = ReplayLcu::from_jsonl(&record()).unwrap();
    lcu.set_now(3000);
    let body = json!({"championId": 103, "completed": false, "type": "pick"});
    let path = "/lol-champ-select/v1/session/actions/0";
    assert_eq!(
        lcu.request(Method::Patch, path, Some(&body)).await,
        Reply::Ok(json!({}))
    );
    lcu.set_now(3500);
    lcu.request(Method::Post, "/lol-matchmaking/v1/ready-check/accept", None)
        .await;
    assert_eq!(
        lcu.writes(),
        vec![
            Write {
                t: 3000,
                method: Method::Patch,
                path: path.to_string(),
                body: Some(body)
            },
            Write {
                t: 3500,
                method: Method::Post,
                path: "/lol-matchmaking/v1/ready-check/accept".to_string(),
                body: None,
            },
        ]
    );
}

#[tokio::test]
async fn fail_force_la_reponse_d_un_chemin() {
    let lcu = ReplayLcu::from_jsonl(&record()).unwrap();
    lcu.set_now(3000);
    lcu.fail(SESSION, Reply::Status(500));
    assert_eq!(lcu.champ_select_session().await, Reply::Status(500));
    lcu.fail("/lol-champ-select/v1/session/actions/0", Reply::Unreachable);
    assert_eq!(
        lcu.request(
            Method::Patch,
            "/lol-champ-select/v1/session/actions/0",
            None
        )
        .await,
        Reply::Unreachable
    );
    assert_eq!(
        lcu.writes().len(),
        1,
        "l'écriture refusée est quand même journalisée"
    );
    lcu.fail("live:allgamedata", Reply::Unreachable);
    assert_eq!(lcu.live().await, None);
}

#[tokio::test]
async fn lecture_d_un_fichier_en_clair_et_en_gzip() {
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("partie.jsonl");
    std::fs::write(&plain, record()).unwrap();
    let gz = dir.path().join("partie.jsonl.gz");
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(record().as_bytes()).unwrap();
    std::fs::write(&gz, encoder.finish().unwrap()).unwrap();

    for path in [plain, gz] {
        let lcu = ReplayLcu::load(&path).unwrap();
        lcu.set_now(3000);
        assert_eq!(
            lcu.gameflow_phase().await.as_deref(),
            Some("ChampSelect"),
            "{path:?}"
        );
    }
}

#[test]
fn un_enregistrement_mal_forme_nomme_la_ligne() {
    let cas = [
        ("", "fichier vide"),
        (r#"{"v":2,"start_ms":0}"#, "ligne 1"),
        (r#"{"v":1}"#, "start_ms"),
        ("{\"v\":1,\"start_ms\":0}\n{pas du json", "ligne 2"),
        (
            "{\"v\":1,\"start_ms\":0}\n{\"get\":\"/x\",\"status\":200}",
            "\"t\"",
        ),
        (
            "{\"v\":1,\"start_ms\":0}\n{\"t\":1,\"get\":\"/x\",\"status\":\"ok\"}",
            "status",
        ),
    ];
    for (text, attendu) in cas {
        let Err(LcuError::Replay { reason, .. }) = ReplayLcu::from_jsonl(text) else {
            panic!("{text:?} aurait dû être refusé");
        };
        assert!(reason.contains(attendu), "{reason:?} sans {attendu:?}");
    }
    let absent = ReplayLcu::load(std::path::Path::new("n_existe_pas.jsonl"));
    assert!(matches!(absent, Err(LcuError::Replay { .. })));
}
