//! Écran de draft : la scène, le grimoire, et les actions du joueur (`/draft`, `/draft/champions` et
//! `/draft/action/{name}` du client Python, `src/client/draft_actions.py`).
//!
//! Une action n'est acceptée que pour la phase et le tour courants, lus dans la session du champ select
//! au moment de l'appel : sinon un refus, avec une raison lisible et aucune écriture sur le client `LoL`.

use ls_domain::view::{GrimoireView, Refusal, StageView};
use ls_lcu::{Lcu, Method, Reply};
use serde_json::{Value, json};
use tauri::State;

use crate::bridge::stage;
use crate::state::AppState;
use crate::views::Champions;
use crate::views::grimoire::grimoire_view;

const SESSION: &str = "/lol-champ-select/v1/session";

/// Action du joueur -> (type d'action du client attendu, `completed` à écrire, liste des champions permis).
const ACTIONS: [(&str, &str, bool, &str); 4] = [
    ("hover", "pick", false, "pickable-champion-ids"),
    ("lock", "pick", true, "pickable-champion-ids"),
    ("hover_ban", "ban", false, "bannable-champion-ids"),
    ("ban", "ban", true, "bannable-champion-ids"),
];

/// Un booléen JSON, ou `default` s'il manque (`action.get(key, default)` du Python).
fn truthy(value: Option<&Value>, default: bool) -> bool {
    match value {
        None => default,
        Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(fields)) => !fields.is_empty(),
    }
}

/// Une valeur présente et non nulle (le `None` du Python).
fn present(value: Option<&Value>) -> Option<&Value> {
    value.filter(|value| !value.is_null())
}

