//! Pont de la boucle du Live Coach vers les écrans (`bus.py` et le flux `SSE` du client Python).
//!
//! Chaque sujet porte la vue prête à dessiner : l'écran n'a pas de seconde requête à faire. Une page
//! ouverte en cours de route lit le même état par sa commande.

use std::sync::Arc;

use futures::StreamExt as _;
use ls_domain::view::StageView;
use ls_draft::snapshot::DraftSnapshot;
use ls_lcu::Lcu;
use ls_live::{Event, PostGameEvent, Shared};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

use crate::assets::Assets;
use crate::commands::ingame::view as ingame_view;
use crate::commands::skins::{SkinBook, locked_skins};
use crate::state::status_of;
use crate::views::Champions;
use crate::views::draft::stage_view;

/// Phase de jeu : un [`ls_domain::view::ClientStatus`].
const PHASE: &str = "phase";
/// Scène de la draft : un [`ls_domain::view::StageView`], vide quand la draft est quittée.
const DRAFT: &str = "draft";
/// La partie en cours et l'analyse de la draft : un [`ls_domain::view::IngameView`], republié à chaque
/// changement de la partie, de l'analyse ou de la forme des joueurs.
const INGAME: &str = "ingame";
/// Alerte à montrer : son texte.
const ALERT: &str = "alert";
/// Ressource du client `LoL` qui vient de changer : son `URI`.
const LCU: &str = "lcu";
/// Une partie vient d'être capturée : `{"game_id": …}` (l'écran bascule sur sa revue).
const GAME_CAPTURED: &str = "game_captured";
/// La photo de rang d'une partie vient d'être rangée : `{"game_id": …}` (l'encart LP se relit).
const RANK_CAPTURED: &str = "rank_captured";

