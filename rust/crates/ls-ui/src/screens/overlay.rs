//! La page de l'overlay (`src/winprob/overlay.py`) : une ligne de texte blanc sur fond transparent, dans
//! la fenêtre `overlay` de l'application. Elle se nourrit de la vue « En partie » (commande puis sujet
//! `ingame`, comme l'écran) et se ferme à la fin de la partie.

use leptos::prelude::*;
use ls_domain::config::client::OVERLAY_FONT_SIZE;
use ls_domain::view::IngameView;

use crate::api;

/// Le texte tant que la partie n'est pas là.
const WAITING: &str = "Win chance : en attente de la partie";

/// Le texte de l'overlay (`text` du Python) : la win chance en %, et sa variation de la dernière minute.
fn overlay_text(view: Option<&IngameView>) -> String {
    match view {
        Some(IngameView::Live(live)) if live.model_missing => {
            "Win chance : pas de modèle entraîné".to_owned()
        }
        Some(IngameView::Live(live)) => live.p.map_or_else(
            || WAITING.to_owned(),
            |p| {
                let trend = live
                    .delta
                    .map(|delta| format!("  ({delta:+} pts / min)"))
                    .unwrap_or_default();
                format!("Win chance {p} %{trend}")
            },
        ),
        _ => WAITING.to_owned(),
    }
}

/// La partie est-elle en cours ?
fn playing(view: &IngameView) -> bool {
    matches!(view, IngameView::Live(live) if live.state == "live")
}

/// Fin de partie : après avoir vu une partie en cours, une partie finie ou absente ferme la fenêtre.
/// Ouvert sur une partie déjà finie ou absente, l'overlay reste.
fn should_close(seen_playing: bool, view: &IngameView) -> bool {
    seen_playing && !playing(view)
}

/// L'overlay.
#[component]
pub(crate) fn Overlay() -> impl IntoView {
    let text = RwSignal::new(overlay_text(None));
    let seen = StoredValue::new(false);
    let heard = StoredValue::new(false);
    let show = move |view: IngameView| {
        if text.is_disposed() {
            return;
        }
        if should_close(seen.get_value(), &view) {
            leptos::task::spawn_local(async {
                if let Err(refusal) = api::close().await {
                    leptos::logging::error!("{}", refusal.message);
                }
            });
        }
        if playing(&view) {
            seen.set_value(true);
        }
        text.set(overlay_text(Some(&view)));
    };
    api::on_ingame(move |view| {
        heard.set_value(true);
        show(view);
    });
    leptos::task::spawn_local(async move {
        let read = api::ingame_view().await;
        if text.is_disposed() {
            return;
        }
        match read {
            Ok(view) if !heard.get_value() => show(view),
            Ok(_) => {}
            Err(refusal) => leptos::logging::error!("{}", refusal.message),
        }
    });
    view! {
        // `color-scheme: dark` de `style.css` ferait peindre un fond sombre opaque sous la page.
        <style>":root { color-scheme: normal; } html, body { background: transparent; }"</style>
        <p
            id="overlay-text"
            style=format!(
                "margin: 0; color: white; white-space: pre; font: bold {OVERLAY_FONT_SIZE}pt 'Segoe UI', sans-serif;",
            )
        >
            {move || text.get()}
        </p>
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_domain::view::{IngameIdle, IngameLive};
    use serde_json::Value;

    use super::*;

    /// La partie de la scène de démo, retouchée.
    fn live(state: &str, p: Option<i64>, delta: Option<i64>, model_missing: bool) -> IngameView {
        let scene: Value = serde_json::from_str(include_str!("../../demo/en-partie.json")).unwrap();
        let mut view: IngameLive =
            serde_json::from_value(scene["commands"]["ingame"].clone()).unwrap();
        view.state = state.to_owned();
        (view.p, view.delta, view.model_missing) = (p, delta, model_missing);
        IngameView::Live(Box::new(view))
    }

    fn idle() -> IngameView {
        IngameView::Idle(Box::new(IngameIdle {
            state: "idle".to_owned(),
            train_command: String::new(),
            analysis: None,
            plan: None,
        }))
    }

    #[test]
    fn le_texte_dit_la_win_chance_et_sa_variation() {
        let said = |p, delta| overlay_text(Some(&live("live", p, delta, false)));
        assert_eq!(said(Some(54), Some(3)), "Win chance 54 %  (+3 pts / min)");
        assert_eq!(said(Some(46), Some(-2)), "Win chance 46 %  (-2 pts / min)");
        assert_eq!(said(Some(50), Some(0)), "Win chance 50 %  (+0 pts / min)");
        assert_eq!(said(Some(54), None), "Win chance 54 %");
    }

    #[test]
    fn le_texte_attend_la_partie_ou_dit_qu_il_n_y_a_pas_de_modele() {
        assert_eq!(overlay_text(None), WAITING);
        assert_eq!(overlay_text(Some(&idle())), WAITING);
        assert_eq!(
            overlay_text(Some(&live("live", None, None, false))),
            WAITING
        );
        assert_eq!(
            overlay_text(Some(&live("live", None, None, true))),
            "Win chance : pas de modèle entraîné"
        );
    }

    #[test]
    fn la_fenetre_se_ferme_a_la_fin_d_une_partie_vue_en_cours_seulement() {
        let (running, over) = (
            live("live", Some(54), Some(3), false),
            live("ended", Some(54), Some(3), false),
        );
        // Une partie vue en cours, puis finie ou disparue : fermée.
        assert!(should_close(true, &over));
        assert!(should_close(true, &idle()));
        assert!(!should_close(true, &running));
        // Ouvert sur une partie finie ou absente : elle reste.
        assert!(!should_close(false, &over));
        assert!(!should_close(false, &idle()));
        assert!(!should_close(false, &running));
    }
}
