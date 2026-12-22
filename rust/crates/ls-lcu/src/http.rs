//! [`LcuClient`] : le client HTTP du vrai client `LoL`, racine Riot épinglée.

use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ls_domain::config::lcu::{
    LIVE_TIMEOUT_S, LIVE_URL, REQUEST_TIMEOUT_S, SCOUT_REQUEST_TIMEOUT_S,
};
use reqwest::header::CONTENT_TYPE;
use serde_json::{Value, json};

use crate::discover::{self, Credentials};
use crate::error::LcuError;
use crate::lcu::Lcu;
use crate::live;
use crate::reply::{Method, Reply};
use crate::tls::riot_root;

/// Utilisateur de l'authentification basique du client.
const AUTH_USER: &str = "riot";
/// Chemin de la Live Client API, derrière une URL de base de test.
const LIVE_PATH: &str = "/liveclientdata/allgamedata";

/// D'où viennent l'adresse et le mot de passe.
enum Target {
    /// Découverte (`lockfile`, puis processus) ; gardés jusqu'à une requête sans réponse.
    Discover(Mutex<Option<Credentials>>),
    /// Adresse et mot de passe donnés (tests) : aucune découverte.
    Fixed {
        base_url: String,
        password: String,
        live_url: String,
    },
}

/// Ce que partagent les copies d'un [`LcuClient`].
struct Shared {
    http: reqwest::Client,
    target: Target,
    /// Connexion refusée déjà annoncée, pour le client puis pour la Live Client API.
    refused: [AtomicBool; 2],
}

/// Annonce une connexion refusée (port fermé, certificat) avec sa cause, une fois jusqu'à la prochaine
/// réponse : sans cela, un certificat refusé ressemblerait à un client absent.
fn announce_refusal(announced: &AtomicBool, who: &str, error: &reqwest::Error) {
    if !error.is_connect() || announced.swap(true, Ordering::Relaxed) {
        return;
    }
    let mut cause: &dyn Error = error;
    while let Some(source) = cause.source() {
        cause = source;
    }
    tracing::warn!("[ALERTE] {who} injoignable : {cause}");
}

/// Client du vrai client `LoL`. `Clone` bon marché : les copies partagent connexions et identifiants,
/// chacune a son propre délai ([`with_timeout`](Self::with_timeout)).
///
/// Seule la racine Riot embarquée est acceptée : il n'y a pas d'option pour s'en passer.
#[derive(Clone)]
pub struct LcuClient {
    shared: Arc<Shared>,
    timeout: Duration,
}

impl fmt::Debug for LcuClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LcuClient")
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

/// Le client HTTP : racine Riot seule, sans proxy.
fn build_http() -> Result<reqwest::Client, LcuError> {
    reqwest::Client::builder()
        .use_rustls_tls()
        .tls_certs_only([riot_root()?])
        .no_proxy()
        .build()
        .map_err(LcuError::Build)
}

impl LcuClient {
    /// Client du client `LoL` local ; les identifiants sont cherchés à la première requête.
    ///
    /// # Errors
    ///
    /// `Root` ou `Build` si la racine Riot embarquée ou le client HTTP ne se construisent pas.
    pub fn new() -> Result<Self, LcuError> {
        Ok(Self {
            shared: Arc::new(Shared {
                http: build_http()?,
                target: Target::Discover(Mutex::new(None)),
                refused: Default::default(),
            }),
            timeout: Duration::from_secs_f64(REQUEST_TIMEOUT_S),
        })
    }

    /// Client dont l'adresse et le mot de passe sont donnés, sans découverte : pour parler en `http`
    /// à un serveur local dans les tests. La racine épinglée et l'absence de proxy sont les mêmes que
    /// celles de [`new`](Self::new) : une adresse `https` reste vérifiée contre la racine Riot.
    ///
    /// # Errors
    ///
    /// `Root` ou `Build` si le client HTTP ne se construit pas.
    #[doc(hidden)]
    pub fn with_base_url(base_url: &str, password: &str) -> Result<Self, LcuError> {
        let base_url = base_url.trim_end_matches('/').to_string();
        Ok(Self {
            shared: Arc::new(Shared {
                http: build_http()?,
                target: Target::Fixed {
                    live_url: format!("{base_url}{LIVE_PATH}"),
                    base_url,
                    password: password.to_string(),
                },
                refused: Default::default(),
            }),
            timeout: Duration::from_secs_f64(REQUEST_TIMEOUT_S),
        })
    }

