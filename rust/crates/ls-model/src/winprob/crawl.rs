//! Fonctions pures de `winprob/crawl.py` : version de patch, `pack`/`unpack` du brut d'une partie
//! et conversions vers les lignes de `crawl.db` (SPEC-64 §4.1, tâche 336). Aucune base ni client
//! LCU : la collecte, la purge et l'éclaireur restent au Python jusqu'à la phase 5 (`ls-live`).

use ls_db::repo::crawl::{GameMeta, HistoryRow};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::raw::{Game, Timeline};
use crate::winprob::form::RankedGame;
use crate::winprob::state::BLUE;

/// Patch d'une version de jeu : `16.19.821.7343` donne `(16, 19)` ; `None` si elle est illisible.
#[must_use]
pub fn patch(version: Option<&str>) -> Option<(i64, i64)> {
    let mut parts = version.unwrap_or("").split('.');
    let major = parts.next()?.trim().parse().ok()?;
    let minor = parts.next()?.trim().parse().ok()?;
    Some((major, minor))
}

/// Détail et timeline d'une partie en JSON texte, identités retirées sauf le `puuid` (clé
/// `participantIdentities` toujours présente, vide s'il n'y en avait pas). La compression est celle
/// du dépôt (`store_game`).
#[must_use]
pub fn pack(game: &Map<String, Value>, timeline: Option<&Value>) -> String {
    let identities: Vec<Value> = game
        .get("participantIdentities")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|identity| {
            json!({
                "participantId": identity.get("participantId").cloned().unwrap_or(Value::Null),
                "player": {
                    "puuid": identity
                        .pointer("/player/puuid")
                        .cloned()
                        .unwrap_or(Value::Null),
                },
            })
        })
        .collect();
    let mut game = game.clone();
    game.insert("participantIdentities".to_owned(), Value::Array(identities));
    json!({ "game": game, "timeline": timeline }).to_string()
}

/// Partie relue d'un `crawl.db` : détail et timeline typés.
#[derive(Debug, Clone, Deserialize)]
pub struct Packed {
    /// Détail de la partie.
    pub game: Game,
    /// Timeline ; `None` si elle était vide ou absente.
    pub timeline: Option<Timeline>,
}

/// Relit le JSON produit par [`pack`].
///
/// # Errors
///
/// JSON invalide, ou champ requis de [`Game`] ou de [`Timeline`] absent.
pub fn unpack(json: &str) -> Result<Packed, serde_json::Error> {
    serde_json::from_str(json)
}

/// Ce que `store_game` du Python tire d'une partie lue : `(gameId, métadonnées, JSON de pack)`.
/// Une timeline sans images est rangée vide. `None` si `gameId` manque (le `KeyError` du Python).
#[must_use]
pub fn prepare_game(
    game: &Map<String, Value>,
    timeline: Option<&Value>,
) -> Option<(i64, GameMeta, String)> {
    let game_id = game.get("gameId")?.as_i64()?;
    let int = |key: &str| game.get(key).and_then(Value::as_i64);
    let blue = game
        .get("teams")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|team| team.get("teamId").and_then(Value::as_i64) == Some(BLUE));
    let meta = GameMeta {
        queue_id: int("queueId"),
        game_version: game
            .get("gameVersion")
            .and_then(Value::as_str)
            .map(str::to_owned),
        created_ms: int("gameCreation").unwrap_or(0),
        duration_s: int("gameDuration"),
        blue_win: blue
            .and_then(|team| team.get("win"))
            .map(|win| win.as_str() == Some("Win")),
    };
    let has_frames = timeline
        .and_then(|t| t.get("frames"))
        .and_then(Value::as_array)
        .is_some_and(|frames| !frames.is_empty());
    let packed = pack(game, timeline.filter(|_| has_frames));
    Some((game_id, meta, packed))
}

/// Parties classées d'un joueur (sorties de `form::ranked_games`) vers les lignes de
/// `crawl_histories`.
#[must_use]
pub fn history_rows(games: &[RankedGame]) -> Vec<HistoryRow> {
    games
        .iter()
        .map(|g| HistoryRow {
            game_id: g.game_id,
            creation_ms: g.creation_ms,
            queue_id: Some(g.queue_id),
            champion_id: Some(g.champion_id),
            win: Some(i64::from(g.win)),
            kills: Some(g.kills),
            deaths: Some(g.deaths),
            assists: Some(g.assists),
            cs: Some(g.cs),
            duration_s: Some(g.duration_s),
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn game() -> Map<String, Value> {
        let value = json!({
            "gameId": 42,
            "queueId": 420,
            "gameVersion": "16.19.821.7343",
            "gameCreation": 1_700_000_123_456_i64,
            "gameDuration": 1800,
            "teams": [{"teamId": 200, "win": "Fail"}, {"teamId": 100, "win": "Win"}],
            "participants": [{
                "participantId": 1, "teamId": 100, "championId": 7,
                "stats": {"roleBoundItem": 0}
            }],
            "participantIdentities": [{
                "participantId": 1,
                "player": {"puuid": "abc", "summonerName": "Nom", "gameName": "Autre"}
            }],
        });
        value.as_object().unwrap().clone()
    }

    #[test]
    fn patch_lu_ou_vide() {
        assert_eq!(patch(Some("16.19.821.7343")), Some((16, 19)));
        assert_eq!(patch(Some("16.19")), Some((16, 19)));
        assert_eq!(patch(Some("16")), None);
        assert_eq!(patch(Some("a.b")), None);
        assert_eq!(patch(Some("")), None);
        assert_eq!(patch(None), None);
    }

    #[test]
    fn pack_retire_les_identites_sauf_le_puuid() {
        let timeline = json!({"frames": [{"timestamp": 0, "participantFrames": {}}]});
        let text = pack(&game(), Some(&timeline));
        assert!(!text.contains("summonerName") && !text.contains("gameName"));
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            value["game"]["participantIdentities"],
            json!([{"participantId": 1, "player": {"puuid": "abc"}}])
        );
        assert_eq!(value["timeline"], timeline);
        let packed = unpack(&text).unwrap();
        assert_eq!(packed.game.participants.len(), 1);
        assert_eq!(packed.timeline.unwrap().frames.len(), 1);
    }

    #[test]
    fn pack_sans_identite_range_une_liste_vide() {
        let mut g = game();
        g.remove("participantIdentities");
        let value: Value = serde_json::from_str(&pack(&g, None)).unwrap();
        assert_eq!(value["game"]["participantIdentities"], json!([]));
        assert_eq!(value["timeline"], Value::Null);
    }

    #[test]
    fn prepare_game_lit_les_metadonnees_et_vide_la_timeline_sans_images() {
        let (id, meta, text) = prepare_game(&game(), Some(&json!({"frames": []}))).unwrap();
        assert_eq!(id, 42);
        assert_eq!(
            meta,
            GameMeta {
                queue_id: Some(420),
                game_version: Some("16.19.821.7343".to_owned()),
                created_ms: 1_700_000_123_456,
                duration_s: Some(1800),
                blue_win: Some(true),
            }
        );
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["timeline"], Value::Null);
        let mut sans_id = game();
        sans_id.remove("gameId");
        assert!(prepare_game(&sans_id, None).is_none());
        let mut sans_equipes = game();
        sans_equipes.remove("teams");
        assert_eq!(prepare_game(&sans_equipes, None).unwrap().1.blue_win, None);
    }
}
