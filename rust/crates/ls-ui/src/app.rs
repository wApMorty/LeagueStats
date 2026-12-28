//! Racine de l'application : état partagé, événements, routeur.

use leptos::prelude::*;
use leptos_router::components::Router;
use ls_domain::config::client::MOTION_DEFAULT;
use ls_domain::view::{DataView, IngameView, StageView};

use crate::screens::{
    AlertFeed, AutoOpened, ChampSelect, DraftFeed, IngameFeed, LcuFeed, Overlay, REVIEW_PATH,
    RankFeed, ScrapeFeed, closed, opens_review,
};
use crate::shell::{MotionMode, Shell, Status, ThemeMode, page_theme};
use crate::{api, transition};

/// Écran de la partie en cours.
const INGAME_PATH: &str = "/en-partie";

/// La phase passe de la draft à la partie, ailleurs que sur l'écran de la partie : l'écran « En partie »
/// s'ouvre (`watchPhase` de `found.js`). Le premier événement vu n'a pas de précédent : jamais
/// d'arrachage d'une page ouverte en pleine partie.
fn switch_to_game(last: Option<&str>, kind: &str, path: &str) -> bool {
    last == Some("draft") && kind == "game" && path != INGAME_PATH
}

/// Une draft commence ou finit entre la dernière scène reçue et `next`.
fn turns(last: Option<&StageView>, next: &StageView) -> bool {
    last.is_some_and(|last| last.stage().is_some()) != next.stage().is_some()
}

/// Page de la fenêtre de l'overlay.
const OVERLAY_PATH: &str = "/overlay";

/// La page est-elle celle de l'overlay ? Elle n'a ni coque ni routeur.
fn is_overlay(path: &str) -> bool {
    path.trim_end_matches('/') == OVERLAY_PATH
}

/// L'application entière : l'overlay seul à son adresse, le client partout ailleurs.
#[component]
pub fn App() -> impl IntoView {
    let path = web_sys::window()
        .and_then(|window| window.location().pathname().ok())
        .unwrap_or_default();
    if is_overlay(&path) {
        view! { <Overlay /> }.into_any()
    } else {
        view! { <Client /> }.into_any()
    }
}

