//! Écran Lobby (`lobby_view` et `queue_choices` de `src/client/lobby.py`) : sans lobby, les files qu'on peut
//! ouvrir ; dans un lobby, sa file, ses membres, mes postes et la recherche en cours. Là où le Python lève
//! (`KeyError`, `TypeError`, `AttributeError`), la lecture rend `None` : l'écran dit « indisponible ».

use ls_domain::config::client::{
    GAME_QUEUE_NAMES, LOBBY_CATEGORIES, LOBBY_CREATE_PHASES, LOBBY_POSITION_LABELS,
    LOBBY_QUEUE_GROUPS,
};
use ls_domain::view::{
    LobbyIdle, LobbyMember, LobbyOpen, LobbyPositions, LobbySearch, LobbyView, QueueChoice,
    QueueGroup,
};
use serde_json::{Map, Value};

use super::super::queue::{QueueReads, queue_name, search_info, truthy};
use super::{as_int, field, py_str, text_or_empty};

/// Ce que le client a répondu : une lecture absente (`None`) vaut « rien ».
#[derive(Debug, Clone, Copy, Default)]
pub struct LobbyReads<'a> {
    /// Phase gameflow.
    pub phase: Option<&'a str>,
    /// Les files du client.
    pub queues: Option<&'a Value>,
    /// Le lobby, lu en `Lobby` et en `Matchmaking` seulement.
    pub lobby: Option<&'a Value>,
    /// `lobby/matchmaking/search-state`, lu en `Matchmaking` seulement.
    pub search_state: Option<&'a Value>,
    /// `matchmaking/v1/search`, lu en `Matchmaking` seulement.
    pub matchmaking: Option<&'a Value>,
}

/// `m:ss` (`_clock`) : minutes entières, secondes sur deux chiffres.
fn clock(seconds: f64) -> String {
    #[allow(clippy::cast_possible_truncation, reason = "int() tronque")]
    let whole = seconds as i64;
    format!("{}:{:02}", whole.div_euclid(60), whole.rem_euclid(60))
}

/// Les files qu'on peut ouvrir, par catégorie : disponibles, visibles, non personnalisées, de la Faille
/// ou de l'ARAM (`queue_choices`).
pub(crate) fn queue_choices(queues: Option<&Value>) -> Option<Vec<QueueGroup>> {
    let queues = match queues.filter(|queues| truthy(queues)) {
        Some(queues) => queues.as_array()?.as_slice(),
        None => &[],
    };
    let mut groups: Vec<(&str, Vec<QueueChoice>)> = Vec::new();
    for queue in queues {
        let queue = queue.as_object()?;
        if let Some((category, choice)) = choice_of(queue)? {
            match groups.iter_mut().find(|(known, _)| *known == category) {
                Some((_, list)) => list.push(choice),
                None => groups.push((category, vec![choice])),
            }
        }
    }
    Some(
        LOBBY_CATEGORIES
            .iter()
            .filter_map(|(key, label)| {
                let (_, mut list) = groups.iter().find(|(known, _)| known == key)?.clone();
                list.sort_by_key(|choice| ls_model::casefold(&choice.name));
                Some(QueueGroup {
                    label: (*label).to_owned(),
                    queues: list,
                })
            })
            .collect(),
    )
}

/// La file proposée par une entrée du client, avec sa catégorie ; `Some(None)` si elle est écartée, `None`
/// si Python lèverait.
#[allow(
    clippy::option_option,
    reason = "trois issues : écartée, retenue, ou Python lèverait"
)]
fn choice_of(queue: &Map<String, Value>) -> Option<Option<(&'static str, QueueChoice)>> {
    // Chaque clé n'est lue que là où le Python la lit : un `or` court-circuite.
    if queue.get("queueAvailability")?.as_str() != Some("Available")
        || !truthy(queue.get("isVisible")?)
        || truthy(queue.get("isCustom")?)
        || !queue
            .get("gameSelectModeGroup")?
            .as_str()
            .is_some_and(|group| LOBBY_QUEUE_GROUPS.contains(&group))
    {
        return Some(None);
    }
    let category = queue.get("category")?;
    if category.is_array() || category.is_object() {
        return None; // `valeur in dict` d'un type non hachable
    }
    let Some(category) = category
        .as_str()
        .and_then(|text| LOBBY_CATEGORIES.iter().find(|(key, _)| *key == text))
    else {
        return Some(None);
    };
    let id = queue.get("id")?;
    let known = as_int(id).and_then(|id| {
        GAME_QUEUE_NAMES
            .iter()
            .find_map(|(known, name)| (*known == id).then_some(*name))
    });
    let name = match known {
        Some(name) => name.to_owned(),
        None => match first_name(queue)? {
            Some(name) => name,
            None => return Some(None),
        },
    };
    Some(Some((
        category.0,
        QueueChoice {
            id: as_int(id)?,
            name,
            positions: truthy(queue.get("showPositionSelector")?),
        },
    )))
}

