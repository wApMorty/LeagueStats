//! Pages de build `LoLalytics` lues pendant la draft, en repli d'`OneTricks` : URL et lecture par une
//! [`Source`], générale ou contre un adversaire.

use ls_domain::champion_name::normalize_for_url;
use ls_domain::lolalytics::BuildStats;
use ls_domain::{ChampionId, Role};

use crate::error::ScrapeError;
use crate::qwik::parse_build_stats;
use crate::source::{Source, build_page_url};

/// URL de la page de build de `slug` à `lane`, face à `opponent` au même poste si donné. Sans `vslane`,
/// la page montrerait l'adversaire à son poste habituel.
#[must_use]
pub fn stats_page_url(slug: &str, lane: Role, opponent: Option<&str>, tier: &str) -> String {
    match opponent {
        None => build_page_url(slug, Some(lane), tier),
        Some(opponent) => {
            let champion = format!("{slug}/vs/{opponent}");
            let general = build_page_url(&champion, Some(lane), tier);
            format!("{general}&vslane={lane}")
        }
    }
}

/// Pick rates de `champion` (identifiant et nom brut) à `lane`, face à `opponent` si donné.
///
/// # Errors
///
/// `Http` ou `Status` si la page n'est pas servie, `Decode` si elle est illisible ou si ce n'est pas
/// celle demandée.
pub async fn read_build_stats(
    source: &impl Source,
    champion: (ChampionId, &str),
    lane: Role,
    opponent: Option<(ChampionId, &str)>,
    tier: &str,
) -> Result<BuildStats, ScrapeError> {
    let versus = opponent.map(|(_, name)| normalize_for_url(name));
    let slug = normalize_for_url(champion.1);
    let html = source
        .stats_page(&slug, lane, versus.as_deref(), tier)
        .await?;
    parse_build_stats(&html, champion.0, lane, opponent.map(|(id, _)| id))
}
