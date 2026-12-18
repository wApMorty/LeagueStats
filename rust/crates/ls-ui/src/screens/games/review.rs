//! L'après-partie en direct (`coaching.js`) : les décisions prises à l'arrivée d'un événement du pont,
//! en fonctions pures. La racine écoute, les écrans lisent.

use leptos::prelude::RwSignal;

/// La revue de la dernière partie capturée.
pub(crate) const REVIEW_PATH: &str = "/postgame";
/// L'écran de draft : un champ select en cours ne s'arrache pas.
const DRAFT_PATH: &str = "/draft";

/// La dernière partie dont la photo de rang vient d'être rangée, tenue par la racine : la revue ouverte
/// la lit, elle ne s'abonne pas elle-même.
#[derive(Clone, Copy)]
pub(crate) struct RankFeed(pub(crate) RwSignal<Option<i64>>);

/// Une partie vient d'être capturée : la fenêtre bascule-t-elle sur la revue (`game_captured`) ? Jamais
/// depuis la draft ; la revue reste alors à une entrée de navigation.
pub(crate) fn opens_review(path: &str) -> bool {
    path.trim_end_matches('/') != DRAFT_PATH
}

/// La photo de rang de `event` vient d'arriver : l'encart LP affiché est-il celui de cette partie
/// (`rank_captured`) ? Sinon, rien ne se relit.
pub(crate) fn reloads_lp(shown: Option<i64>, event: i64) -> bool {
    event != 0 && shown == Some(event)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_revue_s_ouvre_partout_sauf_depuis_la_draft() {
        for path in [
            "/",
            "/parties",
            "/parties/7",
            REVIEW_PATH,
            "/en-partie",
            "/pool",
        ] {
            assert!(opens_review(path), "{path}");
        }
        assert!(!opens_review("/draft"));
        assert!(!opens_review("/draft/"));
    }

    #[test]
    fn les_lp_d_une_autre_partie_ou_d_aucune_ne_relisent_rien() {
        assert!(reloads_lp(Some(7), 7));
        assert!(!reloads_lp(Some(7), 8));
        assert!(!reloads_lp(None, 7));
        assert!(!reloads_lp(Some(0), 0));
    }
}
