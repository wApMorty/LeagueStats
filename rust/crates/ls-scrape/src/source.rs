//! Sources de données du scrape : trait `Source`, implémentation HTTP, débit et essais.

use std::future::Future;
use std::time::Duration;

use ls_domain::Role;
use ls_domain::config::draft::LOADOUT_TIMEOUT_S;
use ls_domain::config::{
    DDRAGON_BASE_URL, LOLALYTICS_API_URL, LOLALYTICS_BASE_URL, LOLALYTICS_WINDOW, SCRAPE_ATTEMPTS,
    SCRAPE_BACKOFF_MAX_S, SCRAPE_BACKOFF_MIN_S, SCRAPE_REQUEST_DELAY_MS, SCRAPE_TIMEOUT_S,
    SCRAPE_USER_AGENT,
};

use crate::ddragon;
use crate::error::ScrapeError;
use crate::lolalytics::stats_page_url;
use crate::onetricks::{onetricks_request, onetricks_url};

/// Source distante du scrape. `HttpSource` en production, une fausse source dans les tests.
pub trait Source: Sync {
    /// Corps brut de `champion.json` de la version `DDragon` courante.
    fn ddragon(&self) -> impl Future<Output = Result<String, ScrapeError>> + Send;

    /// Corps brut de la page de build d'un champion (`lane` absent = page sans poste).
    fn build_page(
        &self,
        slug: &str,
        lane: Option<Role>,
        tier: &str,
    ) -> impl Future<Output = Result<String, ScrapeError>> + Send;

    /// Corps brut de `build-team` : coéquipiers du champion par poste allié (`lane` obligatoire).
    fn team(
        &self,
        slug: &str,
        lane: Role,
        tier: &str,
    ) -> impl Future<Output = Result<String, ScrapeError>> + Send;

    /// Corps brut de la page `OneTricks` d'un champion (`champion` déjà normalisé, `role` au nommage
    /// d'`OneTricks`, `matchup` : adversaire normalisé). Par défaut une erreur : seule la source HTTP
    /// la sert, les fausses sources des tests du scrape n'en ont pas besoin.
    fn onetricks_page(
        &self,
        champion: &str,
        role: Option<&str>,
        matchup: Option<&str>,
    ) -> impl Future<Output = Result<String, ScrapeError>> + Send {
        let _ = (role, matchup);
        let message = format!("page OneTricks de {champion} non servie par cette source");
        async move { Err(ScrapeError::Decode(message)) }
    }

    /// Corps brut de la page de build `LoLalytics` lue en draft, face à `opponent` si donné (slugs déjà
    /// normalisés). Par défaut une erreur, comme [`Source::onetricks_page`].
    fn stats_page(
        &self,
        slug: &str,
        lane: Role,
        opponent: Option<&str>,
        tier: &str,
    ) -> impl Future<Output = Result<String, ScrapeError>> + Send {
        let _ = (lane, opponent, tier);
        let message = format!("page LoLalytics de {slug} non servie par cette source");
        async move { Err(ScrapeError::Decode(message)) }
    }
}

/// URL de la page de build Lolalytics, avec `lane` si `Some`.
#[must_use]
pub fn build_page_url(slug: &str, lane: Option<Role>, tier: &str) -> String {
    let base = format!("{LOLALYTICS_BASE_URL}/lol/{slug}/build/");
    match lane {
        Some(lane) => format!(
            "{base}?lane={}&tier={tier}&patch={LOLALYTICS_WINDOW}",
            lane.as_str()
        ),
        None => format!("{base}?tier={tier}&patch={LOLALYTICS_WINDOW}"),
    }
}

/// URL de l'API `build-team` (coéquipiers d'un champion à un poste, JSON simple).
///
/// Paramètres relevés au clic sur « Common Teammates » (`SPIKE_LOLALYTICS`, « Synergies (phase 2) ») :
/// `v=1` version du protocole, `queue=ranked` et `region=all` filtres de la page.
#[must_use]
pub fn team_url(slug: &str, lane: Role, tier: &str) -> String {
    format!(
        "{LOLALYTICS_API_URL}?ep=build-team&v=1&patch={LOLALYTICS_WINDOW}&c={slug}&lane={}&tier={tier}&queue=ranked&region=all",
        lane.as_str()
    )
}

