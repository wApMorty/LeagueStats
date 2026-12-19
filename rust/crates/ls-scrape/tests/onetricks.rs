//! Page `OneTricks` : décodage du `__NEXT_DATA__` sur une page synthétique, URL, et `fetch_page` par
//! une source factice.

#![allow(clippy::unwrap_used)]

use std::sync::Mutex;

use ls_domain::Role;
use ls_scrape::ScrapeError;
use ls_scrape::onetricks::{decode_next_data, fetch_page, onetricks_url, read_page_value};
use ls_scrape::source::Source;

const PAGE: &str = include_str!("fixtures/onetricks_page.html");

/// Appel reçu : champion, poste, adversaire.
type Seen = (String, Option<String>, Option<String>);

/// Source qui ne sert que `onetricks_page` : note les paramètres reçus, rend `body` ou une erreur.
struct Fake {
    body: Option<String>,
    seen: Mutex<Vec<Seen>>,
}

impl Source for Fake {
    async fn ddragon(&self) -> Result<String, ScrapeError> {
        Err(ScrapeError::Stopped)
    }

    async fn build_page(&self, _: &str, _: Option<Role>, _: &str) -> Result<String, ScrapeError> {
        Err(ScrapeError::Stopped)
    }

    async fn team(&self, _: &str, _: Role, _: &str) -> Result<String, ScrapeError> {
        Err(ScrapeError::Stopped)
    }

    async fn onetricks_page(
        &self,
        champion: &str,
        role: Option<&str>,
        matchup: Option<&str>,
    ) -> Result<String, ScrapeError> {
        self.seen.lock().unwrap().push((
            champion.to_owned(),
            role.map(str::to_owned),
            matchup.map(str::to_owned),
        ));
        self.body
            .clone()
            .ok_or_else(|| ScrapeError::Decode("hors ligne".to_owned()))
    }
}

fn fake(body: Option<&str>) -> Fake {
    Fake {
        body: body.map(str::to_owned),
        seen: Mutex::default(),
    }
}

#[test]
fn decode_page_synthetique() {
    let page = decode_next_data(PAGE).unwrap();
    // la chaîne « mal formée » est ignorée, les deux parties restent
    assert_eq!(page.match_history.len(), 2);
    let first = &page.match_history[0];
    let roles = first.game_roles.as_ref().unwrap();
    assert_eq!(roles.player_role.as_deref(), Some("top"));
    assert_eq!((roles.gd15, roles.exp15), (Some(320.0), Some(-45.0)));
    let details = first.details.as_ref().unwrap();
    assert_eq!(details.game_duration, Some(1800.0));
    let stats = details
        .player_data
        .as_ref()
        .unwrap()
        .stats
        .as_ref()
        .unwrap();
    assert_eq!((stats.cs, stats.deaths), (Some(240.0), Some(3.0)));
    // gd15 nul : champ vide
    assert_eq!(
        page.match_history[1].game_roles.as_ref().unwrap().gd15,
        None
    );
}

#[test]
fn decode_sans_balise_ou_mal_forme() {
    assert!(decode_next_data("<html><body>rien</body></html>").is_none());
    let sans_fin = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{}}"#;
    assert!(decode_next_data(sans_fin).is_none());
    let sans_props = r#"<script id="__NEXT_DATA__">{"props":{}}</script>"#;
    assert!(decode_next_data(sans_props).is_none());
    let json_casse = r#"<script id="__NEXT_DATA__">{"props"</script>"#;
    assert!(decode_next_data(json_casse).is_none());
}

#[test]
fn url_avec_et_sans_parametres() {
    assert_eq!(
        onetricks_url("Olaf", None, None),
        "https://www.onetricks.gg/champions/builds/Olaf"
    );
    assert_eq!(
        onetricks_url("Olaf", Some("mid"), Some("Ahri")),
        "https://www.onetricks.gg/champions/builds/Olaf?role=mid&matchup=Ahri"
    );
}

#[tokio::test]
async fn fetch_page_normalise_les_noms_et_le_poste() {
    let source = fake(Some(PAGE));
    let page = fetch_page(&source, "Lee Sin", Some(Role::Support), Some("Kai'Sa")).await;
    assert_eq!(page.unwrap().match_history.len(), 2);
    assert_eq!(
        *source.seen.lock().unwrap(),
        vec![(
            "LeeSin".to_owned(),
            Some("supp".to_owned()),
            Some("Kaisa".to_owned())
        )]
    );
    let source = fake(Some(PAGE));
    fetch_page(&source, "Olaf", None, None).await.unwrap();
    assert_eq!(
        *source.seen.lock().unwrap(),
        vec![("Olaf".to_owned(), None, None)]
    );
}

#[tokio::test]
async fn fetch_page_rend_none_sur_erreur_ou_page_inattendue() {
    assert!(
        fetch_page(&fake(None), "Olaf", Some(Role::Top), None)
            .await
            .is_none()
    );
    assert!(
        fetch_page(&fake(Some("<html></html>")), "Olaf", Some(Role::Top), None)
            .await
            .is_none()
    );
}

/// Source qui refuse : le contrôle anti-bot d'`OneTricks` répond 429.
struct Refusing;

impl Source for Refusing {
    async fn ddragon(&self) -> Result<String, ScrapeError> {
        Err(ScrapeError::Stopped)
    }

    async fn build_page(&self, _: &str, _: Option<Role>, _: &str) -> Result<String, ScrapeError> {
        Err(ScrapeError::Stopped)
    }

    async fn team(&self, _: &str, _: Role, _: &str) -> Result<String, ScrapeError> {
        Err(ScrapeError::Stopped)
    }

    async fn onetricks_page(
        &self,
        _: &str,
        _: Option<&str>,
        _: Option<&str>,
    ) -> Result<String, ScrapeError> {
        Err(ScrapeError::Status {
            url: "https://www.onetricks.gg/champions/builds/Olaf".to_owned(),
            status: 429,
        })
    }
}

#[tokio::test]
async fn read_page_value_garde_la_cause_de_l_echec() {
    let top = Some(Role::Top);
    let refused = read_page_value(&Refusing, "Olaf", top, None).await;
    assert!(matches!(
        refused.unwrap_err(),
        ScrapeError::Status { status: 429, .. }
    ));
    let unreadable = read_page_value(&fake(Some("<html></html>")), "Olaf", top, None).await;
    assert!(matches!(unreadable.unwrap_err(), ScrapeError::Decode(_)));
    let page = read_page_value(&fake(Some(PAGE)), "Olaf", top, None).await;
    assert!(page.unwrap().is_object());
}
