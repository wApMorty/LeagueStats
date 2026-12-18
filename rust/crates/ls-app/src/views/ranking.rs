//! Classement des dix joueurs d'une partie par impact ΔP (`ranking` de `src/client/classement.py`,
//! SPEC-32 §4.1). Module pur : les lignes d'impact, le brut de la partie, les postes et les portraits
//! entrent, les équipes classées sortent. La page de la partie en fait ses barres.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use ls_db::repo::games::GameImpactRow;
use ls_domain::config::client::ROLE_LABELS;
use ls_model::raw::Game;

use super::Champions;

/// Un joueur classé, avec son impact brut.
#[derive(Debug, Clone, PartialEq)]
pub struct Ranked {
    /// Rang dans son équipe, à partir de 1.
    pub rank: usize,
    /// Impact cumulé (ΔP).
    pub impact: f64,
    /// Champion.
    pub champion: String,
    /// Portrait.
    pub portrait: Option<String>,
    /// Poste affiché.
    pub role: Option<String>,
    /// « 7 / 2 / 5 ».
    pub kda: String,
    /// C'est le joueur.
    pub me: bool,
    /// `MVP` ou `ACE` pour le premier de son équipe.
    pub badge: Option<&'static str>,
}

/// Une équipe classée.
#[derive(Debug, Clone, PartialEq)]
pub struct RankedTeam {
    /// Équipe victorieuse.
    pub win: bool,
    /// Équipe du joueur.
    pub mine: bool,
    /// Ses joueurs, du plus au moins impactant.
    pub players: Vec<Ranked>,
}

/// Le libellé court d'un poste (`ROLE_LABELS.get(role)`).
pub(crate) fn role_label(role: Option<&str>) -> Option<String> {
    let role = role?;
    ROLE_LABELS
        .iter()
        .find(|(key, _)| *key == role)
        .map(|(_, label)| (*label).to_owned())
}

/// Les deux équipes classées par ΔP cumulé, la plus proche (celle de `pid`) d'abord. `None` sans ligne
/// d'impact ou si le brut de la partie est illisible (une équipe sans résultat).
#[must_use]
pub fn ranking(
    rows: &[GameImpactRow],
    game: &Game,
    roles: &BTreeMap<i64, String>,
    pid: i64,
    champions: &Champions,
) -> Option<Vec<RankedTeam>> {
    if rows.is_empty() {
        return None;
    }
    let mut impact: BTreeMap<i64, f64> = BTreeMap::new();
    for row in rows {
        *impact.entry(row.participant_id).or_default() += row.delta_p;
    }
    let mut teams = teams(game, roles, pid, champions, &impact)?;
    let mut wins: Vec<bool> = teams.iter().map(|team| team.win).collect();
    wins.sort_unstable();
    // Un remake (deux équipes identiques) n'a aucun badge.
    if wins == [false, true] {
        for team in &mut teams {
            if let Some(first) = team.players.first_mut() {
                first.badge = Some(if team.win { "MVP" } else { "ACE" });
            }
        }
    }
    teams.sort_by_key(|team| !team.mine);
    Some(teams)
}

/// Les équipes du brut, dans l'ordre où elles apparaissent, joueurs triés par ΔP décroissant puis par
/// `participantId`.
fn teams(
    game: &Game,
    roles: &BTreeMap<i64, String>,
    pid: i64,
    champions: &Champions,
    impact: &BTreeMap<i64, f64>,
) -> Option<Vec<RankedTeam>> {
    let mut order: Vec<i64> = Vec::new();
    for participant in &game.participants {
        if !order.contains(&participant.team_id) {
            order.push(participant.team_id);
        }
    }
    let mut teams = Vec::new();
    for team_id in order {
        let members: Vec<_> = game
            .participants
            .iter()
            .filter(|p| p.team_id == team_id)
            .collect();
        let mut players: Vec<(i64, Ranked)> = Vec::new();
        for participant in &members {
            let stats = &participant.stats;
            let kda = format!("{} / {} / {}", stats.kills?, stats.deaths?, stats.assists?);
            players.push((
                participant.participant_id,
                Ranked {
                    rank: 0,
                    impact: impact
                        .get(&participant.participant_id)
                        .copied()
                        .unwrap_or(0.0),
                    champion: champions.name(participant.champion_id),
                    portrait: champions.image(participant.champion_id),
                    role: role_label(roles.get(&participant.participant_id).map(String::as_str)),
                    kda,
                    me: participant.participant_id == pid,
                    badge: None,
                },
            ));
        }
        players.sort_by(|(a_id, a), (b_id, b)| {
            b.impact
                .partial_cmp(&a.impact)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a_id.cmp(b_id))
        });
        let mine = players.iter().any(|(_, player)| player.me);
        let players: Vec<Ranked> = players
            .into_iter()
            .enumerate()
            .map(|(index, (_, mut player))| {
                player.rank = index + 1;
                player
            })
            .collect();
        teams.push(RankedTeam {
            win: members.first()?.stats.win?,
            mine,
            players,
        });
    }
    Some(teams)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn game(wins: [bool; 2]) -> Game {
        let participants: Vec<_> = (1..=4)
            .map(|id| {
                json!({
                    "participantId": id, "teamId": if id <= 2 { 100 } else { 200 }, "championId": id,
                    "stats": {"win": wins[usize::from(id > 2)], "kills": id, "deaths": 1, "assists": 0}
                })
            })
            .collect();
        serde_json::from_value(json!({"participants": participants})).unwrap()
    }

    fn row(participant_id: i64, delta_p: f64) -> GameImpactRow {
        GameImpactRow {
            game_id: 1,
            participant_id,
            event_ms: 0,
            event_type: "kill".to_owned(),
            delta_p,
            model_version: "wp-x+c3".to_owned(),
        }
    }

    #[test]
    fn les_equipes_se_classent_par_impact_puis_participant_la_mienne_d_abord() {
        let rows = [row(1, 0.01), row(2, 0.03), row(3, -0.02), row(4, -0.02)];
        let champions = Champions::default();
        let roles = BTreeMap::from([(2, "top".to_owned())]);
        let teams = ranking(&rows, &game([false, true]), &roles, 4, &champions).unwrap();
        // L'équipe du joueur 4 (200, victorieuse) d'abord ; à impact égal, le plus petit participant.
        assert_eq!(
            teams[0]
                .players
                .iter()
                .map(|p| p.kda.as_str())
                .collect::<Vec<_>>(),
            ["3 / 1 / 0", "4 / 1 / 0"]
        );
        assert!(teams[0].mine && teams[0].win && !teams[1].mine);
        assert_eq!(teams[1].players[0].role.as_deref(), Some("Top"));
        assert_eq!(
            (teams[0].players[0].badge, teams[1].players[0].badge),
            (Some("MVP"), Some("ACE"))
        );
        assert_eq!(
            teams[1].players.iter().map(|p| p.rank).collect::<Vec<_>>(),
            [1, 2]
        );
        assert!(teams[0].players[1].me);
    }

    #[test]
    fn un_remake_n_a_pas_de_badge_et_sans_impact_il_n_y_a_pas_de_classement() {
        let rows = [row(1, 0.01)];
        let champions = Champions::default();
        let remake = ranking(&rows, &game([true, true]), &BTreeMap::new(), 1, &champions).unwrap();
        assert!(
            remake
                .iter()
                .flat_map(|t| &t.players)
                .all(|p| p.badge.is_none())
        );
        assert!(ranking(&[], &game([true, false]), &BTreeMap::new(), 1, &champions).is_none());
    }
}
