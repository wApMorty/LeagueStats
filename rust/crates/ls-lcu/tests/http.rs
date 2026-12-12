//! `LcuClient` contre un serveur HTTP local (jamais le vrai client `LoL`).

#![allow(clippy::unwrap_used)]

mod common;

use std::time::Duration;

use common::{AUTH_HEADER, PASSWORD, Resp, serve};
use ls_lcu::{Lcu, LcuClient, Method, Reply};
use serde_json::json;

fn client(url: &str) -> LcuClient {
    LcuClient::with_base_url(url, PASSWORD).unwrap()
}

#[tokio::test]
async fn un_200_rend_son_corps_avec_l_authentification_basique() {
    let server = serve(|_| Resp::new(200, r#"{"phase":"Lobby"}"#)).await;
    let reply = client(&server.url()).gameflow_session().await;
    assert_eq!(reply, Reply::Ok(json!({"phase": "Lobby"})));
    let seen = server.requests();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[0].path, "/lol-gameflow/v1/session");
    assert_eq!(seen[0].authorization.as_deref(), Some(AUTH_HEADER));
}

#[tokio::test]
async fn un_204_sans_corps_rend_un_objet_vide() {
    let server = serve(|_| Resp::new(204, "")).await;
    let reply = client(&server.url())
        .request(Method::Post, "/x", None)
        .await;
    assert_eq!(reply, Reply::Ok(json!({})));
}

#[tokio::test]
async fn un_json_illisible_en_2xx_rend_un_objet_vide() {
    let server = serve(|_| Resp::new(200, r#"{"phase": "Lob"#)).await;
    let reply = client(&server.url()).gameflow_session().await;
    assert_eq!(reply, Reply::Ok(json!({})));
}

#[tokio::test]
async fn les_statuts_hors_2xx_sont_rendus_tels_quels() {
    for status in [404, 429, 500] {
        let server = serve(move |_| Resp::new(status, r#"{"x":1}"#)).await;
        let reply = client(&server.url()).ranked_stats().await;
        assert_eq!(reply, Reply::Status(status));
        assert_eq!(reply.clone().value(), None);
        assert_eq!(reply.throttled(), status == 429);
        assert!(!reply.unanswered());
    }
}

#[tokio::test]
async fn une_reponse_tronquee_est_sans_reponse() {
    let server = serve(|_| {
        let mut resp = Resp::new(200, r#"{"phase":"#);
        resp.declared_len = Some(100);
        resp
    })
    .await;
    let reply = client(&server.url()).gameflow_session().await;
    assert_eq!(reply, Reply::Unreachable);
}

#[tokio::test]
async fn un_delai_depasse_est_sans_reponse() {
    let server = serve(|_| {
        let mut resp = Resp::new(200, "{}");
        resp.delay = Duration::from_secs(5);
        resp
    })
    .await;
    let lcu = client(&server.url()).with_timeout(Duration::from_millis(200));
    let reply = lcu.gameflow_session().await;
    assert_eq!(reply, Reply::Unreachable);
    assert!(reply.unanswered());
}

#[tokio::test]
async fn un_port_ferme_est_sans_reponse() {
    let server = serve(|_| Resp::new(200, "{}")).await;
    let url = server.url();
    drop(server);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(client(&url).gameflow_session().await, Reply::Unreachable);
}

#[tokio::test]
async fn une_ecriture_envoie_son_corps_json() {
    let server = serve(|_| Resp::new(204, "")).await;
    let body = json!({"championId": 266, "completed": false, "type": "pick"});
    let reply = client(&server.url())
        .request(
            Method::Patch,
            "/lol-champ-select/v1/session/actions/3",
            Some(&body),
        )
        .await;
    assert!(matches!(reply, Reply::Ok(_)));
    let seen = server.requests();
    assert_eq!(seen[0].method, "PATCH");
    assert_eq!(seen[0].content_type.as_deref(), Some("application/json"));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&seen[0].body).unwrap(),
        body
    );
}

#[tokio::test]
async fn le_survol_de_bout_en_bout() {
    let server = serve(|seen| match (seen.method.as_str(), seen.path.as_str()) {
        ("GET", "/lol-gameflow/v1/session") => Resp::new(200, r#"{"phase":"ChampSelect"}"#),
        ("GET", "/lol-champions/v1/owned-champions-minimal") => {
            Resp::new(200, r#"[{"id":266,"name":"Aatrox"}]"#)
        }
        ("GET", "/lol-champ-select/v1/session") => Resp::new(
            200,
            r#"{"localPlayerCellId":0,"actions":[[{"id":0,"actorCellId":0,"type":"pick","completed":false}]]}"#,
        ),
        ("PATCH", _) => Resp::new(204, ""),
        _ => Resp::new(404, ""),
    })
    .await;
    assert!(client(&server.url()).hover_champion("Aatrox", "pick").await);
    let patch = server
        .requests()
        .into_iter()
        .find(|s| s.method == "PATCH")
        .unwrap();
    assert_eq!(patch.path, "/lol-champ-select/v1/session/actions/0");
}

#[tokio::test]
async fn la_live_client_api_se_lit_sans_authentification() {
    let server = serve(|seen| {
        if seen.path == "/liveclientdata/allgamedata" {
            Resp::new(200, r#"{"gameData":{"gameTime":12.5}}"#)
        } else {
            Resp::new(404, "")
        }
    })
    .await;
    let live = client(&server.url()).live().await;
    assert_eq!(live, Some(json!({"gameData": {"gameTime": 12.5}})));
}

#[tokio::test]
async fn la_live_client_api_absente_ou_illisible_rend_none() {
    let absent = serve(|_| Resp::new(404, "")).await;
    assert_eq!(client(&absent.url()).live().await, None);
    let illisible = serve(|_| Resp::new(200, "pas du json")).await;
    assert_eq!(client(&illisible.url()).live().await, None);
}

#[test]
fn le_mot_de_passe_n_apparait_pas_dans_debug() {
    let lcu = LcuClient::with_base_url("http://127.0.0.1:1", "mdp-tres-secret").unwrap();
    assert!(!format!("{lcu:?}").contains("mdp-tres-secret"));
}
