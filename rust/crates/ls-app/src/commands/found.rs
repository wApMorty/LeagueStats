//! La partie trouvée : l'état de la file et la réponse du joueur (`/found/state` et `/found/{name}` du
//! client Python, `src/client/found.py`). Mêmes refus, aucune écriture sur un refus.

use ls_domain::view::{FoundState, Refusal};
use ls_lcu::{Lcu, Method, Reply};
use tauri::State;

use crate::state::AppState;
use crate::views::queue::found_state;

const READY_CHECK: &str = "/lol-matchmaking/v1/ready-check";

/// Phase du client et, pendant la partie trouvée, ce qu'il reste pour répondre ; le ready-check n'est
/// lu qu'en `ReadyCheck`.
pub(crate) async fn read_state<L: Lcu>(lcu: &L, auto_accept: bool) -> FoundState {
    let phase = lcu.gameflow_phase().await;
    let check = if phase.as_deref() == Some("ReadyCheck") {
        lcu.get(READY_CHECK).await.value()
    } else {
        None
    };
    found_state(phase.as_deref(), check.as_ref(), auto_accept)
}

/// Accepte (`accept`) ou refuse (`decline`) la partie trouvée ; refusé hors de la file trouvée.
pub(crate) async fn answer<L: Lcu>(lcu: &L, name: &str) -> Result<(), Refusal> {
    if !matches!(name, "accept" | "decline") {
        return Err(Refusal::new("Réponse inconnue"));
    }
    if lcu.gameflow_phase().await.as_deref() != Some("ReadyCheck") {
        return Err(Refusal::new("Aucune partie trouvée à ce moment"));
    }
    match lcu
        .request(Method::Post, &format!("{READY_CHECK}/{name}"), None)
        .await
    {
        Reply::Ok(_) => Ok(()),
        _ => Err(Refusal::new("Le client LoL a refusé la réponse")),
    }
}

/// La phase du client et la partie trouvée.
#[tauri::command]
pub(crate) async fn found(state: State<'_, AppState>) -> Result<FoundState, Refusal> {
    let prefs = ls_draft::pool::load_prefs(&state.shared.db).await;
    Ok(read_state(
        &*state.lcu,
        prefs.is_ok_and(|prefs| prefs.auto_accept_queue),
    )
    .await)
}

/// Accepte ou refuse la partie trouvée ; refusé hors de la file trouvée.
#[tauri::command]
pub(crate) async fn found_answer(state: State<'_, AppState>, name: String) -> Result<(), Refusal> {
    answer(&*state.lcu, &name).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::commands::fake::Fake;

    const PHASE: &str = "/lol-gameflow/v1/gameflow-phase";

    #[tokio::test]
    async fn la_reponse_part_vers_le_ready_check_du_client() {
        for name in ["accept", "decline"] {
            let fake = Fake::new(vec![(PHASE, json!("ReadyCheck"))], true);
            answer(&fake, name).await.unwrap();
            assert_eq!(
                fake.writes(),
                vec![(Method::Post, format!("{READY_CHECK}/{name}"), None)]
            );
        }
    }

    #[tokio::test]
    async fn chaque_refus_garde_son_texte_et_n_ecrit_rien() {
        let cases = [
            ("ReadyCheck", "peut-etre", true, "Réponse inconnue"),
            (
                "ChampSelect",
                "accept",
                true,
                "Aucune partie trouvée à ce moment",
            ),
            (
                "ReadyCheck",
                "accept",
                false,
                "Le client LoL a refusé la réponse",
            ),
        ];
        for (phase, name, accepts, expected) in cases {
            let fake = Fake::new(vec![(PHASE, json!(phase))], accepts);
            assert_eq!(answer(&fake, name).await.unwrap_err().message, expected);
            // Seul le dernier cas arrive jusqu'à l'écriture, que le client refuse.
            assert_eq!(fake.writes().len(), usize::from(!accepts), "{expected}");
        }
    }

    #[tokio::test]
    async fn le_ready_check_n_est_lu_qu_en_partie_trouvee() {
        let check = json!({"state": "InProgress", "playerResponse": "None", "timer": 2.0});
        let fake = Fake::new(
            vec![(PHASE, json!("ReadyCheck")), (READY_CHECK, check.clone())],
            true,
        );
        let state = read_state(&fake, true).await;
        assert_eq!((state.remaining, state.auto_accept), (8.0, true));
        let fake = Fake::new(vec![(PHASE, json!("Lobby")), (READY_CHECK, check)], true);
        let state = read_state(&fake, false).await;
        assert!(state.ready_check.is_none());
        assert_eq!(fake.reads(), 1, "seule la phase est lue");
    }
}
