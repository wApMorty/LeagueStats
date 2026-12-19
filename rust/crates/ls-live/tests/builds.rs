//! Pages de build partagées entre la boucle et l'écran.

#![allow(clippy::unwrap_used)]

mod common;

use common::{FakePages, page_html};
use ls_domain::Role;
use ls_live::Builds;
use serde_json::json;

const TOP: Option<Role> = Some(Role::Top);

/// Une page `OneTricks` qui passe la réduction.
fn page() -> String {
    page_html(json!({"firstItemStats": {"all": {}}, "patchStats": {"all": 12}}))
}

#[tokio::test]
async fn deux_demandes_simultanees_de_la_meme_page_ne_font_qu_une_lecture() {
    let (builds, source) = (Builds::default(), FakePages::default());
    source.set("Olaf", None, page());
    let ask = || builds.page(&source, "Olaf", TOP, None);
    let (first, second) = tokio::join!(ask(), ask());
    assert_eq!(first.unwrap()["patchStats"]["all"], 12);
    assert!(second.is_some());
    assert_eq!(source.take_asked().len(), 1);
}
