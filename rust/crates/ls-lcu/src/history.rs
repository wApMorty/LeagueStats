//! Décodage des réponses d'historique du client (`lcu_match_history.py`) : fonctions pures sur le
//! JSON brut, jamais d'erreur. Une forme inattendue donne un résultat vide, pour qu'une réponse
//! périmée ou incompatible n'interrompe jamais la boucle du Live Coach.
//!
//! Formes vérifiées sur un vrai client le 2026-09-05 (SPEC-08 §2.1) : ne pas les redériver.

use std::collections::BTreeMap;

use serde_json::Value;

/// Une partie, vue du joueur du client (clés du dictionnaire du Python).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentMatch {
    /// Identifiant de la partie.
    pub game_id: i64,
    /// Début de la partie, en ms depuis l'époque Unix (estimé sur l'écran de fin).
    pub game_creation_ms: i64,
    /// File de la partie ; `None` sur l'écran de fin.
    pub queue_id: Option<i64>,
    /// Victoire du joueur.
    pub win: bool,
    /// Champion du joueur.
    pub player_champion_id: Option<i64>,
    /// Équipe du joueur (100 ou 200).
    pub team_id: Option<i64>,
    /// Participant du joueur ; `None` sur l'écran de fin.
    pub participant_id: Option<i64>,
}

/// Champions d'une partie par équipe : `{100: [...], 200: [...]}`.
pub type TeamPicks = BTreeMap<i64, Vec<i64>>;

/// Les parties de `matches?begIndex=0&endIndex=N`, la plus récente d'abord.
///
/// La charge imbrique les parties deux fois (`games.games`) et la liste `participants` de chaque
/// partie ne contient que le joueur du client. Une partie mal formée est sautée.
#[must_use]
pub fn recent_matches(response: &Value) -> Vec<RecentMatch> {
    let Some(games) = response
        .get("games")
        .and_then(|g| g.get("games")?.as_array())
    else {
        return Vec::new();
    };
    games.iter().filter_map(recent_match).collect()
}

fn recent_match(game: &Value) -> Option<RecentMatch> {
    let player = game.get("participants")?.as_array()?.first()?;
    Some(RecentMatch {
        game_id: game.get("gameId")?.as_i64()?,
        game_creation_ms: game.get("gameCreation")?.as_i64()?,
        queue_id: game.get("queueId").and_then(Value::as_i64),
        win: player.get("stats")?.get("win")?.as_bool()?,
        player_champion_id: player.get("championId").and_then(Value::as_i64),
        team_id: player.get("teamId").and_then(Value::as_i64),
        participant_id: player.get("participantId").and_then(Value::as_i64),
    })
}

/// Les 10 champions d'une partie (`games/{id}`) par équipe ; vide si le détail est indisponible ou de
/// forme inattendue.
#[must_use]
pub fn match_participants(response: &Value) -> TeamPicks {
    let Some(participants) = response.get("participants").and_then(Value::as_array) else {
        return TeamPicks::new();
    };
    let mut teams = TeamPicks::new();
    for participant in participants {
        let (Some(team), Some(champion)) = (
            participant.get("teamId").and_then(Value::as_i64),
            participant.get("championId").and_then(Value::as_i64),
        ) else {
            return TeamPicks::new();
        };
        teams.entry(team).or_default().push(champion);
    }
    teams
}