/// Attente avant le nouvel essai après l'essai `attempt` raté (1 = premier), bornée à
/// `[SCRAPE_BACKOFF_MIN_S, SCRAPE_BACKOFF_MAX_S]` (`wait_exponential` de tenacity).
#[must_use]
pub fn backoff(attempt: u32) -> Duration {
    let secs = 2u64
        .saturating_pow(attempt.saturating_sub(1))
        .clamp(SCRAPE_BACKOFF_MIN_S, SCRAPE_BACKOFF_MAX_S);
    Duration::from_secs(secs)
}

/// Exécute `op` jusqu'à `attempts` fois. Attend `SCRAPE_REQUEST_DELAY_MS` avant chaque essai et
/// `backoff` entre deux échecs ; renvoie la dernière erreur si tous échouent.
async fn with_retries<T, F, Fut>(attempts: u32, mut op: F) -> Result<T, ScrapeError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, ScrapeError>>,
{
    let mut attempt = 1;
    loop {
        tokio::time::sleep(Duration::from_millis(SCRAPE_REQUEST_DELAY_MS)).await;
        match op().await {
            Ok(value) => return Ok(value),
            Err(err) if attempt >= attempts => return Err(err),
            Err(err) => {
                tracing::warn!(attempt, error = %err, "essai de scrape raté, nouvel essai");
                tokio::time::sleep(backoff(attempt)).await;
                attempt += 1;
            }
        }
    }
}

/// Source HTTP (`reqwest`) : UA de navigateur, délai `SCRAPE_TIMEOUT_S`, essais de `with_retries`.
///
/// Deux clients : `client` (rustls, comme avant) pour ddragon et Lolalytics, et `onetricks` (TLS natif,
/// délai et UA de la draft Python) pour `OneTricks`, qui refuse rustls avec un 429 alors que Python
/// passait.
#[derive(Debug, Clone)]
pub struct HttpSource {
    client: reqwest::Client,
    onetricks: reqwest::Client,
}

impl HttpSource {
    /// Crée les clients HTTP du scrape.
    ///
    /// # Errors
    ///
    /// `Http` si un client `reqwest` ne peut pas être construit (TLS indisponible, par exemple).
    pub fn new() -> Result<Self, ScrapeError> {
        let client = reqwest::Client::builder()
            .use_rustls_tls()
            .user_agent(SCRAPE_USER_AGENT)
            .timeout(Duration::from_secs(SCRAPE_TIMEOUT_S))
            .gzip(true)
            .build()
            .map_err(|source| ScrapeError::Http {
                url: "(construction du client)".to_string(),
                source,
            })?;
        let onetricks = reqwest::Client::builder()
            .use_native_tls()
            .timeout(Duration::from_secs_f64(LOADOUT_TIMEOUT_S))
            .gzip(true)
            .build()
            .map_err(|source| ScrapeError::Http {
                url: "(construction du client OneTricks)".to_string(),
                source,
            })?;
        Ok(Self { client, onetricks })
    }

    /// Un seul GET ; un statut non 2xx donne `Status`.
    async fn get_once(&self, url: &str) -> Result<String, ScrapeError> {
        read(self.client.get(url), url).await
    }

    /// GET avec le débit et les essais de `with_retries`.
    async fn get(&self, url: &str) -> Result<String, ScrapeError> {
        with_retries(SCRAPE_ATTEMPTS, || self.get_once(url)).await
    }
}

/// Envoie `request` et rend le corps ; un statut non 2xx donne `Status`.
async fn read(request: reqwest::RequestBuilder, url: &str) -> Result<String, ScrapeError> {
    let response = request.send().await.map_err(|source| ScrapeError::Http {
        url: url.to_string(),
        source,
    })?;
    let status = response.status();
    if !status.is_success() {
        return Err(ScrapeError::Status {
            url: url.to_string(),
            status: status.as_u16(),
        });
    }
    response.text().await.map_err(|source| ScrapeError::Http {
        url: url.to_string(),
        source,
    })
}

