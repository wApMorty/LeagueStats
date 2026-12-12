//! Flux d'événements `WebSocket` : serveur `tokio-tungstenite` local sur un port libre, jamais le vrai
//! client `LoL`. Les délais de reconnexion sont courts : aucun test n'attend 1 à 30 s.

#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt;
use ls_lcu::{LcuEvent, WsConfig, events};
use serde_json::json;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

/// Mot de passe des tests ; `Authorization: Basic` attendu pour `riot:secret`.
const PASSWORD: &str = "secret";
const AUTH_HEADER: &str = "Basic cmlvdDpzZWNyZXQ=";
const BACKOFF_MIN: Duration = Duration::from_millis(20);
const BACKOFF_MAX: Duration = Duration::from_millis(80);
/// Borne des attentes : un test ne la touche qu'en cas d'échec.
const LIMIT: Duration = Duration::from_secs(10);

/// Ce que fait le serveur d'une connexion : messages à envoyer, puis raccrocher ou attendre le client.
struct Script {
    send: Vec<String>,
    hang_up: bool,
}

fn script(send: &[&str], hang_up: bool) -> Script {
    Script {
        send: send.iter().map(ToString::to_string).collect(),
        hang_up,
    }
}

/// Serveur en marche ; la connexion `n` suit `scripts[n]`, les suivantes attendent sans rien envoyer.
struct Fake {
    url: String,
    auths: Arc<Mutex<Vec<Option<String>>>>,
    subscriptions: Arc<Mutex<Vec<String>>>,
    closed: Arc<AtomicUsize>,
}

impl Fake {
    fn config(&self) -> WsConfig {
        WsConfig::with_url(&self.url, PASSWORD, BACKOFF_MIN, BACKOFF_MAX)
    }
}

async fn serve(scripts: Vec<Script>) -> Fake {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let fake = Fake {
        url: format!("ws://{}", listener.local_addr().unwrap()),
        auths: Arc::default(),
        subscriptions: Arc::default(),
        closed: Arc::default(),
    };
    let (auths, subscriptions, closed) = (
        Arc::clone(&fake.auths),
        Arc::clone(&fake.subscriptions),
        Arc::clone(&fake.closed),
    );
    tokio::spawn(async move {
        let mut scripts = scripts.into_iter();
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            let script = scripts.next().unwrap_or_else(|| self::script(&[], false));
            let (auths, subscriptions, closed) = (
                Arc::clone(&auths),
                Arc::clone(&subscriptions),
                Arc::clone(&closed),
            );
            tokio::spawn(async move {
                let seen = Arc::clone(&auths);
                let callback =
                    move |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
                        let header = req
                            .headers()
                            .get("authorization")
                            .map(|v| v.to_str().unwrap().to_string());
                        seen.lock().unwrap().push(header);
                        Ok(resp)
                    };
                let Ok(mut ws) = accept_hdr_async(tcp, callback).await else {
                    return;
                };
                if let Some(Ok(Message::Text(text))) = ws.next().await {
                    subscriptions.lock().unwrap().push(text.to_string());
                }
                for text in script.send {
                    futures::SinkExt::send(&mut ws, Message::text(text))
                        .await
                        .unwrap();
                }
                if script.hang_up {
                    drop(ws);
                    return;
                }
                // Attend que le client raccroche (ou abandonne le flux).
                while let Some(Ok(_)) = ws.next().await {}
                closed.fetch_add(1, Ordering::SeqCst);
            });
        }
    });
    fake
}

fn followed(uri: &str, data: &str) -> String {
    json!([8, "OnJsonApiEvent", {"uri": uri, "eventType": "Update", "data": data}]).to_string()
}

fn event(uri: &str, data: &str) -> LcuEvent {
    LcuEvent {
        uri: uri.to_string(),
        event_type: Some("Update".to_string()),
        data: json!(data),
    }
}

const PHASE: &str = "/lol-gameflow/v1/gameflow-phase";

async fn next<S: futures::Stream<Item = LcuEvent> + Unpin>(stream: &mut S) -> LcuEvent {
    tokio::time::timeout(LIMIT, stream.next())
        .await
        .expect("aucun événement reçu")
        .expect("le flux ne se termine jamais")
}

