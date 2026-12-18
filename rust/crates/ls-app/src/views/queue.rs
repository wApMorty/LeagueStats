//! La file d'attente de la barre de titre et la partie trouvée (`file_state`, `_search_info` et
//! `_queue_name` de `src/client/lobby.py`, `state` de `src/client/found.py`).
//!
//! Fonctions pures : ce que le client `LoL` a répondu entre, la vue de [`ls_domain::view`] sort (sonde
//! de parité `client_ingame`). Une forme inattendue du lobby donne l'état vide, jamais une erreur : là
//! où le Python lève (`KeyError`, `AttributeError`…) et où la route rend l'état vide, ces fonctions
//! rendent `None` ou [`QueueState::default`].

use ls_domain::config::client::{
    FOUND_ENTER_WAIT_S, FOUND_HOLD_MAX_S, FOUND_SECONDS, GAME_QUEUE_NAMES,
};
use ls_domain::view::{FoundState, QueueState, ReadyCheck};
use serde_json::{Map, Value};

/// Phase du client où le lobby existe et se lit.
pub(crate) const LOBBY_PHASES: [&str; 2] = ["Lobby", "Matchmaking"];

/// Ce que le client a répondu : une lecture absente (`None`) vaut « rien » pour le Python
/// (`proxy.get(…) or {}`).
#[derive(Debug, Clone, Copy, Default)]
pub struct QueueReads<'a> {
    /// Phase gameflow.
    pub phase: Option<&'a str>,
    /// Le lobby, lu en `Lobby` et en `Matchmaking` seulement.
    pub lobby: Option<&'a Value>,
    /// `lobby/matchmaking/search-state`, lu en `Matchmaking` seulement.
    pub search_state: Option<&'a Value>,
    /// `matchmaking/v1/search`, lu en `Matchmaking` seulement.
    pub matchmaking: Option<&'a Value>,
    /// Les files du client, lues si le lobby existe.
    pub queues: Option<&'a Value>,
    /// L'auto-accept du Live Coach est actif.
    pub auto_accept: bool,
}

/// La valeur de vérité d'un JSON, comme Python.
pub(crate) fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(fields) => !fields.is_empty(),
    }
}

/// `float(valeur or 0.0)` ; `None` si Python lèverait.
fn float_of(value: Option<&Value>) -> Option<f64> {
    match value {
        Some(value) if truthy(value) => match value {
            Value::Bool(_) => Some(1.0),
            Value::Number(number) => number.as_f64(),
            Value::String(text) => text.trim().parse().ok(),
            _ => None,
        },
        _ => Some(0.0),
    }
}

/// `valeur or {}` d'un objet : `None` si Python lèverait en appelant `.get` dessus.
fn object_of(value: Option<&Value>) -> Option<Map<String, Value>> {
    match value {
        Some(value) if truthy(value) => value.as_object().cloned(),
        _ => Some(Map::new()),
    }
}

/// Temps écoulé et estimation de la recherche en cours (`_search_info`), en secondes.
pub(crate) fn search_info(reads: &QueueReads<'_>) -> Option<(f64, f64)> {
    let state = object_of(reads.search_state)?;
    let queue = object_of(reads.matchmaking)?;
    if let Some(errors) = state.get("errors").filter(|errors| truthy(errors)) {
        // Le Python lit `.get` sur chaque erreur : une entrée qui n'est pas un objet le fait lever.
        if !errors.as_array()?.iter().all(Value::is_object) {
            return None;
        }
    }
    Some((
        float_of(queue.get("timeInQueue"))?,
        float_of(queue.get("estimatedQueueTime"))?,
    ))
}

/// Nom de la file du lobby (`_queue_name`) : le nom du dépôt, sinon celui du client, sinon « File N ».
pub(crate) fn queue_name(lobby: &Map<String, Value>, queues: Option<&Value>) -> Option<String> {
    let id = lobby.get("gameConfig")?.as_object()?.get("queueId")?;
    let mut named = "";
    if let Some(queues) = queues.filter(|queues| truthy(queues)) {
        for queue in queues.as_array()? {
            let queue = queue.as_object()?;
            if queue.get("id")? == id {
                named = queue.get("name")?.as_str().unwrap_or_default();
                break;
            }
        }
    }
    let known = id.as_i64().and_then(|id| {
        GAME_QUEUE_NAMES
            .iter()
            .find_map(|(known, name)| (*known == id).then_some(*name))
    });
    Some(match known {
        Some(name) => name.to_owned(),
        None if !named.is_empty() => named.to_owned(),
        None => format!(
            "File {}",
            id.as_str().map_or_else(|| id.to_string(), str::to_owned)
        ),
    })
}

fn state_of(reads: &QueueReads<'_>) -> Option<QueueState> {
    let phase = reads.phase;
    let lobby = reads
        .lobby
        .filter(|lobby| !lobby.is_null() && phase.is_some_and(|p| LOBBY_PHASES.contains(&p)));
    let searching = phase == Some("Matchmaking");
    let search = if searching {
        Some(search_info(reads)?)
    } else {
        None
    };
    let lobby_fields = match lobby {
        Some(lobby) if truthy(lobby) => Some(lobby.as_object()?),
        _ => None,
    };
    let can_start = match lobby_fields {
        Some(fields) if phase == Some("Lobby") => {
            let local = fields.get("localMember").filter(|local| truthy(local));
            truthy(fields.get("canStartActivity")?)
                && local.map_or(Some(false), |local| {
                    Some(
                        local
                            .as_object()?
                            .get("allowedStartActivity")
                            .is_some_and(truthy),
                    )
                })?
        }
        _ => false,
    };
    Some(QueueState {
        phase: phase.map(str::to_owned),
        in_lobby: lobby.is_some(),
        can_start,
        searching,
        elapsed: search.map_or(0.0, |(elapsed, _)| elapsed),
        estimated: search.map_or(0.0, |(_, estimated)| estimated),
        queue: match lobby_fields {
            Some(fields) => Some(queue_name(fields, reads.queues)?),
            None => None,
        },
        auto_accept: reads.auto_accept,
    })
}

