//! Échanges de la draft : demander, accepter, refuser, annuler (`src/client/draft_swaps.py`, route
//! `/draft/swap/{kind}/{action}`).
//!
//! L'écran nomme un type d'échange, une action et la cellule de l'AUTRE joueur ; l'identifiant de
//! l'échange n'est jamais donné par l'écran : il est lu dans la session du client au moment de l'appel
//! (chaque entrée `{cellId, id, state}` désigne l'autre joueur, et les `id` sont renouvelés à chaque
//! échange terminé). Une action n'est permise que dans l'état qui lui correspond, sinon un refus sans
//! écriture.

use ls_domain::view::Refusal;
use ls_lcu::{Lcu, Method, Reply};
use serde_json::Value;
use tauri::State;

use crate::state::AppState;

const SESSION: &str = "/lol-champ-select/v1/session";

/// Type d'échange -> (clé de la session, segment du chemin du client).
const KINDS: [(&str, &str, &str); 2] = [
    ("pick_order", "pickOrderSwaps", "pick-order-swaps"),
    ("position", "positionSwaps", "position-swaps"),
];
/// Action -> état que la session doit lister pour cette cellule.
const ACTIONS: [(&str, &str); 4] = [
    ("request", "AVAILABLE"),
    ("accept", "RECEIVED"),
    ("decline", "RECEIVED"),
    ("cancel", "SENT"),
];

/// Pourquoi la session ne permet pas l'action, par état attendu.
fn reason(expected: &str) -> &'static str {
    match expected {
        "AVAILABLE" => "Cet échange ne peut pas être demandé maintenant",
        "RECEIVED" => "Aucune demande reçue de ce joueur",
        _ => "Aucune demande envoyée à ce joueur",
    }
}

/// Écrit l'échange ; un refus si la session ne le liste pas dans l'état attendu.
async fn run<L: Lcu>(lcu: &L, kind: &str, action: &str, cell_id: i64) -> Result<(), Refusal> {
    let known = KINDS.iter().find(|(name, ..)| *name == kind);
    let expected = ACTIONS
        .iter()
        .find_map(|(name, state)| (*name == action).then_some(*state));
    let (Some((_, key, segment)), Some(expected)) = (known, expected) else {
        return Err(Refusal::new("Échange inconnu"));
    };
    let session = lcu
        .get(SESSION)
        .await
        .value()
        .filter(|session| session.as_object().is_some_and(|fields| !fields.is_empty()))
        .ok_or_else(|| Refusal::new("Pas de champ select en cours"))?;
    let id = session
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|entry| {
            entry.get("cellId").and_then(Value::as_i64) == Some(cell_id)
                && entry.get("state").and_then(Value::as_str) == Some(expected)
        })
        .and_then(|entry| entry.get("id")?.as_i64())
        .ok_or_else(|| Refusal::new(reason(expected)))?;
    let path = format!("/lol-champ-select/v1/session/{segment}/{id}/{action}");
    match lcu.request(Method::Post, &path, None).await {
        Reply::Ok(_) => Ok(()),
        _ => Err(Refusal::new("Le client LoL a refusé l'échange")),
    }
}

/// Demander, accepter, refuser ou annuler un échange (`pick_order` ou `position`) avec le joueur de la
/// cellule `cell_id` ; refusé si la session ne le liste pas dans l'état attendu.
#[tauri::command]
pub(crate) async fn draft_swap(
    state: State<'_, AppState>,
    kind: String,
    action: String,
    cell_id: i64,
) -> Result<(), Refusal> {
    run(&*state.lcu, &kind, &action, cell_id).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::commands::fake::Fake;

    fn session() -> Value {
        json!({
            "pickOrderSwaps": [
                {"cellId": 1, "id": 40, "state": "AVAILABLE"},
                {"cellId": 2, "id": 41, "state": "RECEIVED"},
                {"cellId": 4, "id": 42, "state": "SENT"},
            ],
            "positionSwaps": [{"cellId": 1, "id": 7, "state": "RECEIVED"}],
        })
    }

    #[tokio::test]
    async fn un_echange_absent_de_la_session_ou_dans_un_autre_etat_est_refuse_sans_ecriture() {
        let lcu = Fake::new(vec![(SESSION, session())], true);
        let refused = |kind, action, cell| {
            let lcu = &lcu;
            async move { run(lcu, kind, action, cell).await.unwrap_err().message }
        };
        assert_eq!(
            refused("pick_order", "request", 9).await,
            "Cet échange ne peut pas être demandé maintenant"
        );
        assert_eq!(
            refused("pick_order", "accept", 1).await,
            "Aucune demande reçue de ce joueur"
        );
        assert_eq!(
            refused("pick_order", "cancel", 2).await,
            "Aucune demande envoyée à ce joueur"
        );
        assert_eq!(
            refused("position", "request", 1).await,
            "Cet échange ne peut pas être demandé maintenant"
        );
        assert_eq!(refused("danse", "request", 1).await, "Échange inconnu");
        assert_eq!(refused("pick_order", "voler", 1).await, "Échange inconnu");
        let lcu = Fake::new(vec![], true);
        assert_eq!(
            run(&lcu, "pick_order", "request", 1)
                .await
                .unwrap_err()
                .message,
            "Pas de champ select en cours"
        );
        let lcu = Fake::new(vec![(SESSION, json!({}))], true);
        assert_eq!(
            run(&lcu, "pick_order", "request", 1)
                .await
                .unwrap_err()
                .message,
            "Pas de champ select en cours"
        );
        assert!(lcu.writes().is_empty());
    }

    #[tokio::test]
    async fn l_identifiant_de_l_echange_vient_de_la_session() {
        for (kind, action, cell, path) in [
            ("pick_order", "request", 1, "pick-order-swaps/40/request"),
            ("pick_order", "accept", 2, "pick-order-swaps/41/accept"),
            ("pick_order", "decline", 2, "pick-order-swaps/41/decline"),
            ("pick_order", "cancel", 4, "pick-order-swaps/42/cancel"),
            ("position", "accept", 1, "position-swaps/7/accept"),
        ] {
            let lcu = Fake::new(vec![(SESSION, session())], true);
            run(&lcu, kind, action, cell).await.unwrap();
            assert_eq!(
                lcu.writes(),
                [(
                    Method::Post,
                    format!("/lol-champ-select/v1/session/{path}"),
                    None
                )]
            );
        }
        let lcu = Fake::new(vec![(SESSION, session())], false);
        let refusal = run(&lcu, "pick_order", "request", 1).await.unwrap_err();
        assert_eq!(refusal.message, "Le client LoL a refusé l'échange");
    }
}
