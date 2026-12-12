//! Le client n'accepte que la racine Riot : un serveur TLS à certificat auto-signé est refusé.
//!
//! La racine Riot est peut-être dans le magasin de Windows (un client non épinglé a aussi accepté
//! `LoL`) : on teste donc le refus d'une autre racine, pas l'acceptation de celle de Riot.

#![allow(clippy::unwrap_used)]

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use common::{PASSWORD, Resp, read_request, write_response};
use ls_lcu::{Lcu, LcuClient, Reply};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};

/// Serveur TLS au certificat auto-signé ; rend l'adresse, si une requête HTTP a été servie et si une poignée de main a été refusée.
async fn self_signed_server() -> (String, Arc<AtomicBool>, Arc<AtomicBool>) {
    let rcgen::CertifiedKey { cert, signing_key } =
        rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_string()]).unwrap();
    let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(signing_key.serialize_der()));
    let config = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], key)
        .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("https://{}", listener.local_addr().unwrap());
    let served = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&served);
    let refused = Arc::new(AtomicBool::new(false));
    let refused_flag = Arc::clone(&refused);
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            let (acceptor, flag) = (acceptor.clone(), Arc::clone(&flag));
            let refused_flag = Arc::clone(&refused_flag);
            tokio::spawn(async move {
                let Ok(mut tls) = acceptor.accept(tcp).await else {
                    refused_flag.store(true, Ordering::SeqCst); // refusée par le client
                    return;
                };
                if read_request(&mut tls).await.is_some() {
                    flag.store(true, Ordering::SeqCst);
                    write_response(&mut tls, &Resp::new(200, r#"{"phase":"Lobby"}"#)).await;
                }
            });
        }
    });
    (url, served, refused)
}

/// Journal gardé en mémoire.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Un seul test dans ce fichier : le filtre de `tracing` est global, un test voisin sans journal peut
/// faire taire celui-ci.
#[tokio::test]
async fn un_certificat_auto_signe_est_refuse_et_annonce_une_fois() {
    let log = Log::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .finish();
    let _guard = tracing_subscriber::util::SubscriberInitExt::set_default(subscriber);
    let (url, served, refused) = self_signed_server().await;
    let lcu = LcuClient::with_base_url(&url, PASSWORD).unwrap();
    for _ in 0..3 {
        assert_eq!(lcu.gameflow_session().await, Reply::Unreachable);
        assert_eq!(lcu.live().await, None);
    }
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(
        refused.load(Ordering::SeqCst),
        "la poignée de main doit être refusée"
    );
    assert!(
        !served.load(Ordering::SeqCst),
        "aucune requête ne doit passer"
    );
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    for who in ["Client LoL", "Live Client API"] {
        let said: Vec<&str> = log.lines().filter(|l| l.contains(who)).collect();
        assert_eq!(said.len(), 1, "{log}");
        assert!(said[0].contains("certificate"), "{log}");
    }
    assert!(!log.contains(PASSWORD));
}
