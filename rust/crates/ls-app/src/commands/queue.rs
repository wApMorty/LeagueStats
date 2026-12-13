//! La file d'attente de la barre de titre : l'état, lancer et annuler la recherche (`/file/state`,
//! `/file/lancer` et `/file/annuler` du client Python, `src/client/lobby.py`). Mêmes refus, mêmes
//! chemins du client `LoL`, aucune écriture sur un refus.

use ls_domain::view::{QueueState, Refusal};
use ls_lcu::{Lcu, Method, Reply};
use serde_json::Value;
use tauri::State;

use crate::state::AppState;
use crate::views::queue::{LOBBY_PHASES, QueueReads, file_state, truthy};

const LOBBY: &str = "/lol-lobby/v2/lobby";
const SEARCH: &str = "/lol-lobby/v2/lobby/matchmaking/search";
const SEARCH_STATE: &str = "/lol-lobby/v2/lobby/matchmaking/search-state";
const MATCHMAKING: &str = "/lol-matchmaking/v1/search";
const QUEUES: &str = "/lol-game-queues/v1/queues";

/// Ce que la barre de titre affiche ; lu dans le client, rien de plus que ce que le Python lit :
/// le lobby en lobby ou en file, la recherche en file, les files si le lobby existe.
pub(crate) async fn read_state<L: Lcu>(lcu: &L, auto_accept: bool) -> QueueState {
    let phase = lcu.gameflow_phase().await;
    let in_lobby = phase
        .as_deref()
        .is_some_and(|phase| LOBBY_PHASES.contains(&phase));
    let lobby = if in_lobby {
        lcu.get(LOBBY).await.value()
    } else {
        None
    };
    let (search_state, matchmaking) = if phase.as_deref() == Some("Matchmaking") {
        (
            lcu.get(SEARCH_STATE).await.value(),
            lcu.get(MATCHMAKING).await.value(),
        )
    } else {
        (None, None)
    };
    let queues = match &lobby {
        Some(lobby) if truthy(lobby) => lcu.get(QUEUES).await.value(),
        _ => None,
    };
    file_state(&QueueReads {
        phase: phase.as_deref(),
        lobby: lobby.as_ref(),
        search_state: search_state.as_ref(),
        matchmaking: matchmaking.as_ref(),
        queues: queues.as_ref(),
        auto_accept,
    })
}

/// `str(valeur)` de Python pour un code de restriction.
fn py_str(value: Option<&Value>) -> String {
    match value {
        None => "?".to_owned(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) => "None".to_owned(),
        Some(Value::Bool(flag)) => if *flag { "True" } else { "False" }.to_owned(),
        Some(other) => other.to_string(),
    }
}

/// Le refus du Python quand le lobby n'a pas la forme attendue (`KeyError`, `AttributeError`…).
fn unexpected() -> Refusal {
    Refusal::new("Réponse inattendue du client LoL")
}

/// Ce qui empêche de lancer la recherche, d'après la phase et le lobby ; `Ok` : le lobby est prêt.
fn check_start(phase: Option<&str>, lobby: Option<&Value>) -> Result<(), Refusal> {
    if phase == Some("Matchmaking") {
        return Err(Refusal::new("La recherche est déjà lancée"));
    }
    let open = || Refusal::new("Ouvre d'abord un lobby");
    if phase != Some("Lobby") {
        return Err(open());
    }
    let lobby = lobby.filter(|lobby| truthy(lobby)).ok_or_else(open)?;
    let lobby = lobby.as_object().ok_or_else(unexpected)?;
    let member = lobby
        .get("localMember")
        .and_then(Value::as_object)
        .ok_or_else(unexpected)?;
    if !member.get("allowedStartActivity").is_some_and(truthy) {
        return Err(Refusal::new("Seul le chef du groupe lance la recherche"));
    }
    if !truthy(lobby.get("canStartActivity").ok_or_else(unexpected)?) {
        let restrictions = match lobby.get("restrictions").filter(|list| truthy(list)) {
            None => Vec::new(),
            Some(list) => list.as_array().ok_or_else(unexpected)?.iter().collect(),
        };
        let codes = restrictions
            .into_iter()
            .map(|restriction| {
                let restriction = restriction.as_object().ok_or_else(unexpected)?;
                Ok(py_str(restriction.get("restrictionCode")))
            })
            .collect::<Result<Vec<_>, Refusal>>()?
            .join(", ");
        let suffix = if codes.is_empty() {
            String::new()
        } else {
            format!(" ({codes})")
        };
        return Err(Refusal::new(format!(
            "Le lobby ne peut pas lancer la recherche{suffix}"
        )));
    }
    Ok(())
}

