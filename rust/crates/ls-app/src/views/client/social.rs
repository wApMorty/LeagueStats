//! Écran Social (`social_view` de `src/client/social.py`), en lecture seule : amis, statuts et conversations
//! du client `LoL`. Aucun message, aucune invitation, aucune gestion d'amis. Les pseudos, statuts et messages
//! viennent d'autres joueurs : l'écran les pose en texte, rien d'autre n'en est fait.

use ls_domain::config::client::{GAME_QUEUE_NAMES, SOCIAL_MESSAGE_CHARS};
use ls_domain::view::{Conversation, Friend, SocialMe, SocialView};
use serde_json::{Value, json};

use super::super::Champions;
use super::super::queue::truthy;
use super::profile::tier;
use super::{digits, field, int_or_zero, object_or_empty, py_str, text_or_empty};

/// Disponibilité du client, `(code, libellé, classe de la pastille)` (`AVAILABILITY`).
const AVAILABILITY: [(&str, &str, &str); 5] = [
    ("chat", "En ligne", "ok"),
    ("away", "Absent", "away"),
    ("dnd", "Ne pas déranger", "dnd"),
    ("mobile", "Sur mobile", "mobile"),
    ("offline", "Hors ligne", "off"),
];

/// Files classées nommées par le chat (`QUEUE_TYPES`).
const QUEUE_TYPES: [(&str, &str); 2] = [
    ("RANKED_SOLO_5x5", "Classée solo/duo"),
    ("RANKED_FLEX_SR", "Classée flexible"),
];

const IN_GAME: &str = "inGame";

/// Libellé et classe d'une disponibilité ; `default` si le code est inconnu.
fn availability(code: &str, default: &str) -> (&'static str, &'static str) {
    let find = |code: &str| AVAILABILITY.iter().find(|(known, ..)| *known == code);
    let (_, label, kind) = find(code)
        .or_else(|| find(default))
        .unwrap_or(&AVAILABILITY[4]);
    (label, kind)
}

/// `person.get("gameName") or person.get("name") or "Inconnu"` (`_name`).
fn name(person: &Value) -> Option<String> {
    for key in ["gameName", "name"] {
        let text = text_or_empty(person, key)?;
        if !text.is_empty() {
            return Some(text.to_owned());
        }
    }
    Some("Inconnu".to_owned())
}

/// Palier et division du joueur de chat ; `None` sans palier (`_rank`).
#[allow(clippy::option_option)] // échec de lecture / sans palier / palier
fn rank(lol: &Value) -> Option<Option<String>> {
    let rank = text_or_empty(lol, "rankedLeagueTier")?;
    if rank.is_empty() {
        return Some(None);
    }
    Some(Some(tier(
        rank,
        text_or_empty(lol, "rankedLeagueDivision")?,
    )))
}

/// `/assets/profileicon/…` de l'icône du chat ; `None` sans icône (0 ou absente).
fn icon(person: &Value) -> Option<String> {
    field(person, "icon")
        .filter(|icon| truthy(icon))
        .map(|icon| format!("/assets/profileicon/{}.png", py_str(icon)))
}

/// Ce que fait l'ami : la partie en cours, un lobby, ou son message de statut (`_activity`).
fn activity(person: &Value, lol: &Value, champions: &Champions) -> Option<String> {
    let status = text_or_empty(lol, "gameStatus")?;
    if status == IN_GAME {
        let queue_type = text_or_empty(lol, "gameQueueType")?;
        let queue = QUEUE_TYPES
            .iter()
            .find(|(known, _)| *known == queue_type)
            .map_or_else(
                || {
                    let id = field(lol, "queueId").and_then(digits).unwrap_or(0);
                    GAME_QUEUE_NAMES
                        .iter()
                        .find(|(known, _)| *known == id)
                        .map_or("En partie", |(_, name)| name)
                        .to_owned()
                },
                |(_, name)| (*name).to_owned(),
            );
        let champion = field(lol, "championId").filter(|c| truthy(c));
        let named = champion
            .filter(|c| **c != json!("0"))
            .and_then(digits)
            .map(|id| format!(" · {}", champions.name(id)));
        return Some(format!("En partie · {queue}{}", named.unwrap_or_default()));
    }
    if status.starts_with("hosting_")
        || ["championSelect", "inQueue", "teamSelect"].contains(&status)
    {
        return Some("Dans un lobby".to_owned());
    }
    if status == "spectating" {
        return Some("Regarde une partie".to_owned());
    }
    Some(text_or_empty(person, "statusMessage")?.to_owned())
}

