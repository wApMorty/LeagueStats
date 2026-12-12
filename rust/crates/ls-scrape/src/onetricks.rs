//! Pages `OneTricks` : URL, décodage du `__NEXT_DATA__` et lecture par une [`Source`] (SPEC-64 §2,
//! `draft/loadout.fetch_page`). Toute erreur (réseau, statut, page inattendue) rend `None` : la
//! grille du coach et le Live Coach se passent de la page, jamais d'erreur vers la boucle de draft.

use ls_domain::Role;
use ls_domain::champion_name::normalize_for_onetricks;
use ls_domain::config::ONETRICKS_BUILD_URL;
use ls_domain::onetricks::{OneTricksPage, onetricks_role};
use serde_json::Value;

use crate::source::Source;

/// Balise ouvrante du JSON Next.js (`_NEXT_DATA` du Python).
const NEXT_DATA_OPEN: &str = "<script id=\"__NEXT_DATA__\"";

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
    decode_next_data(&fetch_html(source, champion, lane, opponent).await?)
}

/// Comme [`fetch_page`], en JSON brut de `pageProps` : le build du Live Coach lit des champs que
/// [`OneTricksPage`] ne porte pas.
pub async fn fetch_page_value(
    source: &impl Source,
    champion: &str,
    lane: Option<Role>,
    opponent: Option<&str>,
) -> Option<Value> {
    page_props(&fetch_html(source, champion, lane, opponent).await?)
}

async fn fetch_html(
    source: &impl Source,
    champion: &str,
    lane: Option<Role>,
    opponent: Option<&str>,
) -> Option<String> {
    let opponent = opponent.map(normalize_for_onetricks);
    source
        .onetricks_page(
            &normalize_for_onetricks(champion),
            lane.map(onetricks_role),
            opponent.as_deref(),
        )
        .await
        .ok()
}