/// Une écriture sur la recherche ; le client qui ne répond pas `Ok` refuse.
async fn write<L: Lcu>(lcu: &L, method: Method, refused: &str) -> Result<(), Refusal> {
    match lcu.request(method, SEARCH, None).await {
        Reply::Ok(_) => Ok(()),
        _ => Err(Refusal::new(refused)),
    }
}

/// Lance la recherche du lobby ; réservée au chef du groupe, hors recherche (`start`).
pub(crate) async fn start<L: Lcu>(lcu: &L) -> Result<(), Refusal> {
    let phase = lcu.gameflow_phase().await;
    let lobby = if phase.as_deref() == Some("Lobby") {
        lcu.get(LOBBY).await.value()
    } else {
        None
    };
    check_start(phase.as_deref(), lobby.as_ref())?;
    write(
        lcu,
        Method::Post,
        "Le client LoL a refusé de lancer la recherche",
    )
    .await
}

/// Annule la recherche en cours ; refusée hors recherche, jamais pendant une partie trouvée (`cancel`).
pub(crate) async fn cancel<L: Lcu>(lcu: &L) -> Result<(), Refusal> {
    if lcu.gameflow_phase().await.as_deref() != Some("Matchmaking") {
        return Err(Refusal::new("Aucune recherche en cours"));
    }
    write(
        lcu,
        Method::Delete,
        "Le client LoL a refusé d'annuler la recherche",
    )
    .await
}

/// Ce que la barre de titre affiche : lancer la file, la recherche en cours (temps, estimation).
#[tauri::command]
pub(crate) async fn queue(state: State<'_, AppState>) -> Result<QueueState, Refusal> {
    let prefs = ls_draft::pool::load_prefs(&state.shared.db).await;
    Ok(read_state(
        &*state.lcu,
        prefs.is_ok_and(|prefs| prefs.auto_accept_queue),
    )
    .await)
}

/// Lance la recherche du lobby ; refusé hors lobby, hors chef de groupe, ou déjà en file.
#[tauri::command]
pub(crate) async fn queue_start(state: State<'_, AppState>) -> Result<(), Refusal> {
    start(&*state.lcu).await
}