/// Les actions de la session, à plat.
fn actions(session: &Value) -> impl Iterator<Item = &Value> {
    present(session.get("actions"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
        .flatten()
}

/// L'action en cours du joueur local (non terminée, et en cours si le client l'indique).
fn current_action(session: &Value) -> Option<&Value> {
    let cell = present(session.get("localPlayerCellId"));
    actions(session).find(|action| {
        present(action.get("actorCellId")) == cell
            && !truthy(action.get("completed"), false)
            && truthy(action.get("isInProgress"), true)
    })
}

/// Pourquoi le client `LoL` refuse, d'après la session ; `None` si elle n'explique rien.
fn refusal_reason(session: &Value, expected: &str, champion_id: i64) -> Option<&'static str> {
    let taken = |kind: &str| {
        actions(session).any(|action| {
            action.get("type").and_then(Value::as_str) == Some(kind)
                && truthy(action.get("completed"), false)
                && action.get("championId").and_then(Value::as_i64) == Some(champion_id)
        })
    };
    if taken("ban") {
        return Some("Ce champion est déjà banni");
    }
    if taken("pick") {
        return Some("Ce champion est déjà pris");
    }
    let me = present(session.get("localPlayerCellId"));
    let teammate_hovers = || {
        present(session.get("myTeam"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|player| {
                present(player.get("cellId")) != me
                    && player.get("championPickIntent").and_then(Value::as_i64) == Some(champion_id)
            })
    };
    (expected == "ban"
        && truthy(
            session.get("disallowBanningTeammateHoveredChampions"),
            false,
        )
        && teammate_hovers())
    .then_some("Un coéquipier survole ce champion : le client interdit de le bannir")
}

/// Exécute l'action `name` sur `champion_id` ; un refus si elle n'est pas permise, avant toute écriture.
async fn run<L: Lcu>(lcu: &L, name: &str, champion_id: i64) -> Result<(), Refusal> {
    let Some((_, expected, completed, allowed)) =
        ACTIONS.iter().find(|(known, ..)| *known == name).copied()
    else {
        return Err(Refusal::new("Action inconnue"));
    };
    if champion_id <= 0 {
        return Err(Refusal::new("Champion inconnu"));
    }
    let session = lcu
        .get(SESSION)
        .await
        .value()
        .filter(|session| truthy(Some(session), false))
        .ok_or_else(|| Refusal::new("Pas de champ select en cours"))?;
    let action = current_action(&session).ok_or_else(|| Refusal::new("Ce n'est pas ton tour"))?;
    if action.get("type").and_then(Value::as_str) != Some(expected) {
        let label = if expected == "pick" {
            "picker"
        } else {
            "bannir"
        };
        return Err(Refusal::new(format!("Ce n'est pas le moment de {label}")));
    }
    // En phase de bans la liste ne vaut que `[-1]` : sans identifiant réel elle ne dit rien, c'est le
    // client `LoL` qui tranche.
    let permitted = lcu
        .get(&format!("/lol-champ-select/v1/{allowed}"))
        .await
        .value();
    let real: Vec<i64> = permitted
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_i64)
        .filter(|id| *id > 0)
        .collect();
    if !real.is_empty() && !real.contains(&champion_id) {
        return Err(Refusal::new("Ce champion n'est pas disponible"));
    }
    // Ce que la session dit déjà (banni, pris, survolé par un coéquipier) se refuse sans rien écrire.
    if let Some(reason) = refusal_reason(&session, expected, champion_id) {
        return Err(Refusal::new(reason));
    }
    let Some(action_id) = action.get("id").and_then(Value::as_i64) else {
        return Err(Refusal::new("Le client LoL a refusé l'action"));
    };
    let body = json!({"championId": champion_id, "completed": completed, "type": expected});
    let path = format!("/lol-champ-select/v1/session/actions/{action_id}");
    match lcu.request(Method::Patch, &path, Some(&body)).await {
        Reply::Ok(_) => Ok(()),
        _ => Err(Refusal::new("Le client LoL a refusé l'action")),
    }
}

/// La scène de la draft en cours, avec ses animations d'entrée : pour l'écran qui vient de s'ouvrir.
#[tauri::command]
pub(crate) async fn draft_view(state: State<'_, AppState>) -> Result<StageView, Refusal> {
    let latest = state.shared.latest().draft;
    let client = (&*state.lcu, &*state.skins);
    Ok(stage(
        &state.shared,
        &state.assets,
        client,
        latest.as_deref(),
        true,
    )
    .await)
}

/// Le grimoire des champions, ouvert au clic.
#[tauri::command]
pub(crate) async fn draft_grimoire(state: State<'_, AppState>) -> Result<GrimoireView, Refusal> {
    let latest = state.shared.latest().draft;
    let champions = Champions::load(&state.shared.db, &state.assets).await;
    Ok(grimoire_view(latest.as_deref(), &champions))
}

/// Survoler, verrouiller ou bannir (`hover`, `lock`, `hover_ban`, `ban`) ; refusé hors phase et hors
/// tour, sans écriture.
#[tauri::command]
pub(crate) async fn draft_action(
    state: State<'_, AppState>,
    name: String,
    champion_id: i64,
) -> Result<(), Refusal> {
    run(&*state.lcu, &name, champion_id).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Faux client : réponses par chemin, écritures journalisées ; `accepts` : le client accepte la
    /// écriture.
    struct Fake {
        replies: Vec<(String, Value)>,
        writes: Mutex<Vec<(Method, String, Option<Value>)>>,
        accepts: bool,
    }

    impl Lcu for Fake {
        async fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Reply {
            if method != Method::Get {
                self.writes
                    .lock()
                    .unwrap()
                    .push((method, path.to_owned(), body.cloned()));
                return if self.accepts {
                    Reply::Ok(json!({}))
                } else {
                    Reply::Status(500)
                };
            }
            self.replies
                .iter()
                .find(|(known, _)| known == path)
                .map_or(Reply::Status(404), |(_, value)| Reply::Ok(value.clone()))
        }

        async fn live(&self) -> Option<Value> {
            None
        }
    }

    /// Une session où je suis la cellule 2 : un ban en cours si `kind` est `ban`, un pick sinon.
    fn session(kind: &str, extra: Value) -> Value {
        let mut session = json!({
            "localPlayerCellId": 2,
            "actions": [
                [{"id": 0, "actorCellId": 0, "type": "ban", "completed": true, "championId": 11}],
                [{"id": 5, "actorCellId": 2, "type": kind, "completed": false, "isInProgress": true}],
                [{"id": 6, "actorCellId": 7, "type": "pick", "completed": true, "championId": 22}],
            ],
            "myTeam": [{"cellId": 2, "championPickIntent": 0}, {"cellId": 3, "championPickIntent": 33}],
        });
        session
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        session
    }

    fn fake(session: Option<Value>, permitted: &[i64], accepts: bool) -> Fake {
        let mut replies = vec![
            (
                "/lol-champ-select/v1/pickable-champion-ids".to_owned(),
                json!(permitted),
            ),
            (
                "/lol-champ-select/v1/bannable-champion-ids".to_owned(),
                json!(permitted),
            ),
        ];
        replies.extend(session.map(|session| (SESSION.to_owned(), session)));
        Fake {
            replies,
            writes: Mutex::new(Vec::new()),
            accepts,
        }
    }

    async fn refused(lcu: &Fake, name: &str, champion: i64) -> String {
        let reason = run(lcu, name, champion).await.unwrap_err().message;
        assert!(lcu.writes.lock().unwrap().is_empty(), "{name} : {reason}");
        reason
    }

    #[tokio::test]
    async fn une_action_hors_de_son_tour_ou_de_sa_phase_est_refusee_sans_ecriture() {
        let lcu = fake(None, &[], true);
        assert_eq!(
            refused(&lcu, "lock", 1).await,
            "Pas de champ select en cours"
        );
        assert_eq!(refused(&lcu, "danse", 1).await, "Action inconnue");
        assert_eq!(refused(&lcu, "lock", 0).await, "Champion inconnu");
        assert_eq!(refused(&lcu, "ban", -4).await, "Champion inconnu");

        // `{}` : le client répond, mais sans champ select.
        let lcu = fake(Some(json!({})), &[], true);
        assert_eq!(
            refused(&lcu, "lock", 1).await,
            "Pas de champ select en cours"
        );

        // Pas mon tour : mon action est déjà jouée, ou n'a pas commencé.
        for done in [
            json!({"completed": true}),
            json!({"completed": false, "isInProgress": false}),
        ] {
            let mut waiting = session("pick", json!({}));
            waiting["actions"][1][0]
                .as_object_mut()
                .unwrap()
                .extend(done.as_object().unwrap().clone());
            let lcu = fake(Some(waiting), &[1], true);
            assert_eq!(refused(&lcu, "lock", 1).await, "Ce n'est pas ton tour");
        }

        // Mon tour est un ban : on ne pick pas, et inversement.
        let lcu = fake(Some(session("ban", json!({}))), &[], true);
        assert_eq!(
            refused(&lcu, "lock", 1).await,
            "Ce n'est pas le moment de picker"
        );
        let lcu = fake(Some(session("pick", json!({}))), &[], true);
        assert_eq!(
            refused(&lcu, "hover_ban", 1).await,
            "Ce n'est pas le moment de bannir"
        );
    }

    #[tokio::test]
    async fn un_champion_pris_banni_ou_survole_par_un_coequipier_est_refuse_sans_ecriture() {
        // Le client ne le liste pas parmi les champions permis.
        let lcu = fake(Some(session("pick", json!({}))), &[1, 2, 3], true);
        assert_eq!(
            refused(&lcu, "lock", 9).await,
            "Ce champion n'est pas disponible"
        );
        // En phase de bans la liste ne vaut que `[-1]` : la session dit pourquoi.
        let ban = fake(Some(session("ban", json!({}))), &[-1], true);
        assert_eq!(refused(&ban, "ban", 11).await, "Ce champion est déjà banni");
        assert_eq!(
            refused(&ban, "hover_ban", 22).await,
            "Ce champion est déjà pris"
        );
        let strict = json!({"disallowBanningTeammateHoveredChampions": true});
        let ban = fake(Some(session("ban", strict)), &[-1], true);
        assert_eq!(
            refused(&ban, "ban", 33).await,
            "Un coéquipier survole ce champion : le client interdit de le bannir"
        );
        // Le client l'interdit sans que la session l'explique : il refuse, le message est générique.
        let ban = fake(Some(session("ban", json!({}))), &[-1], false);
        assert_eq!(
            run(&ban, "ban", 33).await.unwrap_err().message,
            "Le client LoL a refusé l'action"
        );
    }

    #[tokio::test]
    async fn une_action_permise_part_avec_le_bon_corps() {
        for (name, kind, champion, completed) in [
            ("hover", "pick", 4, false),
            ("lock", "pick", 4, true),
            ("hover_ban", "ban", 4, false),
            ("ban", "ban", 4, true),
        ] {
            let lcu = fake(Some(session(kind, json!({}))), &[3, 4], true);
            run(&lcu, name, champion).await.unwrap();
            let writes = lcu.writes.lock().unwrap();
            assert_eq!(
                *writes,
                [(
                    Method::Patch,
                    "/lol-champ-select/v1/session/actions/5".to_owned(),
                    Some(json!({"championId": 4, "completed": completed, "type": kind})),
                )],
                "{name}"
            );
        }
    }
}
