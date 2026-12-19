//! Pages de build `LoLalytics` lues pendant la draft : URL, un seul essai, page de la bonne lane.

#![allow(clippy::unwrap_used)]

use std::sync::Mutex;

use ls_domain::{ChampionId, Role};
use ls_scrape::ScrapeError;
use ls_scrape::lolalytics::{read_build_stats, stats_page_url};
use ls_scrape::source::Source;
use serde_json::Value;

const YORICK: (ChampionId, &str) = (ChampionId(83), "Yorick");
const AATROX: (ChampionId, &str) = (ChampionId(266), "Aatrox");
const DUEL: &str = include_str!("fixtures/lolalytics_yorick_vs_aatrox.html");

/// Appel reçu : slug, poste, slug de l'adversaire, palier.
type Seen = (String, Role, Option<String>, String);

/// Source qui ne sert que `stats_page` : note les paramètres reçus, rend `body` ou un refus.
struct Fake {
    body: Option<String>,
    seen: Mutex<Vec<Seen>>,
}

impl Fake {
    fn new(body: Option<&str>) -> Self {
        Self {
            body: body.map(str::to_owned),
            seen: Mutex::default(),
        }
    }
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

    async fn stats_page(
        &self,
        slug: &str,
        lane: Role,
        opponent: Option<&str>,
        tier: &str,
    ) -> Result<String, ScrapeError> {
        self.seen.lock().unwrap().push((
            slug.to_owned(),
            lane,
            opponent.map(str::to_owned),
            tier.to_owned(),
        ));
        self.body.clone().ok_or_else(|| ScrapeError::Status {
            url: String::new(),
            status: 503,
        })
    }
}

#[test]
fn url_generale_et_du_duel() {
    assert_eq!(
        stats_page_url("yorick", Role::Top, None, "emerald_plus"),
        "https://lolalytics.com/lol/yorick/build/?lane=top&tier=emerald_plus&patch=14"
    );
    // Sans `vslane`, la page montre l'adversaire à son poste habituel (Vayne bot).
    assert_eq!(
        stats_page_url("yorick", Role::Top, Some("vayne"), "emerald_plus"),
        "https://lolalytics.com/lol/yorick/vs/vayne/build/?lane=top&tier=emerald_plus&patch=14&vslane=top"
    );
}

#[tokio::test]
async fn la_page_du_duel_se_lit_avec_les_noms_normalises() {
    let source = Fake::new(Some(DUEL));
    let stats = read_build_stats(&source, YORICK, Role::Top, Some(AATROX), "emerald_plus").await;
    assert_eq!(stats.unwrap().games, 2_534);
    let asked = (
        "yorick".to_owned(),
        Role::Top,
        Some("aatrox".to_owned()),
        "emerald_plus".to_owned(),
    );
    assert_eq!(*source.seen.lock().unwrap(), [asked]);
}

#[tokio::test]
async fn un_refus_garde_sa_cause_et_n_est_pas_retente() {
    let source = Fake::new(None);
    let refused = read_build_stats(&source, YORICK, Role::Top, None, "emerald_plus").await;
    assert!(matches!(
        refused.unwrap_err(),
        ScrapeError::Status { status: 503, .. }
    ));
    assert_eq!(source.seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn un_adversaire_montre_a_un_autre_poste_est_refuse() {
    // La même page, dont l'en-tête dit Aatrox au poste bot.
    let start = DUEL.find('{').unwrap();
    let end = DUEL.rfind("</script>").unwrap();
    let mut state: Value = serde_json::from_str(&DUEL[start..end]).unwrap();
    let objs = state["objs"].as_array_mut().unwrap();
    let bottom = objs.len();
    objs.push("bottom".into());
    let header = objs.iter_mut().find(|obj| obj.get("vsLane").is_some());
    header.unwrap()["vsLane"] = base36(bottom).into();
    let moved = format!("{}{state}{}", &DUEL[..start], &DUEL[end..]);
    let source = Fake::new(Some(&moved));
    let read = read_build_stats(&source, YORICK, Role::Top, Some(AATROX), "emerald_plus").await;
    let error = read.unwrap_err();
    assert!(error.to_string().contains("bottom"), "{error}");
}

/// Référence Qwik d'un index de `objs`.
fn base36(mut index: usize) -> String {
    let mut digits = Vec::new();
    while index > 0 {
        digits.push(char::from_digit(u32::try_from(index % 36).unwrap(), 36).unwrap());
        index /= 36;
    }
    digits.iter().rev().collect()
}
