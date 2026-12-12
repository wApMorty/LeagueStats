//! Événements du client par `WebSocket` : [`events`] rend un flux qui ne se termine jamais.
//!
//! Connexion `wss://127.0.0.1:{port}` (racine Riot seule), en-tête `Authorization` basique, abonnement
//! `[5, "OnJsonApiEvent"]`, messages `[8, "OnJsonApiEvent", {"uri", "eventType", "data"}]` limités aux
//! préfixes suivis. Le client change de port à chaque lancement : les identifiants sont redécouverts à
//! chaque essai. Abandonner le flux ferme la connexion (aucune tâche ne lui survit).

use std::fmt;
use std::time::Duration;

use futures::stream::{self, Stream, StreamExt};
use ls_domain::config::lcu::{
    REQUEST_TIMEOUT_S, WS_BACKOFF_MAX_S, WS_BACKOFF_MIN_S, WS_EVENT_PREFIXES, WS_SUBSCRIBE_EVENT,
};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderValue, Uri, header::AUTHORIZATION};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Message, Utf8Bytes};
use tokio_tungstenite::{WebSocketStream, client_async_with_config};

use crate::discover::credentials;
use crate::tls::riot_tls_config;

/// Utilisateur de l'authentification basique du client.
const AUTH_USER: &str = "riot";
/// Type d'un message d'événement (`[8, "OnJsonApiEvent", {...}]`).
const EVENT_KIND: i64 = 8;
/// Type d'un message d'abonnement (`[5, "OnJsonApiEvent"]`).
const SUBSCRIBE_KIND: i64 = 5;

/// Un événement du client `LoL`, tel qu'il est publié sur le `WebSocket`.
#[derive(Debug, Clone, PartialEq)]
pub struct LcuEvent {
    /// URI de la ressource (`/lol-gameflow/v1/gameflow-phase`…).
    pub uri: String,
    /// `Create`, `Update` ou `Delete` ; absent si le client ne le donne pas.
    pub event_type: Option<String>,
    /// Nouvel état de la ressource (`null` s'il n'y en a pas).
    pub data: Value,
}

/// D'où viennent l'adresse et le mot de passe.
enum Target {
    /// Le vrai client : identifiants redécouverts à chaque essai, `wss://127.0.0.1:{port}`.
    Discover,
    /// Adresse et mot de passe donnés (tests).
    Fixed { url: String, password: String },
}

/// Réglage du flux d'événements.
pub struct WsConfig {
    target: Target,
    backoff_min: Duration,
    backoff_max: Duration,
}

impl fmt::Debug for WsConfig {
    /// Ni l'adresse ni le mot de passe ne sont écrits.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WsConfig")
            .field("backoff_min", &self.backoff_min)
            .field("backoff_max", &self.backoff_max)
            .finish_non_exhaustive()
    }
}

impl WsConfig {
    /// Le vrai client : identifiants redécouverts à chaque essai, `wss`, racine Riot seule,
    /// reconnexion de [`WS_BACKOFF_MIN_S`] à [`WS_BACKOFF_MAX_S`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            target: Target::Discover,
            backoff_min: Duration::from_secs_f64(WS_BACKOFF_MIN_S),
            backoff_max: Duration::from_secs_f64(WS_BACKOFF_MAX_S),
        }
    }

    /// Adresse (`ws://` ou `wss://`), mot de passe et délais de reconnexion donnés, sans découverte :
    /// pour parler à un serveur local dans les tests. Une adresse `wss` reste vérifiée contre la racine
    /// Riot seule.
    #[doc(hidden)]
    #[must_use]
    pub fn with_url(
        url: &str,
        password: &str,
        backoff_min: Duration,
        backoff_max: Duration,
    ) -> Self {
        Self {
            target: Target::Fixed {
                url: url.to_string(),
                password: password.to_string(),
            },
            backoff_min,
            backoff_max,
        }
    }
}