/// La partie de l'écran de fin (`eog-stats-block`), dans les formes de [`recent_matches`] et
/// [`match_participants`]. L'historique a ~5 min de retard sur l'écran de fin (mesuré le 2026-09-28).
///
/// Le bloc n'a pas d'heure de création : elle est estimée à `endOfGameTimestamp - gameLength`, le
/// début de la partie, ce qu'attend le filtre temporel (après la fin de la draft). `None` sans bloc
/// ou de forme inattendue.
#[must_use]
pub fn end_of_game_match(block: &Value) -> Option<(RecentMatch, TeamPicks)> {
    let mut participants = TeamPicks::new();
    let mut player_team = None;
    for team in block.get("teams")?.as_array()? {
        let team_id = team.get("teamId")?.as_i64()?;
        let champions = team
            .get("players")?
            .as_array()?
            .iter()
            .map(|p| p.get("championId")?.as_i64())
            .collect::<Option<Vec<_>>>()?;
        participants.insert(team_id, champions);
        if team.get("isPlayerTeam")?.as_bool()? {
            player_team = Some(team);
        }
    }
    let team = player_team?;
    let ended = block.get("endOfGameTimestamp")?.as_i64()?;
    let length_s = block.get("gameLength")?.as_i64()?;
    let found = RecentMatch {
        game_id: block.get("gameId")?.as_i64()?,
        game_creation_ms: ended - length_s * 1000,
        queue_id: None,
        win: team.get("isWinningTeam")?.as_bool()?,
        player_champion_id: block
            .get("localPlayer")
            .and_then(|p| p.get("championId")?.as_i64()),
        team_id: team.get("teamId").and_then(Value::as_i64),
        participant_id: None,
    };
    Some((found, participants))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn game(id: i64, win: bool) -> Value {
        json!({
            "gameId": id, "gameCreation": 1_000 + id, "queueId": 420,
            "participants": [{"championId": 266, "teamId": 100, "participantId": 3, "stats": {"win": win}}]
        })
    }

    #[test]
    fn parties_recentes_et_forme_inattendue() {
        let response = json!({"games": {"games": [game(1, true), {"gameId": 2}, game(3, false)]}});
        let matches = recent_matches(&response);
        assert_eq!(matches.len(), 2, "la partie sans participant est sautée");
        assert_eq!(matches[0].game_id, 1);
        assert!(matches[0].win);
        assert_eq!(matches[0].queue_id, Some(420));
        assert_eq!(matches[0].participant_id, Some(3));
        assert!(!matches[1].win);

        assert!(recent_matches(&json!({})).is_empty());
        assert!(recent_matches(&json!({"games": {"games": null}})).is_empty());
        assert!(recent_matches(&json!({"games": {"games": []}})).is_empty());
    }

    #[test]
    fn participants_par_equipe() {
        let response = json!({"participants": [
            {"teamId": 100, "championId": 1}, {"teamId": 200, "championId": 2},
            {"teamId": 100, "championId": 3},
        ]});
        let teams = match_participants(&response);
        assert_eq!(teams[&100], vec![1, 3]);
        assert_eq!(teams[&200], vec![2]);
    }

    #[test]
    fn participants_mal_formes_donnent_vide() {
        assert!(match_participants(&json!({})).is_empty());
        assert!(match_participants(&json!({"participants": "x"})).is_empty());
        let sans_champion =
            json!({"participants": [{"teamId": 100, "championId": 1}, {"teamId": 200}]});
        assert!(match_participants(&sans_champion).is_empty());
    }

    fn block() -> Value {
        json!({
            "gameId": 77, "endOfGameTimestamp": 2_000_000, "gameLength": 600,
            "localPlayer": {"championId": 266},
            "teams": [
                {"teamId": 100, "isPlayerTeam": true, "isWinningTeam": true,
                 "players": [{"championId": 1}, {"championId": 266}]},
                {"teamId": 200, "isPlayerTeam": false, "isWinningTeam": false,
                 "players": [{"championId": 2}]},
            ]
        })
    }

    #[test]
    fn partie_de_l_ecran_de_fin() {
        let (found, teams) = end_of_game_match(&block()).unwrap();
        assert_eq!(found.game_id, 77);
        assert_eq!(found.game_creation_ms, 2_000_000 - 600_000);
        assert!(found.win);
        assert_eq!(found.team_id, Some(100));
        assert_eq!(found.player_champion_id, Some(266));
        assert_eq!(found.queue_id, None);
        assert_eq!(found.participant_id, None);
        assert_eq!(teams[&100], vec![1, 266]);
        assert_eq!(teams[&200], vec![2]);
    }

    #[test]
    fn ecran_de_fin_inutilisable() {
        assert!(end_of_game_match(&json!({})).is_none());
        let mut sans_equipe_joueur = block();
        sans_equipe_joueur["teams"][0]["isPlayerTeam"] = json!(false);
        assert!(end_of_game_match(&sans_equipe_joueur).is_none());
        let mut sans_duree = block();
        sans_duree.as_object_mut().unwrap().remove("gameLength");
        assert!(end_of_game_match(&sans_duree).is_none());
    }
}