/// Un ami, et s'il est en partie (`_friend`).
fn friend(person: &Value, champions: &Champions) -> Option<(Friend, bool)> {
    let code = match text_or_empty(person, "availability")? {
        "" => "offline",
        code => code,
    };
    let (status, kind) = availability(code, "offline");
    let lol = Value::Object(object_or_empty(person, "lol")?);
    let in_game = text_or_empty(&lol, "gameStatus")? == IN_GAME && kind != "off";
    let friend = Friend {
        name: name(person)?,
        tag: text_or_empty(person, "gameTag")?.to_owned(),
        icon: icon(person),
        status: status.to_owned(),
        kind: kind.to_owned(),
        activity: activity(person, &lol, champions)?,
        rank: rank(&lol)?,
    };
    Some((friend, in_game))
}

/// Une conversation (`_conversation`).
fn conversation(conversation: &Value) -> Option<Conversation> {
    let message = text_or_empty(conversation, "lastMessage")?.trim();
    let last = if message.chars().count() <= SOCIAL_MESSAGE_CHARS {
        message.to_owned()
    } else {
        let kept: String = message.chars().take(SOCIAL_MESSAGE_CHARS - 1).collect();
        format!("{kept}…")
    };
    Some(Conversation {
        name: name(conversation)?,
        unread: int_or_zero(field(conversation, "unreadMessageCount"))?,
        muted: field(conversation, "isMuted").is_some_and(truthy),
        last,
    })
}

/// Le profil de chat, les amis par état (en partie, en ligne, hors ligne) et les conversations ; `None` si
/// une réponse n'a pas la forme attendue.
#[must_use]
pub fn social_view(
    me: &Value,
    friends: &[Value],
    conversations: &[Value],
    champions: &Champions,
) -> Option<SocialView> {
    let mut rows = Vec::new();
    for person in friends {
        rows.push(friend(person, champions)?);
    }
    rows.sort_by_key(|(friend, _)| ls_model::casefold(&friend.name));
    let total = rows.len();
    let (playing, others): (Vec<_>, Vec<_>) = rows.into_iter().partition(|(_, in_game)| *in_game);
    let (offline, online): (Vec<_>, Vec<_>) = others
        .into_iter()
        .partition(|(friend, _)| friend.kind == "off");
    let strip = |rows: Vec<(Friend, bool)>| rows.into_iter().map(|(friend, _)| friend).collect();
    let (in_game, online, offline): (Vec<Friend>, Vec<Friend>, Vec<Friend>) =
        (strip(playing), strip(online), strip(offline));
    let (status, kind) = match text_or_empty(me, "availability")? {
        "" => availability("chat", "chat"),
        code => availability(code, "chat"),
    };
    let me_lol = Value::Object(object_or_empty(me, "lol")?);
    let cards = conversations
        .iter()
        .map(conversation)
        .collect::<Option<Vec<_>>>()?;
    Some(SocialView {
        me: SocialMe {
            name: name(me)?,
            tag: text_or_empty(me, "gameTag")?.to_owned(),
            icon: icon(me),
            status: status.to_owned(),
            kind: kind.to_owned(),
            message: text_or_empty(me, "statusMessage")?.to_owned(),
            rank: rank(&me_lol)?,
        },
        summary: format!(
            "{total} amis · {} connectés · {} en partie",
            in_game.len() + online.len(),
            in_game.len()
        ),
        unread: cards.iter().map(|c| c.unread).sum(),
        in_game,
        online,
        offline,
        conversations: cards,
    })
}
