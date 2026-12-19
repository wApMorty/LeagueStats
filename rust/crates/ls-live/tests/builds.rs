//! Build de la draft : choix de la source, lectures partagées, refus gardés, délai borné.

#![allow(clippy::unwrap_used)]

mod common;

use std::sync::atomic::Ordering;

use common::{FakePages, fixtures, lolalytics_page, page_html, rune_styles};
use ls_domain::config::draft::LOADOUT_TIMEOUT_S;
use ls_domain::{ChampionId, Role};
use ls_draft::loadout::lolalytics::{Trees, rune_trees};
use ls_live::{Ask, Builds, Loaded};

const TOP: Option<Role> = Some(Role::Top);

fn trees() -> Trees {
    rune_trees(rune_styles().as_array().unwrap())
}

/// Yorick contre Aatrox, en haut.
fn yorick(trees: &Trees) -> Ask<'_> {
    Ask {
        champion: (ChampionId(83), "Yorick"),
        lane: TOP,
        opponent: Some((ChampionId(266), "Aatrox")),
        tier: "emerald_plus",
        trees,
    }
}

/// La page `OneTricks` d'une fixture, servie pour Yorick : le calcul ne lit pas le nom du champion.
fn onetricks(name: &str) -> String {
    let text = std::fs::read_to_string(fixtures().join(name)).unwrap();
    page_html(serde_json::from_str(&text).unwrap())
}

fn with_onetricks(source: &FakePages, duel: bool) {
    source.set(
        "Yorick",
        None,
        onetricks("onetricks_tabs_malphite_top.json"),
    );
    if duel {
        let page = onetricks("onetricks_tabs_malphite_top_vs_nasus.json");
        source.set("Yorick", Some("Aatrox"), page);
    }
}

fn with_lolalytics(source: &FakePages, duel: bool) {
    source.set_stats("yorick", None, &lolalytics_page("yorick"));
    if duel {
        let page = lolalytics_page("yorick_vs_aatrox");
        source.set_stats("yorick", Some("aatrox"), &page);
    }
}

/// Source et présence du duel.
fn origin(loaded: &Loaded) -> (&'static str, bool) {
    (loaded.pages.source(), loaded.pages.has_duel())
}

#[tokio::test]
async fn deux_demandes_simultanees_de_la_meme_page_ne_font_qu_une_lecture() {
    let (builds, source) = (Builds::default(), FakePages::default());
    with_onetricks(&source, false);
    let ask = || builds.page(&source, "Yorick", TOP, None);
    let (first, second) = tokio::join!(ask(), ask());
    assert_eq!(first.unwrap(), second.unwrap());
    assert_eq!(source.take_asked().len(), 1);
}

#[tokio::test]
async fn onetricks_repond_lolalytics_n_est_pas_appele() {
    let (builds, source, trees) = (Builds::default(), FakePages::default(), trees());
    with_onetricks(&source, true);
    with_lolalytics(&source, true);
    let loaded = builds.load(&source, &yorick(&trees)).await.unwrap();
    assert_eq!(origin(&loaded), ("onetricks", true));
    assert!(source.take_stats_asked().is_empty());
}

#[tokio::test]
async fn le_duel_refuse_fait_basculer_toute_la_build() {
    let (builds, source, trees) = (Builds::default(), FakePages::default(), trees());
    with_onetricks(&source, false);
    with_lolalytics(&source, true);
    let loaded = builds.load(&source, &yorick(&trees)).await.unwrap();
    assert_eq!(origin(&loaded), ("lolalytics", true));
    assert_eq!(loaded.build.perks[0], 8010);
    // Sans vis-à-vis, la page générale d'OneTricks suffit.
    let ask = Ask {
        opponent: None,
        ..yorick(&trees)
    };
    let loaded = builds.load(&source, &ask).await.unwrap();
    assert_eq!(origin(&loaded), ("onetricks", false));
}

#[tokio::test]
async fn sans_duel_nulle_part_la_build_generale_reste() {
    let (builds, source, trees) = (Builds::default(), FakePages::default(), trees());
    with_lolalytics(&source, false);
    let loaded = builds.load(&source, &yorick(&trees)).await.unwrap();
    assert_eq!(origin(&loaded), ("lolalytics", false));
    assert_eq!(loaded.build.perks[0], 8437);
    // OneTricks prime s'il a lui aussi la page générale.
    builds.forget_refusals();
    with_onetricks(&source, false);
    let loaded = builds.load(&source, &yorick(&trees)).await.unwrap();
    assert_eq!(origin(&loaded), ("onetricks", false));
}

#[tokio::test]
async fn un_refus_est_garde_jusqu_a_la_draft_suivante() {
    let (builds, source, trees) = (Builds::default(), FakePages::default(), trees());
    assert!(builds.load(&source, &yorick(&trees)).await.is_none());
    assert_eq!(source.take_asked(), [("Yorick".to_owned(), None)]);
    with_onetricks(&source, true);
    assert!(builds.load(&source, &yorick(&trees)).await.is_none());
    assert!(source.take_asked().is_empty());
    builds.forget_refusals();
    let loaded = builds.load(&source, &yorick(&trees)).await.unwrap();
    assert_eq!(origin(&loaded), ("onetricks", true));
    // Les pages lues, elles, restent.
    source.take_asked();
    builds.forget_refusals();
    builds.load(&source, &yorick(&trees)).await.unwrap();
    assert!(source.take_asked().is_empty());
}

#[tokio::test(start_paused = true)]
async fn le_delai_est_borne_et_un_refus_n_attend_pas() {
    let (builds, source, trees) = (Builds::default(), FakePages::default(), trees());
    with_lolalytics(&source, true);
    let start = tokio::time::Instant::now();
    assert!(builds.load(&source, &yorick(&trees)).await.is_some());
    assert!(start.elapsed().is_zero());

    // Rien ne répond : un délai pour OneTricks, un pour les deux pages LoLalytics ensemble.
    let builds = Builds::default();
    source.hanging.store(true, Ordering::SeqCst);
    assert!(builds.load(&source, &yorick(&trees)).await.is_none());
    let waited = start.elapsed().as_secs_f64();
    assert!((waited - 2.0 * LOADOUT_TIMEOUT_S).abs() < 0.1, "{waited}");
}