    /// Même client avec un autre délai par requête.
    #[must_use]
    pub fn with_timeout(&self, timeout: Duration) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
            timeout,
        }
    }

    /// Même client avec le délai de l'éclaireur, dont les historiques sont plus lents.
    #[must_use]
    pub fn for_scout(&self) -> Self {
        self.with_timeout(Duration::from_secs_f64(SCOUT_REQUEST_TIMEOUT_S))
    }

    /// Adresse de base et mot de passe, découverts si besoin ; `None` si le client est absent.
    async fn target(&self) -> Option<(String, String)> {
        let cache = match &self.shared.target {
            Target::Fixed {
                base_url, password, ..
            } => return Some((base_url.clone(), password.clone())),
            Target::Discover(cache) => cache,
        };
        let cached = cache.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let credentials = if let Some(found) = cached {
            found
        } else {
            let found = discover::credentials().await?;
            *cache.lock().unwrap_or_else(PoisonError::into_inner) = Some(found.clone());
            found
        };
        Some((
            format!("https://127.0.0.1:{}", credentials.port),
            credentials.password().to_string(),
        ))
    }

    /// Oublie les identifiants gardés : la requête suivante les relit (le client a pu redémarrer, avec
    /// un autre port et un autre mot de passe).
    fn forget_credentials(&self) {
        if let Target::Discover(cache) = &self.shared.target {
            *cache.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }

    /// Lit la réponse : 2xx avec son corps, autre statut tel quel.
    async fn decode(&self, response: reqwest::Response) -> Reply {
        let status = response.status();
        if !status.is_success() {
            return Reply::Status(status.as_u16());
        }
        match response.bytes().await {
            // Un 2xx sans corps ou au corps illisible réussit : `{}`, comme le Python.
            Ok(bytes) => Reply::Ok(serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({}))),
            Err(error) => {
                tracing::debug!(%error, "corps de la réponse du client interrompu");
                self.forget_credentials();
                Reply::Unreachable
            }
        }
    }
}

impl Lcu for LcuClient {
    async fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Reply {
        let Some((base_url, password)) = self.target().await else {
            return Reply::Unreachable;
        };
        let method = match method {
            Method::Get => reqwest::Method::GET,
            Method::Post => reqwest::Method::POST,
            Method::Patch => reqwest::Method::PATCH,
            Method::Put => reqwest::Method::PUT,
            Method::Delete => reqwest::Method::DELETE,
        };
        let mut request = self
            .shared
            .http
            .request(method, format!("{base_url}{path}"))
            .basic_auth(AUTH_USER, Some(password))
            .timeout(self.timeout);
        if let Some(body) = body {
            request = request
                .header(CONTENT_TYPE, "application/json")
                .body(body.to_string());
        }
        match request.send().await {
            Ok(response) => {
                self.shared.refused[0].store(false, Ordering::Relaxed);
                self.decode(response).await
            }
            Err(error) => {
                announce_refusal(&self.shared.refused[0], "Client LoL", &error);
                tracing::debug!(%error, "client LoL sans réponse");
                self.forget_credentials();
                Reply::Unreachable
            }
        }
    }

    async fn live(&self) -> Option<Value> {
        let url = match &self.shared.target {
            Target::Fixed { live_url, .. } => live_url.as_str(),
            Target::Discover(_) => LIVE_URL,
        };
        let timeout = Duration::from_secs_f64(LIVE_TIMEOUT_S);
        match live::fetch(&self.shared.http, url, timeout).await {
            Ok(data) => {
                self.shared.refused[1].store(false, Ordering::Relaxed);
                data
            }
            Err(error) => {
                announce_refusal(&self.shared.refused[1], "Live Client API", &error);
                None
            }
        }
    }
}
