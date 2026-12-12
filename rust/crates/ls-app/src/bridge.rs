//! Pont de la boucle du Live Coach vers les écrans (`bus.py` et le flux `SSE` du client Python).
//!
//! Chaque sujet porte la vue prête à dessiner : l'écran n'a pas de seconde requête à faire. Une page
//! ouverte en cours de route lit le même état par sa commande.

use std::sync::Arc;

use futures::StreamExt as _;
use ls_live::{Event, Shared};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

use crate::state::status_of;

/// Phase de jeu : un [`ls_domain::view::ClientStatus`].
const PHASE: &str = "phase";
/// Alerte à montrer : son texte.
const ALERT: &str = "alert";
/// Ressource du client `LoL` qui vient de changer : son `URI`.
const LCU: &str = "lcu";

/// Publie un sujet et sa charge.
pub(crate) trait Emit: Fn(&'static str, Value) + Send + Sync + 'static {}
impl<F: Fn(&'static str, Value) + Send + Sync + 'static> Emit for F {}

fn phase(shared: &Shared) -> Value {
    json!(status_of(shared.phase.borrow().kind))
}

/// Relaie les événements de la boucle jusqu'à la fin de l'application. Un pont en retard n'a perdu que
/// des états intermédiaires : il republie le dernier.
pub(crate) async fn relay(
    shared: Arc<Shared>,
    mut events: broadcast::Receiver<Event>,
    emit: impl Emit,
) {
    loop {
        match events.recv().await {
            Ok(Event::Phase(info)) => emit(PHASE, json!(status_of(info.kind))),
            Ok(Event::Alert(message)) => emit(ALERT, json!(message)),
            Ok(_) => {}
            Err(RecvError::Lagged(missed)) => {
                tracing::warn!("[ALERTE] Écrans en retard de {missed} événements, état republié");
                emit(PHASE, phase(&shared));
            }
            Err(RecvError::Closed) => return,
        }
    }
}

/// Relaie les changements du client `LoL` (`WebSocket`) : l'écran relit alors ce qui l'intéresse.
pub(crate) async fn relay_lcu(emit: impl Emit) {
    let mut events = std::pin::pin!(ls_lcu::events(ls_lcu::WsConfig::new()));
    while let Some(event) = events.next().await {
        emit(LCU, json!(event.uri));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Mutex;

    use ls_db::Db;
    use ls_domain::config::lcu::LIVE_EVENTS_CAPACITY;
    use ls_live::{Clock, PhaseInfo, PhaseKind};

    use super::*;

    type Log = Arc<Mutex<Vec<(&'static str, Value)>>>;

    fn emitter() -> (Log, impl Emit) {
        let log = Log::default();
        let sink = Arc::clone(&log);
        (log, move |topic, payload| {
            sink.lock().unwrap().push((topic, payload));
        })
    }

    /// Le pont, joué jusqu'au dernier événement publié : `shared` est ensuite fermé.
    async fn relayed(
        publish: impl FnOnce(&Shared),
        capacity_exceeded: bool,
    ) -> Vec<(&'static str, Value)> {
        let db = Db::open_in_memory().await.unwrap();
        let shared = Shared::new(db, None, Clock::manual(0));
        let events = shared.events();
        publish(&shared);
        if capacity_exceeded {
            for _ in 0..=LIVE_EVENTS_CAPACITY {
                shared.publish(Event::Draft(None));
            }
        }
        let (log, emit) = emitter();
        let relay = relay(Arc::clone(&shared), events, emit);
        // Tout est déjà en file : le pont la vide, puis attend.
        let _ = tokio::time::timeout(std::time::Duration::from_millis(50), relay).await;
        let log = log.lock().unwrap();
        log.clone()
    }

    fn enter(shared: &Shared, kind: PhaseKind) {
        let info = PhaseInfo {
            phase: None,
            kind,
            since_ms: 0,
        };
        shared.phase.send_replace(info.clone());
        shared.publish(Event::Phase(info));
    }

    #[tokio::test]
    async fn la_phase_et_les_alertes_partent_vers_les_ecrans() {
        let log = relayed(
            |shared| {
                enter(shared, PhaseKind::Queue);
                shared.alert("attention".to_owned());
            },
            false,
        )
        .await;
        let queue = json!({"kind": "queue", "label": "En file", "open": true});
        assert_eq!(log, [(PHASE, queue), (ALERT, json!("attention"))]);
    }

    #[tokio::test]
    async fn un_pont_en_retard_republie_le_dernier_etat() {
        let log = relayed(|shared| enter(shared, PhaseKind::Draft), true).await;
        let draft = json!({"kind": "draft", "label": "Champion select", "open": true});
        assert_eq!(log, [(PHASE, draft)]);
    }
}
