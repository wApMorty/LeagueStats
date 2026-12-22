//! Régressions du scrape. Hermétique : aucune requête réseau.

#![allow(clippy::unwrap_used)]

use ls_domain::config::draft::LOADOUT_USER_AGENT;
use ls_domain::{ChampionId, Role};
use ls_scrape::onetricks::{onetricks_request, onetricks_url};
use ls_scrape::qwik::parse_build_stats;

/// Régression 2026-12-18 : les pages `OneTricks` répondaient 429 à l'application Rust, qui n'envoyait
/// pas le `User-Agent` de la draft Python. La requête doit le porter.
#[test]
fn requete_onetricks_porte_le_user_agent_de_la_draft() {
    let client = reqwest::Client::new();
    let url = onetricks_url("Yorick", Some("top"), None);
    let request = onetricks_request(&client, &url).build().unwrap();
    assert_eq!(
        request.headers().get(reqwest::header::USER_AGENT).unwrap(),
        LOADOUT_USER_AGENT
    );
}

/// Régression 2026-12-19 : la page de duel Yorick contre Tristana ne porte pas la clé `item5` (aucune
/// donnée pour le 5e objet). Le décodage rejetait toute la page (« champ « item5 » absent »), la build
/// tombait sur la générale. Absente, la clé n'a aucune ligne ; le reste de la page se lit.
#[test]
fn duel_sans_cinquieme_objet_se_lit() {
    let html = include_str!("fixtures/lolalytics_ambessa_vs_renekton.html");
    let key = "\"item5\":\"";
    let start = html.find(key).unwrap();
    let mut end = start + key.len() + html[start + key.len()..].find('"').unwrap() + 1;
    if html[end..].starts_with(',') {
        end += 1;
    }
    let page = format!("{}{}", &html[..start], &html[end..]);
    let stats = parse_build_stats(&page, ChampionId(799), Role::Top, Some(ChampionId(58))).unwrap();
    assert!(stats.items[4].is_empty());
    assert_eq!(stats.games, 7_384);
}