/// Ce que la barre de titre affiche : lancer, la recherche en cours, ou rien (`file_state`).
#[must_use]
pub fn file_state(reads: &QueueReads<'_>) -> QueueState {
    state_of(reads).unwrap_or_default()
}

/// Phase du client et, pendant la partie trouvée, ce qu'il reste pour répondre (`state` de `found.py`).
/// `check` : le ready-check, lu seulement en `ReadyCheck`.
#[must_use]
pub fn found_state(phase: Option<&str>, check: Option<&Value>, auto_accept: bool) -> FoundState {
    let mut remaining = 0.0;
    let mut ready_check = None;
    if phase == Some("ReadyCheck")
        && let Some(check) = check.and_then(Value::as_object)
    {
        let elapsed = float_of(check.get("timer")).unwrap_or(0.0);
        remaining = (FOUND_SECONDS - elapsed).max(0.0);
        let text = |key: &str| check.get(key).and_then(Value::as_str).map(str::to_owned);
        ready_check = Some(ReadyCheck {
            state: text("state"),
            response: text("playerResponse"),
        });
    }
    FoundState {
        phase: phase.map(str::to_owned),
        ready_check,
        remaining,
        total: FOUND_SECONDS,
        hold_max: FOUND_HOLD_MAX_S,
        enter_wait: FOUND_ENTER_WAIT_S,
        auto_accept,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn lobby() -> Value {
        json!({
            "canStartActivity": true,
            "localMember": {"allowedStartActivity": true},
            "gameConfig": {"queueId": 420},
        })
    }

    #[test]
    fn le_chef_d_un_lobby_peut_lancer_et_la_file_a_son_nom() {
        let lobby = lobby();
        let reads = QueueReads {
            phase: Some("Lobby"),
            lobby: Some(&lobby),
            ..QueueReads::default()
        };
        let state = file_state(&reads);
        assert!(state.in_lobby && state.can_start && !state.searching);
        assert_eq!(state.queue.as_deref(), Some("Classée solo/duo"));
    }

    #[test]
    fn en_file_le_temps_et_l_estimation_viennent_du_client() {
        let (lobby, search, matchmaking) = (
            lobby(),
            json!({"errors": [{"message": "x"}]}),
            json!({"timeInQueue": 47.5, "estimatedQueueTime": 190}),
        );
        let reads = QueueReads {
            phase: Some("Matchmaking"),
            lobby: Some(&lobby),
            search_state: Some(&search),
            matchmaking: Some(&matchmaking),
            ..QueueReads::default()
        };
        let state = file_state(&reads);
        assert!(state.searching && !state.can_start);
        assert_eq!((state.elapsed, state.estimated), (47.5, 190.0));
    }

    #[test]
    fn une_forme_inattendue_du_lobby_donne_l_etat_vide() {
        for lobby in [
            json!("x"),
            json!({"a": 1}),
            json!([1]),
            json!({"canStartActivity": true, "gameConfig": {"queueId": 420}, "localMember": "x"}),
            json!({"canStartActivity": true, "gameConfig": 3}),
        ] {
            let reads = QueueReads {
                phase: Some("Lobby"),
                lobby: Some(&lobby),
                ..QueueReads::default()
            };
            assert_eq!(file_state(&reads), QueueState::default(), "{lobby}");
        }
        // Un lobby vide existe, sans rien à proposer : le Python ne lève pas.
        let empty = json!({});
        let reads = QueueReads {
            phase: Some("Lobby"),
            lobby: Some(&empty),
            ..QueueReads::default()
        };
        let state = file_state(&reads);
        assert!(state.in_lobby && !state.can_start && state.queue.is_none());
    }

    #[test]
    fn le_lobby_n_est_pas_lu_hors_lobby_et_la_file_inconnue_est_numerotee() {
        let lobby = lobby();
        let reads = QueueReads {
            phase: Some("None"),
            lobby: Some(&lobby),
            ..QueueReads::default()
        };
        assert!(!file_state(&reads).in_lobby);
        let custom = json!({"gameConfig": {"queueId": 9}, "canStartActivity": false});
        let named = json!([{"id": 9, "name": "Maison"}, {"id": 10}]);
        let mut reads = QueueReads {
            phase: Some("Lobby"),
            lobby: Some(&custom),
            queues: Some(&named),
            ..QueueReads::default()
        };
        assert_eq!(file_state(&reads).queue.as_deref(), Some("Maison"));
        reads.queues = None;
        assert_eq!(file_state(&reads).queue.as_deref(), Some("File 9"));
    }

    #[test]
    fn la_partie_trouvee_compte_a_rebours_sans_jamais_etre_negative() {
        let check = json!({"state": "InProgress", "playerResponse": "None", "timer": 3.5});
        let found = found_state(Some("ReadyCheck"), Some(&check), false);
        assert!((found.remaining - 6.5).abs() < 1e-9);
        assert_eq!(
            found.ready_check,
            Some(ReadyCheck {
                state: Some("InProgress".to_owned()),
                response: Some("None".to_owned()),
            })
        );
        let late = json!({"timer": 99});
        assert!(
            found_state(Some("ReadyCheck"), Some(&late), true)
                .remaining
                .abs()
                < 1e-9
        );
        let other = found_state(Some("ChampSelect"), Some(&check), false);
        assert!(other.ready_check.is_none() && other.remaining.abs() < 1e-9);
        assert_eq!(found_state(None, None, false).phase, None);
    }
}