impl Default for WsConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// Flux des événements suivis du client (préfixes de `WS_EVENT_PREFIXES`).
///
/// Il ne se termine jamais et ne rend pas d'erreur : client fermé ou connexion perdue, il retente avec
/// un délai doublé jusqu'au maximum (remis au minimum après une connexion réussie). Une alerte
/// `tracing` à la première coupure seulement, une info au rétablissement. Abandonner le flux ferme la
/// connexion.
pub fn events(config: WsConfig) -> impl Stream<Item = LcuEvent> {
    let delay = config.backoff_min;
    stream::unfold(
        Session {
            config,
            socket: None,
            delay,
            announced: false,
        },
        |mut session| async move { Some((session.next_event().await, session)) },
    )
}

/// Flux d'octets de la connexion, avec ou sans TLS.
trait Io: AsyncRead + AsyncWrite + Unpin + Send + Sync {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + Sync> Io for T {}

type Socket = WebSocketStream<Box<dyn Io>>;

/// État du flux : la connexion en cours et l'attente avant le prochain essai.
struct Session {
    config: WsConfig,
    socket: Option<Socket>,
    delay: Duration,
    announced: bool,
}

impl Session {
    /// Le prochain événement suivi ; reconnecte tant qu'il le faut.
    async fn next_event(&mut self) -> LcuEvent {
        loop {
            let Some(socket) = self.socket.as_mut() else {
                match self.connect().await {
                    Ok(socket) => {
                        if self.announced {
                            tracing::info!("[INFO] WebSocket LCU rétabli");
                        }
                        self.announced = false;
                        self.delay = self.config.backoff_min;
                        self.socket = Some(socket);
                    }
                    Err(reason) => self.wait_retry(&reason).await,
                }
                continue;
            };
            match socket.next().await {
                Some(Ok(Message::Text(text))) => {
                    if let Some(event) = parse_event(text.as_bytes()) {
                        return event;
                    }
                }
                Some(Ok(Message::Binary(bytes))) => {
                    if let Some(event) = parse_event(&bytes) {
                        return event;
                    }
                }
                Some(Ok(_)) => {} // ping, pong : tungstenite répond seul
                Some(Err(_)) | None => {
                    self.socket = None;
                    self.wait_retry("connexion fermée par le client LoL").await;
                }
            }
        }
    }

    /// Alerte à la première coupure, puis attend avant le prochain essai en doublant le délai.
    async fn wait_retry(&mut self, reason: &str) {
        if !self.announced {
            tracing::warn!(
                "[ALERTE] WebSocket LCU indisponible ({reason}), nouvel essai en continu"
            );
            self.announced = true;
        }
        tokio::time::sleep(self.delay).await;
        self.delay = (self.delay * 2).min(self.config.backoff_max);
    }

    /// Une connexion complète : poignée de main, abonnement. La raison de l'échec ne porte ni
    /// l'adresse ni l'en-tête.
    async fn connect(&self) -> Result<Socket, String> {
        let (url, password) = match &self.config.target {
            Target::Discover => {
                let found = credentials().await.ok_or("client LoL fermé")?;
                (
                    format!("wss://127.0.0.1:{}", found.port),
                    found.password().to_string(),
                )
            }
            Target::Fixed { url, password } => (url.clone(), password.clone()),
        };
        let timeout = Duration::from_secs_f64(REQUEST_TIMEOUT_S);
        let mut socket = tokio::time::timeout(timeout, open(&url, &password))
            .await
            .map_err(|_| "délai dépassé".to_string())??;
        let subscribe = json!([SUBSCRIBE_KIND, WS_SUBSCRIBE_EVENT]).to_string();
        futures::SinkExt::send(&mut socket, Message::Text(Utf8Bytes::from(subscribe)))
            .await
            .map_err(|_| "abonnement refusé".to_string())?;
        Ok(socket)
    }
}

/// TCP, TLS si `wss` (racine Riot seule), puis poignée de main `WebSocket` avec l'en-tête basique.
async fn open(url: &str, password: &str) -> Result<Socket, String> {
    let uri: Uri = url.parse().map_err(|_| "adresse invalide".to_string())?;
    let host = uri.host().ok_or("adresse invalide")?.to_string();
    let tls = uri.scheme_str() == Some("wss");
    let port = uri.port_u16().unwrap_or(if tls { 443 } else { 80 });

    let mut request = url
        .into_client_request()
        .map_err(|_| "adresse invalide".to_string())?;
    let mut auth = HeaderValue::from_str(&basic_auth(password)).map_err(|_| "en-tête invalide")?;
    auth.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, auth);