/// Annule la recherche ; refusé hors recherche, jamais pendant une partie trouvée.
#[tauri::command]
pub(crate) async fn queue_cancel(state: State<'_, AppState>) -> Result<(), Refusal> {
    cancel(&*state.lcu).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::commands::fake::Fake;

    const PHASE: &str = "/lol-gameflow/v1/gameflow-phase";

    fn lobby(can: bool, leader: bool) -> Value {
        json!({
            "canStartActivity": can,
            "localMember": {"allowedStartActivity": leader},
            "gameConfig": {"queueId": 420},
            "restrictions": [{"restrictionCode": "PlayerLevelRestriction"}, {}],
        })
    }

    fn refusal(result: Result<(), Refusal>) -> String {
        result.unwrap_err().message
    }

    #[tokio::test]
    async fn le_chef_d_un_lobby_pret_lance_la_recherche() {
        let fake = Fake::new(
            vec![(PHASE, json!("Lobby")), (LOBBY, lobby(true, true))],
            true,
        );
        start(&fake).await.unwrap();
        assert_eq!(fake.writes(), vec![(Method::Post, SEARCH.to_owned(), None)]);
    }

    #[tokio::test]
    async fn chaque_refus_de_lancer_garde_son_texte_et_n_ecrit_rien() {
        let cases = [
            (json!("Matchmaking"), None, "La recherche est déjà lancée"),
            (json!("None"), None, "Ouvre d'abord un lobby"),
            (json!("Lobby"), None, "Ouvre d'abord un lobby"),
            (
                json!("Lobby"),
                Some(lobby(true, false)),
                "Seul le chef du groupe lance la recherche",
            ),
            (
                json!("Lobby"),
                Some(lobby(false, true)),
                "Le lobby ne peut pas lancer la recherche (PlayerLevelRestriction, ?)",
            ),
            (
                json!("Lobby"),
                Some(json!({"canStartActivity": true})),
                "Réponse inattendue du client LoL",
            ),
        ];
        for (phase, lobby, expected) in cases {
            let mut replies = vec![(PHASE, phase)];
            replies.extend(lobby.map(|lobby| (LOBBY, lobby)));
            let fake = Fake::new(replies, true);
            assert_eq!(refusal(start(&fake).await), expected);
            assert!(fake.writes().is_empty(), "{expected}");
        }
        let fake = Fake::new(
            vec![(PHASE, json!("Lobby")), (LOBBY, lobby(true, true))],
            false,
        );
        assert_eq!(
            refusal(start(&fake).await),
            "Le client LoL a refusé de lancer la recherche"
        );
    }

    #[tokio::test]
    async fn on_n_annule_que_pendant_la_recherche() {
        let fake = Fake::new(vec![(PHASE, json!("Matchmaking"))], true);
        cancel(&fake).await.unwrap();
        assert_eq!(
            fake.writes(),
            vec![(Method::Delete, SEARCH.to_owned(), None)]
        );
        for phase in ["ReadyCheck", "Lobby", "None"] {
            let fake = Fake::new(vec![(PHASE, json!(phase))], true);
            assert_eq!(refusal(cancel(&fake).await), "Aucune recherche en cours");
            assert!(fake.writes().is_empty(), "{phase}");
        }
        let fake = Fake::new(vec![(PHASE, json!("Matchmaking"))], false);
        assert_eq!(
            refusal(cancel(&fake).await),
            "Le client LoL a refusé d'annuler la recherche"
        );
    }

    #[tokio::test]
    async fn l_etat_ne_lit_le_lobby_qu_en_lobby_et_une_forme_inattendue_le_vide() {
        let fake = Fake::new(
            vec![(PHASE, json!("None")), (LOBBY, lobby(true, true))],
            true,
        );
        let closed = QueueState {
            phase: Some("None".to_owned()),
            ..QueueState::default()
        };
        assert_eq!(read_state(&fake, false).await, closed);
        assert_eq!(fake.reads(), 1, "seule la phase est lue");

        let fake = Fake::new(
            vec![
                (PHASE, json!("Lobby")),
                (LOBBY, json!({"canStartActivity": true})),
            ],
            true,
        );
        assert_eq!(read_state(&fake, true).await, QueueState::default());
    }

    #[tokio::test]
    async fn en_file_l_etat_porte_le_temps_et_l_estimation() {
        let fake = Fake::new(
            vec![
                (PHASE, json!("Matchmaking")),
                (LOBBY, lobby(true, true)),
                (SEARCH_STATE, json!({})),
                (
                    MATCHMAKING,
                    json!({"timeInQueue": 12.5, "estimatedQueueTime": 60}),
                ),
            ],
            true,
        );
        let state = read_state(&fake, true).await;
        assert!(state.searching && state.in_lobby && state.auto_accept && !state.can_start);
        assert_eq!((state.elapsed, state.estimated), (12.5, 60.0));
        assert_eq!(state.queue.as_deref(), Some("Classée solo/duo"));
    }
}