/// `queue["name"] or queue["shortName"]` : le premier texte non vide ; `Some(None)` s'il n'y en a pas,
/// `None` si Python lèverait (clé absente, ou nom qui n'est pas un texte : `.casefold()` échouerait).
#[allow(
    clippy::option_option,
    reason = "trois issues : un nom, aucun nom, ou Python lèverait"
)]
fn first_name(queue: &Map<String, Value>) -> Option<Option<String>> {
    for key in ["name", "shortName"] {
        let value = queue.get(key)?;
        if truthy(value) {
            return Some(Some(value.as_str()?.to_owned()));
        }
    }
    Some(None)
}

/// Le libellé d'un poste (`_position`) ; `—` pour un code inconnu ou absent, `None` si Python lèverait
/// (code non hachable).
fn position(code: Option<&Value>) -> Option<String> {
    let label = match code {
        Some(Value::Array(_) | Value::Object(_)) if code.is_some_and(truthy) => return None,
        Some(Value::String(code)) => LOBBY_POSITION_LABELS
            .iter()
            .find_map(|(known, label)| (known == code).then_some(*label)),
        _ => None,
    };
    Some(label.unwrap_or("—").to_owned())
}

/// Un membre du lobby (`_member`) ; `mine` : l'identifiant du joueur local, comparé tel quel (deux
/// absences s'égalent).
fn member(member: &Value, mine: &Value) -> Option<LobbyMember> {
    let name = text_or_empty(member, "summonerName")?;
    let icon = match member.get("summonerIconId") {
        Some(id) if truthy(id) => Some(format!("/assets/profileicon/{}.png", py_str(id))),
        _ => None,
    };
    let level = match member.get("summonerLevel") {
        None | Some(Value::Null) => None,
        Some(level) => Some(as_int(level)?),
    };
    let flag = |key: &str| member.get(key).is_some_and(truthy);
    Some(LobbyMember {
        name: if name.is_empty() { "Inconnu" } else { name }.to_owned(),
        icon,
        level,
        leader: flag("isLeader"),
        ready: flag("ready"),
        bot: flag("isBot"),
        mine: member.get("puuid").unwrap_or(&Value::Null) == mine,
        first: position(member.get("firstPositionPreference"))?,
        second: position(member.get("secondPositionPreference"))?,
    })
}

/// La recherche en cours : messages, temps écoulé et estimation (`_search_info`).
fn search_view(reads: &LobbyReads<'_>) -> Option<LobbySearch> {
    let (elapsed, estimated) = search_info(&QueueReads {
        search_state: reads.search_state,
        matchmaking: reads.matchmaking,
        ..QueueReads::default()
    })?;
    let errors = reads
        .search_state
        .filter(|state| truthy(state))
        .and_then(|state| state.get("errors"))
        .filter(|errors| truthy(errors));
    let errors = match errors {
        None => Vec::new(),
        // `str(e.get("message") or e.get("errorType"))`
        Some(list) => list
            .as_array()?
            .iter()
            .map(|error| {
                let message = field(error, "message").filter(|message| truthy(message));
                py_str(
                    message
                        .or_else(|| field(error, "errorType"))
                        .unwrap_or(&Value::Null),
                )
            })
            .collect(),
    };
    Some(LobbySearch {
        errors,
        elapsed_text: clock(elapsed),
        estimated_text: (estimated != 0.0).then(|| clock(estimated)),
    })
}

/// Les restrictions du lobby : `str(r.get("restrictionCode", "?"))` de chacune.
fn restrictions(lobby: &Map<String, Value>) -> Option<Vec<String>> {
    match lobby.get("restrictions").filter(|list| truthy(list)) {
        None => Some(Vec::new()),
        Some(list) => list
            .as_array()?
            .iter()
            .map(|restriction| {
                let code = restriction.as_object()?.get("restrictionCode");
                Some(code.map_or_else(|| "?".to_owned(), py_str))
            })
            .collect(),
    }
}

/// La vue d'un lobby ouvert (suite de `lobby_view`).
fn open_view(
    lobby: &Value,
    phase: Option<&str>,
    choices: Vec<QueueGroup>,
    reads: &LobbyReads<'_>,
) -> Option<LobbyOpen> {
    let lobby = lobby.as_object()?;
    let local = lobby.get("localMember")?.as_object()?;
    let config = lobby.get("gameConfig")?.as_object()?;
    let mine = local.get("puuid").unwrap_or(&Value::Null);
    let members = lobby
        .get("members")?
        .as_array()?
        .iter()
        .map(|item| member(item, mine))
        .collect::<Option<Vec<_>>>()?;
    let restrictions = restrictions(lobby)?;
    let queue = queue_name(lobby, reads.queues)?;
    let capacity = as_int(config.get("maxLobbySize")?)?;
    let flag = |key: &str| local.get(key).is_some_and(truthy);
    let in_lobby_phase = phase == Some("Lobby");
    let can_start =
        in_lobby_phase && truthy(lobby.get("canStartActivity")?) && flag("allowedStartActivity");
    let text = |key: &str| match local.get(key) {
        Some(Value::String(code)) => Some(code.clone()),
        None | Some(Value::Null) => Some(String::new()),
        Some(other) if !truthy(other) => Some(String::new()),
        Some(_) => None,
    };
    let (first, second) = (
        text("firstPositionPreference")?,
        text("secondPositionPreference")?,
    );
    Some(LobbyOpen {
        phase: phase.map(str::to_owned),
        choices,
        in_lobby: true,
        can_create: phase.is_some_and(|phase| LOBBY_CREATE_PHASES.contains(&phase)),
        queue,
        free_slots: (capacity - i64::try_from(members.len()).ok()?).max(0),
        members,
        positions: LobbyPositions {
            shown: config.get("showPositionSelector").is_some_and(truthy),
            first,
            second,
            editable: in_lobby_phase,
        },
        leader: flag("isLeader"),
        restrictions,
        searching: phase == Some("Matchmaking"),
        can_leave: in_lobby_phase,
        can_start,
        search: if phase == Some("Matchmaking") {
            Some(search_view(reads)?)
        } else {
            None
        },
    })
}