    let tcp = TcpStream::connect((host.as_str(), port))
        .await
        .map_err(|e| format!("connexion refusée ({})", e.kind()))?;
    let stream: Box<dyn Io> = if tls {
        let config = riot_tls_config().map_err(|e| e.to_string())?;
        let name = ServerName::try_from(host).map_err(|_| "adresse invalide".to_string())?;
        let secured = TlsConnector::from(config)
            .connect(name, tcp)
            .await
            .map_err(|e| format!("TLS refusé ({})", e.kind()))?;
        Box::new(secured)
    } else {
        Box::new(tcp)
    };
    // Pas de limite de taille de message : le client envoie de gros états (`max_size=None` du Python).
    let limits = WebSocketConfig::default()
        .max_message_size(None)
        .max_frame_size(None);
    let (socket, _) = client_async_with_config(request, stream, Some(limits))
        .await
        .map_err(|_| "poignée de main refusée".to_string())?;
    Ok(socket)
}

/// `Basic base64("riot:<mot de passe>")`.
fn basic_auth(password: &str) -> String {
    use base64::Engine;
    let token = base64::engine::general_purpose::STANDARD.encode(format!("{AUTH_USER}:{password}"));
    format!("Basic {token}")
}

/// `[8, "OnJsonApiEvent", {...}]` d'un préfixe suivi ; tout autre message est ignoré.
fn parse_event(raw: &[u8]) -> Option<LcuEvent> {
    let Value::Array(parts) = serde_json::from_slice(raw).ok()? else {
        return None;
    };
    let [kind, _name, event] = <[Value; 3]>::try_from(parts).ok()?;
    if kind.as_i64() != Some(EVENT_KIND) {
        return None;
    }
    let uri = event.get("uri")?.as_str()?;
    if !WS_EVENT_PREFIXES.iter().any(|p| uri.starts_with(p)) {
        return None;
    }
    Some(LcuEvent {
        uri: uri.to_string(),
        event_type: event
            .get("eventType")
            .and_then(Value::as_str)
            .map(str::to_string),
        data: event.get("data").cloned().unwrap_or(Value::Null),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn l_en_tete_basique_est_riot_deux_points_mot_de_passe() {
        assert_eq!(basic_auth("secret"), "Basic cmlvdDpzZWNyZXQ=");
    }

    #[test]
    fn le_debug_de_la_config_ne_montre_ni_url_ni_mot_de_passe() {
        let config = WsConfig::with_url(
            "ws://127.0.0.1:1",
            "hunter2",
            Duration::from_secs(1),
            Duration::from_secs(2),
        );
        let text = format!("{config:?}");
        assert!(!text.contains("hunter2") && !text.contains("127.0.0.1"));
    }

    #[test]
    fn un_evenement_suivi_est_decode() {
        let raw = br#"[8,"OnJsonApiEvent",{"uri":"/lol-gameflow/v1/gameflow-phase","eventType":"Update","data":"Lobby"}]"#;
        let event = parse_event(raw).unwrap();
        assert_eq!(event.uri, "/lol-gameflow/v1/gameflow-phase");
        assert_eq!(event.event_type.as_deref(), Some("Update"));
        assert_eq!(event.data, json!("Lobby"));
    }

    #[test]
    fn le_reste_est_ignore() {
        for raw in [
            &br#"[8,"OnJsonApiEvent",{"uri":"/lol-store/x","data":1}]"#[..],
            br#"[5,"OnJsonApiEvent"]"#,
            br#"[9,"OnJsonApiEvent",{"uri":"/lol-gameflow/x"}]"#,
            br#"[8,"OnJsonApiEvent",{"data":1}]"#,
            br#"[8,"OnJsonApiEvent",{"uri":7}]"#,
            br#"{"uri":"/lol-gameflow/x"}"#,
            b"pas du json",
        ] {
            assert_eq!(parse_event(raw), None, "{}", String::from_utf8_lossy(raw));
        }
    }
}
