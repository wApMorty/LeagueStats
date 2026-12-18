//! Écran Lobby (`/lobby`, `/lobby/etat`, `/lobby/creer`, `/lobby/quitter` et `/lobby/postes` du client
//! Python, `lobby.py`) : voir, ouvrir, quitter, choisir ses postes. Une écriture n'est acceptée que dans la
//! phase du client où elle a un sens, lue au moment de l'appel : sinon un refus, sans écriture. Lancer et
//! annuler la recherche sont dans [`super::queue`].

use ls_domain::config::client::{LOBBY_CREATE_PHASES, LOBBY_POSITIONS};
use ls_domain::view::{LobbyView, Refusal, Screen};
use ls_lcu::{Lcu, Method, Reply};
use serde_json::{Value, json};
use tauri::State;

use crate::state::AppState;
use crate::views::client::lobby::{LobbyReads, lobby_view, queue_choices};
use crate::views::queue::{LOBBY_PHASES, truthy};

const LOBBY: &str = "/lol-lobby/v2/lobby";
const POSITIONS: &str = "/lol-lobby/v2/lobby/members/localMember/position-preferences";
const SEARCH_STATE: &str = "/lol-lobby/v2/lobby/matchmaking/search-state";
const MATCHMAKING: &str = "/lol-matchmaking/v1/search";
const QUEUES: &str = "/lol-game-queues/v1/queues";

/// Le refus du Python quand une réponse du client n'a pas la forme attendue (`lobby_action`).
fn unexpected() -> Refusal {
    Refusal::new("Réponse inattendue du client LoL")
}

