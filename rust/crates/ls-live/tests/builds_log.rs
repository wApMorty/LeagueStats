//! Journal du chargement de la build : chaque échec dit son site et sa cause.

#![allow(clippy::unwrap_used)]

mod common;

use std::sync::{Arc, Mutex};

use common::{FakePages, lolalytics_page, page_html, rune_styles};
use ls_domain::{ChampionId, Role};
use ls_draft::loadout::lolalytics::{Trees, rune_trees};
use ls_live::{Ask, Builds};

/// Yorick contre Aatrox, en haut.
fn yorick(trees: &Trees) -> Ask<'_> {
    Ask {
        champion: (ChampionId(83), "Yorick"),
        lane: Some(Role::Top),
        opponent: Some((ChampionId(266), "Aatrox")),
        tier: "emerald_plus",
        trees,
    }
}

/// Journal gardé en mémoire.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Log {
    fn take(&self) -> String {
        String::from_utf8(std::mem::take(&mut self.0.lock().unwrap())).unwrap()
    }
}

/// Un seul test dans ce fichier : le filtre de `tracing` est global, un test voisin sans journal peut
/// faire taire celui-ci.
///
/// Une page lue mais inutilisable se tait autant qu'un refus si sa cause n'est pas dite.
#[tokio::test]
async fn une_build_incalculable_dit_sa_cause_et_son_site_au_journal() {
    let log = Log::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let _guard = tracing_subscriber::util::SubscriberInitExt::set_default(subscriber);
    let source = FakePages::default();
    source.set_stats("yorick", None, &lolalytics_page("yorick"));
    let duel = lolalytics_page("yorick_vs_aatrox");
    source.set_stats("yorick", Some("aatrox"), &duel);

    // Le client ne donne pas ses arbres de runes.
    let none = Trees::new();
    let loaded = Builds::default().load(&source, &yorick(&none)).await;
    assert!(loaded.is_none());
    let text = log.take();
    assert!(
        text.contains("LoLalytics, page de Yorick : build incalculable"),
        "{text}"
    );

    // Sans poste, LoLalytics n'est pas lu.
    let trees = rune_trees(rune_styles().as_array().unwrap());
    let ask = Ask {
        lane: None,
        ..yorick(&trees)
    };
    assert!(Builds::default().load(&source, &ask).await.is_none());
    let text = log.take();
    assert!(
        text.contains("LoLalytics, page de Yorick : poste inconnu"),
        "{text}"
    );

    // Page OneTricks servie, mais vide : le repli prend la main, et la cause est dite.
    let empty = serde_json::json!({"firstItemStats": {"all": {}}, "patchStats": {"all": 12}});
    source.set("Yorick", None, page_html(empty));
    let loaded = Builds::default().load(&source, &yorick(&trees)).await;
    assert_eq!(loaded.unwrap().pages.source(), "lolalytics");
    let text = log.take();
    assert!(
        text.contains("OneTricks, page de Yorick : build incalculable"),
        "{text}"
    );
}