/// Le client entier.
///
/// C'est ici, et nulle part ailleurs, que les événements de l'application sont écoutés : une seule
/// écoute par sujet pour toute la vie de la page.
#[component]
fn Client() -> impl IntoView {
    let status = RwSignal::new(closed());
    let motion = RwSignal::new(MOTION_DEFAULT.to_owned());
    provide_context(Status(status));
    provide_context(MotionMode(motion));
    provide_context(ThemeMode(RwSignal::new(page_theme().to_owned())));
    // La dernière scène de draft reçue : l'écran de draft la lit, il ne s'abonne pas lui-même.
    let draft = RwSignal::new(None::<StageView>);
    provide_context(DraftFeed(draft));
    provide_context(AutoOpened(StoredValue::new(false)));
    // La dernière alerte du Live Coach, montrée sur l'écran de draft. D'une draft à l'autre, elle s'efface.
    let alert = RwSignal::new(None::<String>);
    provide_context(AlertFeed(alert));
    api::on_alert(move |message| alert.set(Some(message)));
    api::on_draft(move |stage| {
        if draft.with_untracked(|last| turns(last.as_ref(), &stage)) {
            alert.set(None);
        }
        draft.set(Some(stage));
    });
    // La dernière vue de l'écran « En partie », et la dernière ressource du client `LoL` qui a changé.
    let ingame = RwSignal::new(None::<IngameView>);
    provide_context(IngameFeed(ingame));
    api::on_ingame(move |view| ingame.set(Some(view)));
    let lcu = RwSignal::new(String::new());
    provide_context(LcuFeed(lcu));
    api::on_lcu(move |uri| lcu.set(uri));
    // La dernière vue de la mise à jour des données : l'écran Données, le bandeau de la draft et la
    // fermeture de la fenêtre la lisent.
    let scrape = RwSignal::new(None::<DataView>);
    provide_context(ScrapeFeed(scrape));
    api::on_scrape(move |view| scrape.set(Some(view)));
    provide_context(ChampSelect(RwSignal::new(false)));
    // Une partie vient d'être capturée : la fenêtre bascule sur sa revue, sauf en pleine draft. La photo de
    // rang arrive parfois après : la revue ouverte relit son encart LP.
    api::on_game_captured(|_| {
        let here = web_sys::window()
            .and_then(|window| window.location().pathname().ok())
            .unwrap_or_default();
        if opens_review(&here) {
            transition::go(REVIEW_PATH);
        }
    });
    let rank = RwSignal::new(None::<i64>);
    provide_context(RankFeed(rank));
    api::on_rank_captured(move |game_id| rank.set(Some(game_id)));

    // Un événement arrivé avant la première lecture est plus récent qu'elle.
    let heard = StoredValue::new(false);
    let last_kind = StoredValue::new(None::<String>);
    api::on_phase(move |phase| {
        heard.set_value(true);
        let here = web_sys::window()
            .and_then(|window| window.location().pathname().ok())
            .unwrap_or_default();
        let switching =
            last_kind.with_value(|last| switch_to_game(last.as_deref(), &phase.kind, &here));
        last_kind.set_value(Some(phase.kind.clone()));
        status.set(phase);
        if switching {
            transition::go(INGAME_PATH);
        }
    });
    leptos::task::spawn_local(async move {
        match api::client_status().await {
            Ok(phase) if !heard.get_value() => {
                last_kind.set_value(Some(phase.kind.clone()));
                status.set(phase);
            }
            Ok(_) => {}
            Err(refusal) => leptos::logging::error!("{}", refusal.message),
        }
        match api::get_motion().await {
            Ok(mode) => motion.set(mode),
            Err(refusal) => leptos::logging::error!("{}", refusal.message),
        }
    });

    view! {
        <Router>
            <Shell />
        </Router>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_overlay_n_a_que_sa_propre_adresse() {
        assert!(is_overlay("/overlay"));
        assert!(is_overlay("/overlay/"));
        for path in ["", "/", "/en-partie", "/overlay2", "/x/overlay"] {
            assert!(!is_overlay(path), "{path}");
        }
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn une_alerte_tient_la_draft_et_s_efface_a_la_suivante() {
        let scene: serde_json::Value =
            serde_json::from_str(include_str!("../demo/draft-lock.json")).unwrap();
        let running: StageView =
            serde_json::from_value(scene["commands"]["draft_view"].clone()).unwrap();
        let empty: StageView = serde_json::from_value(serde_json::json!({"empty": true})).unwrap();
        assert!(running.stage().is_some() && empty.stage().is_none());
        assert!(!turns(Some(&running), &running));
        assert!(turns(Some(&running), &empty));
        assert!(turns(Some(&empty), &running) && turns(None, &running));
        assert!(!turns(None, &empty));
        // Le texte que la racine reçoit dans la scène de démonstration.
        let alert = scene["events"]["alert"].as_str().unwrap();
        assert!(alert.contains("OneTricks") && alert.contains("LoLalytics"));
    }

    #[test]
    fn l_ecran_en_partie_s_ouvre_au_passage_de_la_draft_a_la_partie_seulement() {
        assert!(switch_to_game(Some("draft"), "game", "/"));
        assert!(switch_to_game(Some("draft"), "game", "/draft"));
        // Déjà sur l'écran, ou premier événement vu, ou autre passage : la page ne change pas.
        assert!(!switch_to_game(Some("draft"), "game", INGAME_PATH));
        assert!(!switch_to_game(None, "game", "/"));
        assert!(!switch_to_game(Some("queue"), "game", "/"));
        assert!(!switch_to_game(Some("game"), "post", "/"));
        assert!(!switch_to_game(Some("draft"), "draft", "/"));
    }
}