/// Publie un sujet et sa charge.
pub(crate) trait Emit: Fn(&'static str, Value) + Send + Sync + 'static {}
impl<F: Fn(&'static str, Value) + Send + Sync + 'static> Emit for F {}

fn phase(shared: &Shared) -> Value {
    json!(status_of(shared.phase.borrow().kind))
}

/// La scène de la draft pour `snapshot`, aux noms de champions de Data Dragon. `intro` : l'écran vient de
/// s'ouvrir, ses animations d'entrée prennent leur délai. Les skins de mon champion verrouillé viennent
/// du client `LoL`, au mieux : muet ou lent, la scène part sans eux.
pub(crate) async fn stage<L: Lcu>(
    shared: &Shared,
    assets: &Assets,
    (lcu, skins): (&L, &SkinBook),
    snapshot: Option<&DraftSnapshot>,
    intro: bool,
) -> StageView {
    let champions = Champions::load(&shared.db, assets).await;
    let listed = locked_skins(lcu, skins, snapshot).await;
    stage_view(
        snapshot,
        &champions,
        intro,
        listed.as_deref().map(Vec::as_slice),
    )
}

/// Relaie les événements de la boucle jusqu'à la fin de l'application. Un pont en retard n'a perdu que
/// des états intermédiaires : il republie le dernier.
pub(crate) async fn relay<L: Lcu>(
    shared: Arc<Shared>,
    assets: Arc<Assets>,
    (lcu, skins): (Arc<L>, Arc<SkinBook>),
    mut events: broadcast::Receiver<Event>,
    emit: impl Emit,
) {
    loop {
        match events.recv().await {
            Ok(Event::Phase(info)) => emit(PHASE, json!(status_of(info.kind))),
            Ok(Event::Draft(snapshot)) => emit(
                DRAFT,
                json!(
                    stage(
                        &shared,
                        &assets,
                        (&*lcu, &skins),
                        snapshot.as_deref(),
                        false
                    )
                    .await
                ),
            ),
            Ok(Event::InGame(_) | Event::Final(_) | Event::Scout(_)) => {
                emit(INGAME, json!(ingame_view(&shared, &assets).await));
            }
            Ok(Event::Alert(message)) => emit(ALERT, json!(message)),
            Ok(Event::PostGame(PostGameEvent::Captured { game_id })) => {
                emit(GAME_CAPTURED, json!({ "game_id": game_id }));
            }
            Ok(Event::PostGame(PostGameEvent::Rank { game_id })) => {
                emit(RANK_CAPTURED, json!({ "game_id": game_id }));
            }
            Ok(_) => {}
            Err(RecvError::Lagged(missed)) => {
                tracing::warn!("[ALERTE] Écrans en retard de {missed} événements, état republié");
                emit(PHASE, phase(&shared));
                emit(INGAME, json!(ingame_view(&shared, &assets).await));
                let latest = shared.latest().draft;
                emit(
                    DRAFT,
                    json!(stage(&shared, &assets, (&*lcu, &skins), latest.as_deref(), false).await),
                );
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
    use crate::commands::fake::Fake;

    /// Un client `LoL` muet et un carnet de skins vide.
    fn silent() -> (Arc<Fake>, Arc<SkinBook>) {
        (
            Arc::new(Fake::new(vec![], true)),
            Arc::new(SkinBook::default()),
        )
    }

    type Log = Arc<Mutex<Vec<(&'static str, Value)>>>;

    fn emitter() -> (Log, impl Emit) {
        let log = Log::default();
        let sink = Arc::clone(&log);
        (log, move |topic, payload| {
            sink.lock().unwrap().push((topic, payload));
        })
    }

    /// Cache d'images sans réseau : une version de Data Dragon et deux champions en français.
    fn cache(dir: &std::path::Path) -> Arc<Assets> {
        let data = dir.join("16.24.1").join("data").join("fr_FR");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(dir.join("versions.json"), br#"["16.24.1"]"#).unwrap();
        std::fs::write(
            data.join("champion.json"),
            br#"{"data":{"MonkeyKing":{"key":"62","id":"MonkeyKing","name":"Wukong"},"Ahri":{"key":"103","id":"Ahri","name":"Ahri"}}}"#,
        )
        .unwrap();
        Arc::new(Assets::new(dir.to_path_buf(), "http://127.0.0.1:1").unwrap())
    }

    /// Le pont, joué jusqu'au dernier événement publié : `shared` est ensuite fermé.
    async fn relayed(
        publish: impl FnOnce(&Shared),
        capacity_exceeded: bool,
    ) -> Vec<(&'static str, Value)> {
        let dir = tempfile::tempdir().unwrap();
        let assets = cache(dir.path());
        let db = Db::open_in_memory().await.unwrap();
        let shared = Shared::new(db, None, Clock::manual(0));
        let events = shared.events();
        publish(&shared);
        if capacity_exceeded {
            for _ in 0..=LIVE_EVENTS_CAPACITY {
                shared.publish(Event::Recommendation {
                    champion: "Ahri".to_owned(),
                    action: "pick",
                    reason: String::new(),
                });
            }
        }
        let (log, emit) = emitter();
        let relay = relay(Arc::clone(&shared), assets, silent(), events, emit);
        // Tout est déjà en file : le pont la vide, puis attend.
        let _ = tokio::time::timeout(std::time::Duration::from_millis(500), relay).await;
        let log = log.lock().unwrap();
        log.clone()
    }

    /// Une draft de `parity.db` (le premier cas de la sonde `snapshot`).
    fn snapshot() -> DraftSnapshot {
        let case = ls_parity::cases("snapshot").remove(0);
        serde_json::from_value(case.output).unwrap()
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
    async fn la_partie_capturee_et_sa_photo_de_rang_partent_avec_leur_game_id() {
        let log = relayed(
            |shared| {
                shared.publish(Event::PostGame(PostGameEvent::Captured { game_id: 7 }));
                shared.publish(Event::PostGame(PostGameEvent::Rank { game_id: 7 }));
                // Les autres événements de l'après-partie ne partent pas vers les écrans.
                shared.publish(Event::PostGame(PostGameEvent::Report(vec![
                    "bilan".to_owned(),
                ])));
            },
            false,
        )
        .await;
        let sent = json!({"game_id": 7});
        assert_eq!(log, [(GAME_CAPTURED, sent.clone()), (RANK_CAPTURED, sent)]);
    }

    #[tokio::test]
    async fn un_pont_en_retard_republie_le_dernier_etat() {
        let log = relayed(|shared| enter(shared, PhaseKind::Draft), true).await;
        let draft = json!({"kind": "draft", "label": "Champion select", "open": true});
        let idle = json!(ingame_view_idle());
        assert_eq!(
            log,
            [
                (PHASE, draft),
                (INGAME, idle),
                (DRAFT, json!({"empty": true}))
            ]
        );
    }

    /// L'écran sans partie ni analyse.
    fn ingame_view_idle() -> ls_domain::view::IngameView {
        crate::views::ingame::en_partie_view(None, None, None, None, None)
    }

    #[tokio::test]
    async fn la_partie_l_analyse_et_la_forme_des_joueurs_republient_l_ecran_en_partie() {
        let log = relayed(
            |shared| {
                shared.publish(Event::Final(None));
                shared.publish(Event::Scout(None));
                shared.publish(Event::InGame(Box::new(ls_live::InGame {
                    state: ls_live::LiveState::Live,
                    game_time: 125.0,
                    p: Some(0.5),
                    delta: None,
                    series: Vec::new(),
                    objectives: Vec::new(),
                    me: None,
                    roster: Vec::new(),
                })));
            },
            false,
        )
        .await;
        assert_eq!(log.len(), 3);
        assert!(log.iter().all(|(topic, _)| *topic == INGAME));
        assert_eq!(
            log[0].1,
            json!(ingame_view_idle()),
            "sans partie : l'écran vide"
        );
    }

    #[tokio::test]
    async fn la_draft_part_vers_les_ecrans_avec_sa_vue_et_se_vide_a_la_sortie() {
        let snapshot = snapshot();
        let sent = snapshot.clone();
        let log = relayed(
            move |shared| {
                shared.publish(Event::Draft(Some(Box::new(sent))));
                shared.publish(Event::Draft(None));
            },
            false,
        )
        .await;
        let champions = Champions::new([
            (62, "MonkeyKing".to_owned(), "Wukong".to_owned()),
            (103, "Ahri".to_owned(), "Ahri".to_owned()),
        ]);
        let view = stage_view(Some(&snapshot), &champions, false, None);
        assert_eq!(log, [(DRAFT, json!(view)), (DRAFT, json!({"empty": true}))]);
    }

    #[tokio::test]
    async fn une_page_ouverte_apres_coup_lit_la_derniere_draft_et_un_abonne_en_retard_la_recoit() {
        let dir = tempfile::tempdir().unwrap();
        let assets = cache(dir.path());
        let db = Db::open_in_memory().await.unwrap();
        let shared = Shared::new(db, None, Clock::manual(0));
        // Personne n'écoute : seul le dernier état reste.
        shared.publish(Event::Draft(Some(Box::new(snapshot()))));
        let latest = shared.latest().draft;
        let (lcu, skins) = (Fake::new(vec![], true), SkinBook::default());
        let opened = stage(&shared, &assets, (&lcu, &skins), latest.as_deref(), true).await;
        let StageView::Full(stage_opened) = &opened else {
            panic!("la draft publiée est servie : {opened:?}");
        };
        assert!(stage_opened.intro);
        let live = stage(&shared, &assets, (&lcu, &skins), latest.as_deref(), false).await;
        assert!(live.stage().is_some_and(|stage| !stage.intro));

        // Un abonné en retard se resynchronise sur ce dernier état.
        let events = shared.events();
        for _ in 0..=LIVE_EVENTS_CAPACITY {
            shared.publish(Event::Recommendation {
                champion: "Ahri".to_owned(),
                action: "pick",
                reason: String::new(),
            });
        }
        let (log, emit) = emitter();
        let relay = relay(Arc::clone(&shared), assets, silent(), events, emit);
        let _ = tokio::time::timeout(std::time::Duration::from_millis(500), relay).await;
        let log = log.lock().unwrap();
        let (topic, payload) = log.last().unwrap();
        assert_eq!(*topic, DRAFT);
        assert_eq!(payload["intro"], json!(false));
        assert_eq!(payload["empty"], json!(false));
    }
}
