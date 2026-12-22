//! Pages `OneTricks` : URL, décodage du `__NEXT_DATA__` et lecture par une [`Source`] (SPEC-64 §2,
//! `draft/loadout.fetch_page`). Toute erreur (réseau, statut, page inattendue) rend `None` : la
//! grille du coach et le Live Coach se passent de la page, jamais d'erreur vers la boucle de draft.

use ls_domain::Role;
use ls_domain::champion_name::normalize_for_onetricks;
use ls_domain::config::ONETRICKS_BUILD_URL;
use ls_domain::config::draft::LOADOUT_USER_AGENT;
use ls_domain::onetricks::{OneTricksPage, onetricks_role};
use serde_json::Value;

use crate::error::ScrapeError;
use crate::source::Source;

/// Balise ouvrante du JSON Next.js (`_NEXT_DATA` du Python).
const NEXT_DATA_OPEN: &str = "<script id=\"__NEXT_DATA__\"";

/// Requête d'une page `OneTricks` : le User-Agent de la draft Python (`LOADOUT_USER_AGENT`). Sans lui,
/// la page répond 429. Le client doit être celui de [`crate::source::HttpSource`] (TLS natif).
pub fn onetricks_request(client: &reqwest::Client, url: &str) -> reqwest::RequestBuilder {
    client
        .get(url)
        .header(reqwest::header::USER_AGENT, LOADOUT_USER_AGENT)
}

/// URL de la page d'un champion : `?role=` (nommage d'`OneTricks`) et `?matchup=` (adversaire) selon
/// les paramètres donnés. Les noms sont déjà normalisés (lettres seules).
// ponytail: pas d'encodage des paramètres, `normalize_for_onetricks` ne laisse que des lettres ;
// à ajouter si un champion futur porte un autre caractère.
#[must_use]
pub fn onetricks_url(champion: &str, role: Option<&str>, matchup: Option<&str>) -> String {
    let mut url = ONETRICKS_BUILD_URL.replace("{}", champion);
    let params: Vec<String> = [("role", role), ("matchup", matchup)]
        .into_iter()
        .filter_map(|(key, value)| value.map(|v| format!("{key}={v}")))
        .collect();
    if !params.is_empty() {
        url.push('?');
        url.push_str(&params.join("&"));
    }
    url
}

/// `props.pageProps` de la balise `__NEXT_DATA__`, en JSON brut, ou `None` (balise absente, JSON ou
/// structure inattendus).
fn page_props(html: &str) -> Option<Value> {
    let start = html.find(NEXT_DATA_OPEN)?;
    let body = &html[start..];
    let begin = body.find('>')? + 1;
    let end = begin + body[begin..].find("</script>")?;
    let mut data: Value = serde_json::from_str(&body[begin..end]).ok()?;
    Some(data.get_mut("props")?.get_mut("pageProps")?.take())
}

/// `props.pageProps` de la balise `__NEXT_DATA__`, ou `None` (balise absente, JSON ou structure
/// inattendus).
#[must_use]
pub fn decode_next_data(html: &str) -> Option<OneTricksPage> {
    serde_json::from_value(page_props(html)?).ok()
}

/// Page `OneTricks` du `champion` (nom brut) à `lane`, face à `opponent` si donné ; `None` sur toute
/// erreur de lecture ou de décodage.
pub async fn fetch_page(
    source: &impl Source,
    champion: &str,
    lane: Option<Role>,
    opponent: Option<&str>,
) -> Option<OneTricksPage> {
    let html = read_html(source, champion, lane, opponent).await.ok()?;
    decode_next_data(&html)
}

/// Comme [`fetch_page`], en JSON brut de `pageProps` : le build du Live Coach lit des champs que
/// [`OneTricksPage`] ne porte pas.
pub async fn fetch_page_value(
    source: &impl Source,
    champion: &str,
    lane: Option<Role>,
    opponent: Option<&str>,
) -> Option<Value> {
    read_page_value(source, champion, lane, opponent).await.ok()
}

/// Comme [`fetch_page_value`], en gardant la cause de l'échec.
///
/// # Errors
///
/// `Http` ou `Status` si la page n'est pas servie (429 : contrôle anti-bot), `Decode` si elle n'a pas
/// la structure attendue.
pub async fn read_page_value(
    source: &impl Source,
    champion: &str,
    lane: Option<Role>,
    opponent: Option<&str>,
) -> Result<Value, ScrapeError> {
    let html = read_html(source, champion, lane, opponent).await?;
    page_props(&html)
        .ok_or_else(|| ScrapeError::Decode(format!("page OneTricks de {champion} illisible")))
}

async fn read_html(
    source: &impl Source,
    champion: &str,
    lane: Option<Role>,
    opponent: Option<&str>,
) -> Result<String, ScrapeError> {
    let opponent = opponent.map(normalize_for_onetricks);
    source
        .onetricks_page(
            &normalize_for_onetricks(champion),
            lane.map(onetricks_role),
            opponent.as_deref(),
        )
        .await
}