/// Ce que lit `read_lobby` : le lobby seulement en lobby ou en file, la recherche seulement en file.
async fn read_lobby<L: Lcu>(lcu: &L) -> Option<LobbyView> {
    let phase = lcu.gameflow_phase().await;
    let queues = lcu.get(QUEUES).await.value();
    let lobby = if phase
        .as_deref()
        .is_some_and(|phase| LOBBY_PHASES.contains(&phase))
    {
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
    lobby_view(&LobbyReads {
        phase: phase.as_deref(),
        queues: queues.as_ref(),
        lobby: lobby.as_ref(),
        search_state: search_state.as_ref(),
        matchmaking: matchmaking.as_ref(),
    })
}

/// L'écran Lobby : client fermé, il le dit sans rien lire ; une lecture muette ou de forme inattendue le
/// dit aussi.
pub async fn lobby_screen<L: Lcu>(lcu: &L, open: bool) -> Screen<LobbyView> {
    if !open {
        return Screen::closed();
    }
    read_lobby(lcu)
        .await
        .map_or_else(Screen::unavailable, Screen::Ready)
}

/// Une écriture ; le client qui ne répond pas `Ok` refuse.
async fn send<L: Lcu>(
    lcu: &L,
    method: Method,
    path: &str,
    body: Option<&Value>,
    refused: &str,
) -> Result<(), Refusal> {
    match lcu.request(method, path, body).await {
        Reply::Ok(_) => Ok(()),
        _ => Err(Refusal::new(refused)),
    }
}

/// Ouvre un lobby pour une file de la liste proposée (`create`).
///
/// # Errors
///
/// [`Refusal`] hors phase, pour une file qui n'est pas proposée ou si le client refuse ; rien n'est écrit
/// avant un refus.
pub async fn create_lobby<L: Lcu>(lcu: &L, queue_id: i64) -> Result<(), Refusal> {
    let phase = lcu.gameflow_phase().await;
    if !phase
        .as_deref()
        .is_some_and(|phase| LOBBY_CREATE_PHASES.contains(&phase))
    {
        return Err(Refusal::new(
            "Impossible d'ouvrir un lobby pendant la file, la draft ou une partie",
        ));
    }
    let queues = lcu.get(QUEUES).await.value();
    let groups = queue_choices(queues.as_ref()).ok_or_else(unexpected)?;
    if !groups
        .iter()
        .flat_map(|group| &group.queues)
        .any(|queue| queue.id == queue_id)
    {
        return Err(Refusal::new("Cette file n'est pas disponible"));
    }
    send(
        lcu,
        Method::Post,
        LOBBY,
        Some(&json!({ "queueId": queue_id })),
        "Le client LoL a refusé d'ouvrir le lobby",
    )
    .await
}

/// Quitte le lobby ; pendant la file, il faut d'abord l'annuler (`leave`).
///
/// # Errors
///
/// [`Refusal`] hors lobby, pendant la recherche, ou si le client refuse.
pub async fn leave_lobby<L: Lcu>(lcu: &L) -> Result<(), Refusal> {
    match lcu.gameflow_phase().await.as_deref() {
        Some("Matchmaking") => return Err(Refusal::new("Annule d'abord la recherche de partie")),
        Some("Lobby") => {}
        _ => return Err(Refusal::new("Tu n'es dans aucun lobby")),
    }
    send(
        lcu,
        Method::Delete,
        LOBBY,
        None,
        "Le client LoL a refusé de quitter le lobby",
    )
    .await
}

/// Écrit mes deux postes préférés ; seulement dans un lobby dont la file en demande (`set_positions`).
///
/// # Errors
///
/// [`Refusal`] pour un poste inconnu, deux postes identiques, hors lobby, pour une file sans choix de
/// poste ou si le client refuse ; rien n'est écrit avant un refus.
pub async fn set_lobby_positions<L: Lcu>(
    lcu: &L,
    first: &str,
    second: &str,
) -> Result<(), Refusal> {
    for code in [first, second] {
        if !LOBBY_POSITIONS.contains(&code) {
            return Err(Refusal::new(format!("Poste inconnu : {code}")));
        }
    }
    if first == second && first != "FILL" {
        return Err(Refusal::new("Choisis deux postes différents"));
    }
    if lcu.gameflow_phase().await.as_deref() != Some("Lobby") {
        return Err(Refusal::new(
            "Les postes se choisissent dans le lobby, hors recherche",
        ));
    }
    let no_choice = || Refusal::new("Cette file n'a pas de choix de poste");
    let lobby = lcu
        .get(LOBBY)
        .await
        .value()
        .filter(truthy)
        .ok_or_else(no_choice)?;
    let config = lobby
        .get("gameConfig")
        .and_then(Value::as_object)
        .ok_or_else(unexpected)?;
    if !config.get("showPositionSelector").is_some_and(truthy) {
        return Err(no_choice());
    }
    send(
        lcu,
        Method::Put,
        POSITIONS,
        Some(&json!({ "firstPreference": first, "secondPreference": second })),
        "Le client LoL a refusé ces postes",
    )
    .await
}

/// L'écran Lobby, lu dans le client.
#[tauri::command]
pub(crate) async fn lobby(state: State<'_, AppState>) -> Result<Screen<LobbyView>, ()> {
    Ok(lobby_screen(&*state.lcu, state.client_status().open).await)
}

/// Ouvre un lobby pour une file proposée ; refusé hors phase ou hors liste, sans écriture.
#[tauri::command]
pub(crate) async fn lobby_create(state: State<'_, AppState>, queue_id: i64) -> Result<(), Refusal> {
    create_lobby(&*state.lcu, queue_id).await
}

/// Quitte le lobby.
#[tauri::command]
pub(crate) async fn lobby_leave(state: State<'_, AppState>) -> Result<(), Refusal> {
    leave_lobby(&*state.lcu).await
}

/// Écrit mes deux postes préférés.
#[tauri::command]
pub(crate) async fn lobby_positions(
    state: State<'_, AppState>,
    first: String,
    second: String,
) -> Result<(), Refusal> {
    set_lobby_positions(&*state.lcu, &first, &second).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_domain::view::LcuState;

    use super::*;
    use crate::commands::fake::Fake;

    const PHASE: &str = "/lol-gameflow/v1/gameflow-phase";

    fn queues() -> Value {
        json!([
            {"id": 420, "name": "Ranked", "shortName": "", "category": "PvP",
             "gameSelectModeGroup": "kSummonersRift", "isCustom": false, "isVisible": true,
             "queueAvailability": "Available", "showPositionSelector": true},
            {"id": 3100, "name": "Perso", "shortName": "", "category": "PvP",
             "gameSelectModeGroup": "kSummonersRift", "isCustom": true, "isVisible": true,
             "queueAvailability": "Available", "showPositionSelector": false},
        ])
    }

    fn lobby_with(selector: bool) -> Value {
        json!({"gameConfig": {"showPositionSelector": selector, "queueId": 420}})
    }

    fn message(result: Result<(), Refusal>) -> String {
        result.unwrap_err().message
    }

    #[tokio::test]
    async fn client_ferme_l_ecran_le_dit_sans_rien_lire() {
        let fake = Fake::new(vec![(PHASE, json!("Lobby"))], true);
        let screen = lobby_screen(&fake, false).await;
        assert!(matches!(
            screen,
            Screen::State {
                state: LcuState::Closed
            }
        ));
        assert_eq!(fake.reads(), 0);
        let mute = lobby_screen(&Fake::new(vec![], true), true).await;
        assert!(
            matches!(mute, Screen::Ready(LobbyView::Idle(ref idle)) if idle.choices.is_empty() && !idle.can_create),
            "sans réponse du client : rien à proposer"
        );
    }

    #[tokio::test]
    async fn la_recherche_n_est_lue_qu_en_file() {
        let fake = Fake::new(vec![(PHASE, json!("None")), (QUEUES, queues())], true);
        lobby_screen(&fake, true).await;
        assert_eq!(
            fake.reads(),
            2,
            "la phase et les files, ni lobby ni recherche"
        );
    }

    #[tokio::test]
    async fn ouvrir_un_lobby_ecrit_la_file_choisie() {
        for phase in ["None", "Lobby"] {
            let fake = Fake::new(vec![(PHASE, json!(phase)), (QUEUES, queues())], true);
            create_lobby(&fake, 420).await.unwrap();
            assert_eq!(
                fake.writes(),
                vec![(
                    Method::Post,
                    LOBBY.to_owned(),
                    Some(json!({"queueId": 420}))
                )]
            );
        }
    }

    #[tokio::test]
    async fn chaque_refus_d_ouvrir_garde_son_texte_et_n_ecrit_rien() {
        let cases = [
            (
                json!("Matchmaking"),
                420,
                "Impossible d'ouvrir un lobby pendant la file, la draft ou une partie",
            ),
            (json!("None"), 3100, "Cette file n'est pas disponible"),
            (json!("None"), 99, "Cette file n'est pas disponible"),
        ];
        for (phase, id, expected) in cases {
            let fake = Fake::new(vec![(PHASE, phase), (QUEUES, queues())], true);
            assert_eq!(message(create_lobby(&fake, id).await), expected);
            assert!(fake.writes().is_empty(), "{expected}");
        }
        let fake = Fake::new(vec![(PHASE, json!("None")), (QUEUES, json!([3]))], true);
        assert_eq!(
            message(create_lobby(&fake, 420).await),
            "Réponse inattendue du client LoL"
        );
        assert!(fake.writes().is_empty());
        let fake = Fake::new(vec![(PHASE, json!("None")), (QUEUES, queues())], false);
        assert_eq!(
            message(create_lobby(&fake, 420).await),
            "Le client LoL a refusé d'ouvrir le lobby"
        );
    }

    #[tokio::test]
    async fn on_ne_quitte_qu_un_lobby_hors_recherche() {
        let fake = Fake::new(vec![(PHASE, json!("Lobby"))], true);
        leave_lobby(&fake).await.unwrap();
        assert_eq!(
            fake.writes(),
            vec![(Method::Delete, LOBBY.to_owned(), None)]
        );
        for (phase, expected) in [
            ("Matchmaking", "Annule d'abord la recherche de partie"),
            ("None", "Tu n'es dans aucun lobby"),
        ] {
            let fake = Fake::new(vec![(PHASE, json!(phase))], true);
            assert_eq!(message(leave_lobby(&fake).await), expected);
            assert!(fake.writes().is_empty(), "{phase}");
        }
        let fake = Fake::new(vec![(PHASE, json!("Lobby"))], false);
        assert_eq!(
            message(leave_lobby(&fake).await),
            "Le client LoL a refusé de quitter le lobby"
        );
    }

    #[tokio::test]
    async fn les_postes_s_ecrivent_dans_un_lobby_qui_en_demande() {
        let fake = Fake::new(
            vec![(PHASE, json!("Lobby")), (LOBBY, lobby_with(true))],
            true,
        );
        set_lobby_positions(&fake, "TOP", "JUNGLE").await.unwrap();
        set_lobby_positions(&fake, "FILL", "FILL").await.unwrap();
        assert_eq!(
            fake.writes()[0],
            (
                Method::Put,
                POSITIONS.to_owned(),
                Some(json!({"firstPreference": "TOP", "secondPreference": "JUNGLE"}))
            )
        );
        assert_eq!(fake.writes().len(), 2);
    }

    #[tokio::test]
    async fn chaque_refus_de_postes_garde_son_texte_et_n_ecrit_rien() {
        let lobby = |selector| vec![(PHASE, json!("Lobby")), (LOBBY, lobby_with(selector))];
        let cases = [
            (lobby(true), "TOP", "ADC", "Poste inconnu : ADC"),
            (lobby(true), "mid", "TOP", "Poste inconnu : mid"),
            (lobby(true), "TOP", "TOP", "Choisis deux postes différents"),
            (
                vec![(PHASE, json!("Matchmaking")), (LOBBY, lobby_with(true))],
                "TOP",
                "JUNGLE",
                "Les postes se choisissent dans le lobby, hors recherche",
            ),
            (
                vec![(PHASE, json!("Lobby"))],
                "TOP",
                "JUNGLE",
                "Cette file n'a pas de choix de poste",
            ),
            (
                lobby(false),
                "TOP",
                "JUNGLE",
                "Cette file n'a pas de choix de poste",
            ),
            (
                vec![(PHASE, json!("Lobby")), (LOBBY, json!({"a": 1}))],
                "TOP",
                "JUNGLE",
                "Réponse inattendue du client LoL",
            ),
        ];
        for (replies, first, second, expected) in cases {
            let fake = Fake::new(replies, true);
            assert_eq!(
                message(set_lobby_positions(&fake, first, second).await),
                expected
            );
            assert!(fake.writes().is_empty(), "{expected}");
        }
        let fake = Fake::new(
            vec![(PHASE, json!("Lobby")), (LOBBY, lobby_with(true))],
            false,
        );
        assert_eq!(
            message(set_lobby_positions(&fake, "TOP", "JUNGLE").await),
            "Le client LoL a refusé ces postes"
        );
    }
}