#[tokio::test]
async fn abonnement_recu_avec_l_en_tete_d_authentification_et_evenement_transmis() {
    let fake = serve(vec![script(&[&followed(PHASE, "Lobby")], false)]).await;
    let mut stream = Box::pin(events(fake.config()));
    assert_eq!(next(&mut stream).await, event(PHASE, "Lobby"));
    assert_eq!(
        *fake.auths.lock().unwrap(),
        vec![Some(AUTH_HEADER.to_string())]
    );
    assert_eq!(
        *fake.subscriptions.lock().unwrap(),
        vec![r#"[5,"OnJsonApiEvent"]"#.to_string()]
    );
}

#[tokio::test]
async fn evenement_hors_prefixes_et_message_illisible_sont_ignores_sans_couper() {
    let fake = serve(vec![script(
        &[
            &followed("/lol-store/v1/catalog", "x"),
            "pas du json",
            "[1,2]",
            &followed(PHASE, "ChampSelect"),
        ],
        false,
    )])
    .await;
    let mut stream = Box::pin(events(fake.config()));
    assert_eq!(next(&mut stream).await, event(PHASE, "ChampSelect"));
    assert_eq!(fake.auths.lock().unwrap().len(), 1, "une seule connexion");
}

#[tokio::test]
async fn coupure_puis_reconnexion() {
    let fake = serve(vec![
        script(&[&followed(PHASE, "Lobby")], true),
        script(&[&followed(PHASE, "Matchmaking")], false),
    ])
    .await;
    let mut stream = Box::pin(events(fake.config()));
    assert_eq!(next(&mut stream).await, event(PHASE, "Lobby"));
    assert_eq!(next(&mut stream).await, event(PHASE, "Matchmaking"));
    assert_eq!(fake.auths.lock().unwrap().len(), 2);
    assert_eq!(fake.subscriptions.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn abandonner_le_flux_ferme_la_connexion() {
    let fake = serve(vec![script(&[&followed(PHASE, "Lobby")], false)]).await;
    let mut stream = Box::pin(events(fake.config()));
    next(&mut stream).await;
    assert_eq!(fake.closed.load(Ordering::SeqCst), 0);
    drop(stream);
    tokio::time::timeout(LIMIT, async {
        while fake.closed.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("le serveur doit voir la connexion se fermer");
}

#[tokio::test]
async fn un_certificat_auto_signe_est_refuse_en_wss() {
    let rcgen::CertifiedKey { cert, signing_key } =
        rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_string()]).unwrap();
    let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(signing_key.serialize_der()));
    let config = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], key)
        .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("wss://{}", listener.local_addr().unwrap());
    let refused = Arc::new(AtomicBool::new(false));
    let upgraded = Arc::new(AtomicBool::new(false));
    let (refused_flag, upgraded_flag) = (Arc::clone(&refused), Arc::clone(&upgraded));
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            let (acceptor, refused, upgraded) = (
                acceptor.clone(),
                Arc::clone(&refused_flag),
                Arc::clone(&upgraded_flag),
            );
            tokio::spawn(async move {
                match acceptor.accept(tcp).await {
                    Ok(tls) => {
                        if accept_hdr_async(tls, |_: &Request, r: Response| {
                            Ok::<_, ErrorResponse>(r)
                        })
                        .await
                        .is_ok()
                        {
                            upgraded.store(true, Ordering::SeqCst);
                        }
                    }
                    Err(_) => refused.store(true, Ordering::SeqCst), // refusée par le client
                }
            });
        }
    });
    let mut stream = Box::pin(events(WsConfig::with_url(
        &url,
        PASSWORD,
        BACKOFF_MIN,
        BACKOFF_MAX,
    )));
    // Le flux ne rend rien : il retente en silence, sans jamais passer la poignée de main.
    let silence = tokio::time::timeout(Duration::from_millis(400), stream.next()).await;
    assert!(silence.is_err(), "aucun événement ne doit passer");
    assert!(
        refused.load(Ordering::SeqCst),
        "la poignée de main TLS doit être refusée"
    );
    assert!(!upgraded.load(Ordering::SeqCst));
}
