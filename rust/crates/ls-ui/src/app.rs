//! Racine de l'application : état partagé, événements, routeur.

use leptos::prelude::*;
use leptos_router::components::Router;
use ls_domain::config::client::MOTION_DEFAULT;
use ls_domain::view::StageView;

use crate::api;
use crate::screens::{DraftFeed, closed};
use crate::shell::{MotionMode, Shell, Status};

/// L'application entière.
///
/// C'est ici, et nulle part ailleurs, que les événements de l'application sont écoutés : une seule
/// écoute par sujet pour toute la vie de la page.
#[component]
pub fn App() -> impl IntoView {
    let status = RwSignal::new(closed());
    let motion = RwSignal::new(MOTION_DEFAULT.to_owned());
    provide_context(Status(status));
    provide_context(MotionMode(motion));
    // La dernière scène de draft reçue : l'écran de draft la lit, il ne s'abonne pas lui-même.
    let draft = RwSignal::new(None::<StageView>);
    provide_context(DraftFeed(draft));
    api::on_draft(move |stage| draft.set(Some(stage)));

    // Un événement arrivé avant la première lecture est plus récent qu'elle.
    let heard = StoredValue::new(false);
    api::on_phase(move |phase| {
        heard.set_value(true);
        status.set(phase);
    });
    leptos::task::spawn_local(async move {
        match api::client_status().await {
            Ok(phase) if !heard.get_value() => status.set(phase),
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