impl Source for HttpSource {
    async fn ddragon(&self) -> Result<String, ScrapeError> {
        let versions = self
            .get(&format!("{DDRAGON_BASE_URL}/api/versions.json"))
            .await?;
        let version = ddragon::parse_versions(&versions)?;
        self.get(&format!(
            "{DDRAGON_BASE_URL}/cdn/{version}/data/en_US/champion.json"
        ))
        .await
    }

    async fn build_page(
        &self,
        slug: &str,
        lane: Option<Role>,
        tier: &str,
    ) -> Result<String, ScrapeError> {
        self.get(&build_page_url(slug, lane, tier)).await
    }

    async fn team(&self, slug: &str, lane: Role, tier: &str) -> Result<String, ScrapeError> {
        self.get(&team_url(slug, lane, tier)).await
    }

    /// Un seul essai, sans délai de débit : la consultation est ponctuelle (une page par champion
    /// et par session), un échec rend `None` à l'appelant, qui retentera à la partie suivante.
    async fn onetricks_page(
        &self,
        champion: &str,
        role: Option<&str>,
        matchup: Option<&str>,
    ) -> Result<String, ScrapeError> {
        let url = onetricks_url(champion, role, matchup);
        read(onetricks_request(&self.onetricks, &url), &url).await
    }

    /// Un seul essai, sans délai de débit : deux pages par draft, et la draft n'attend pas.
    async fn stats_page(
        &self,
        slug: &str,
        lane: Role,
        opponent: Option<&str>,
        tier: &str,
    ) -> Result<String, ScrapeError> {
        self.get_once(&stats_page_url(slug, lane, opponent, tier))
            .await
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn build_page_url_avec_et_sans_poste() {
        assert_eq!(
            build_page_url("Malphite", Some(Role::Top), "master_plus"),
            "https://lolalytics.com/lol/Malphite/build/?lane=top&tier=master_plus&patch=14"
        );
        assert_eq!(
            build_page_url("Malphite", None, "master_plus"),
            "https://lolalytics.com/lol/Malphite/build/?tier=master_plus&patch=14"
        );
    }

    #[test]
    fn team_url_exacte() {
        assert_eq!(
            team_url("malphite", Role::Top, "master_plus"),
            "https://a1.lolalytics.com/mega/?ep=build-team&v=1&patch=14&c=malphite&lane=top&tier=master_plus&queue=ranked&region=all"
        );
    }

    #[test]
    fn backoff_borne_entre_min_et_max() {
        let secs: Vec<u64> = (1..=5).map(|n| backoff(n).as_secs()).collect();
        assert_eq!(secs, vec![2, 2, 4, 8, 10]);
    }

    #[tokio::test(start_paused = true)]
    async fn with_retries_succes_au_troisieme_essai() {
        let mut calls = 0;
        let start = tokio::time::Instant::now();
        let result = with_retries(3, || {
            calls += 1;
            let ok = calls == 3;
            async move {
                if ok {
                    Ok(42)
                } else {
                    Err(ScrapeError::Decode("essai raté".to_string()))
                }
            }
        })
        .await;
        assert_eq!(result.unwrap(), 42);
        assert_eq!(calls, 3);
        // 3 délais de requête + backoff(1) + backoff(2)
        assert_eq!(
            start.elapsed(),
            Duration::from_millis(3 * 250 + 2_000 + 2_000)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn with_retries_echec_permanent_renvoie_la_derniere_erreur() {
        let mut calls = 0;
        let result: Result<(), ScrapeError> = with_retries(3, || {
            calls += 1;
            let n = calls;
            async move { Err(ScrapeError::Decode(format!("essai {n}"))) }
        })
        .await;
        assert_eq!(calls, 3);
        assert!(matches!(result, Err(ScrapeError::Decode(m)) if m == "essai 3"));
    }

    #[tokio::test(start_paused = true)]
    async fn with_retries_succes_immediat_un_seul_appel() {
        let mut calls = 0;
        let start = tokio::time::Instant::now();
        let result = with_retries(3, || {
            calls += 1;
            async { Ok::<_, ScrapeError>(()) }
        })
        .await;
        assert!(result.is_ok());
        assert_eq!(calls, 1);
        assert_eq!(start.elapsed(), Duration::from_millis(250));
    }
}