/// L'écran Lobby (`lobby_view` sur ce que lit `read_lobby`).
#[must_use]
pub fn lobby_view(reads: &LobbyReads<'_>) -> Option<LobbyView> {
    let phase = reads.phase;
    // Python lit la recherche avant de construire la vue : une lecture bancale la fait échouer même
    // sans lobby.
    if phase == Some("Matchmaking") {
        search_view(reads)?;
    }
    let choices = queue_choices(reads.queues)?;
    let Some(lobby) = reads.lobby.filter(|lobby| !lobby.is_null()) else {
        return Some(LobbyView::Idle(LobbyIdle {
            phase: phase.map(str::to_owned),
            choices,
            in_lobby: false,
            can_create: phase.is_some_and(|phase| LOBBY_CREATE_PHASES.contains(&phase)),
        }));
    };
    open_view(lobby, phase, choices, reads).map(|open| LobbyView::Open(Box::new(open)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn queue(id: i64, name: &str, category: &str, group: &str) -> Value {
        json!({
            "id": id, "name": name, "shortName": "", "category": category,
            "gameSelectModeGroup": group, "isCustom": false, "isVisible": true,
            "queueAvailability": "Available", "showPositionSelector": id == 420,
        })
    }

    #[test]
    fn les_files_sont_triees_par_nom_sans_casse_et_ecartees_comme_en_python() {
        let queues = json!([
            queue(4000, "Zèbre", "PvP", "kSummonersRift"),
            queue(4001, "Éclair", "PvP", "kARAM"),
            queue(420, "Ranked Solo/Duo", "PvP", "kSummonersRift"),
            queue(880, "Beginner", "VersusAi", "kSummonersRift"),
            queue(1100, "TFT", "PvP", "kTeamfightTactics"),
            queue(3100, "Custom", "Custom", "kSummonersRift"),
            // Écartées avant de lire les autres clés.
            {"queueAvailability": "PlatformDisabled"},
            {"queueAvailability": "Available", "isVisible": false},
        ]);
        let groups = queue_choices(Some(&queues)).unwrap();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].label, "Joueur contre joueur");
        let names: Vec<_> = groups[0].queues.iter().map(|q| q.name.as_str()).collect();
        assert_eq!(names, ["Classée solo/duo", "Zèbre", "Éclair"]);
        assert!(groups[0].queues[0].positions && !groups[0].queues[1].positions);
        assert_eq!(groups[1].queues[0].name, "Beginner");
        assert_eq!(queue_choices(None), Some(Vec::new()));
        assert_eq!(queue_choices(Some(&json!([]))), Some(Vec::new()));
    }

    #[test]
    fn une_file_de_forme_inattendue_fait_echouer_la_lecture() {
        for queues in [
            json!({"a": 1}),
            json!([3]),
            json!([{"queueAvailability": "Available"}]),
            json!([{"id": 9, "name": ["x"], "category": "PvP", "gameSelectModeGroup": "kARAM",
                    "isCustom": false, "isVisible": true, "queueAvailability": "Available",
                    "showPositionSelector": false}]),
        ] {
            assert_eq!(queue_choices(Some(&queues)), None, "{queues}");
        }
    }

    #[test]
    fn l_horloge_tronque_les_secondes() {
        assert_eq!(clock(47.9), "0:47");
        assert_eq!(clock(190.0), "3:10");
        assert_eq!(clock(3725.7), "62:05");
    }

    #[test]
    fn sans_lobby_la_vue_propose_les_files_dans_la_phase_qui_le_permet() {
        let queues = json!([queue(420, "x", "PvP", "kARAM")]);
        for (phase, can_create) in [
            (Some("None"), true),
            (Some("Lobby"), true),
            (Some("ChampSelect"), false),
            (None, false),
        ] {
            let reads = LobbyReads {
                phase,
                queues: Some(&queues),
                ..LobbyReads::default()
            };
            let Some(LobbyView::Idle(view)) = lobby_view(&reads) else {
                panic!("vue hors lobby attendue");
            };
            assert_eq!((view.can_create, view.in_lobby), (can_create, false));
            assert_eq!(view.choices[0].queues[0].name, "Classée solo/duo");
        }
    }
}
