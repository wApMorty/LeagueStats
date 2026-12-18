//! Écran Historique (`history_view` et `game_view` de `src/client/historique.py`) : les parties du compte
//! lues dans le client, et le détail d'une partie. Le client en sert 20 au plus ; la liste ne porte que le
//! joueur, le détail les dix. Une partie aussi capturée par le Live Coach renvoie vers sa page d'analyse.

use std::collections::BTreeSet;

use ls_domain::config::client::GAME_QUEUE_NAMES;
use ls_domain::view::{
    HistoryBan, HistoryGame, HistoryPlayer, HistoryRow, HistoryTeam, HistoryView,
};
use serde_json::Value;

use super::super::Champions;
use super::super::queue::truthy;
use super::super::text::{ago, clock, date_fr, fr, plural, thousands};
use super::{field, int, list, num, rounded, text, text_or_empty};

/// Emplacements d'objets ; `item6` est le trinket (`SLOTS`).
const SLOTS: [&str; 7] = [
    "item0", "item1", "item2", "item3", "item4", "item5", "item6",
];

/// Nom de chaque équipe (`TEAM_NAMES`).
const TEAM_NAMES: [(i64, &str); 2] = [(100, "Équipe bleue"), (200, "Équipe rouge")];

/// Objectifs d'une équipe, `(clé du client, libellé)` (`OBJECTIVES`).
const OBJECTIVES: [(&str, &str); 6] = [
    ("towerKills", "tours"),
    ("inhibitorKills", "inhibiteurs"),
    ("dragonKills", "dragons"),
    ("baronKills", "barons"),
    ("riftHeraldKills", "hérauts"),
    ("hordeKills", "larves"),
];

/// Instant de la partie : la seconde entière en dessous (pour la date) et au-dessus (pour l'âge, que le
/// Python tronque sur l'écart exact). Le client sert des millisecondes.
fn moment(game: &Value) -> Option<(i64, i64)> {
    let millis = int(game, "gameCreation")?;
    Some((millis.div_euclid(1000), -(-millis).div_euclid(1000)))
}

fn queue(game: &Value) -> Option<String> {
    let id = int(game, "queueId")?;
    Some(
        GAME_QUEUE_NAMES
            .iter()
            .find(|(known, _)| *known == id)
            .map_or_else(|| format!("File {id}"), |(_, name)| (*name).to_owned()),
    )
}

/// Sbires et monstres tués.
fn cs(stats: &Value) -> Option<i64> {
    Some(int(stats, "totalMinionsKilled")? + int(stats, "neutralMinionsKilled")?)
}

fn kda(stats: &Value) -> Option<String> {
    Some(format!(
        "{} / {} / {}",
        int(stats, "kills")?,
        int(stats, "deaths")?,
        int(stats, "assists")?
    ))
}

/// Les minutes de la partie, une au moins par seconde jouée (`max(durée, 1) / 60`).
#[allow(clippy::cast_precision_loss, reason = "une durée en secondes")]
fn minutes(game: &Value) -> Option<f64> {
    Some(int(game, "gameDuration")?.max(1) as f64 / 60.0)
}

#[allow(clippy::cast_precision_loss, reason = "des sbires")]
fn per_minute(count: i64, minutes: f64) -> String {
    fr(count as f64 / minutes, 1)
}

/// Une ligne de la liste ; `None` si la partie est illisible (`_row`).
fn row(
    game: &Value,
    captured: &BTreeSet<i64>,
    champions: &Champions,
    now_s: i64,
) -> Option<HistoryRow> {
    let me = field(game, "participants")?.as_array()?.first()?;
    let stats = field(me, "stats")?;
    let champion = int(me, "championId")?;
    let (floor, ceil) = moment(game)?;
    let game_id = int(game, "gameId")?;
    let minutes = minutes(game)?;
    let cs = cs(stats)?;
    Some(HistoryRow {
        game_id,
        href: format!("/historique/{game_id}"),
        win: truthy(field(stats, "win")?),
        champion: champions.name(champion),
        portrait: champions.image(champion),
        kda: kda(stats)?,
        cs: format!("{cs} ({}/min)", per_minute(cs, minutes)),
        duration: clock(int(game, "gameDuration")?),
        queue: queue(game)?,
        date: date_fr(floor),
        ago: ago(ceil, now_s),
        captured: captured.contains(&game_id),
    })
}

/// La liste des parties, de la plus récente à la plus ancienne. Une entrée illisible est passée : elle ne
/// doit pas masquer les autres. `None` si la réponse n'a pas la forme d'une liste de parties.
#[must_use]
pub fn history_view(
    matches: &Value,
    captured: &BTreeSet<i64>,
    champions: &Champions,
    now_s: i64,
) -> Option<HistoryView> {
    let games = list(field(matches, "games")?, "games")?;
    let rows: Vec<HistoryRow> = games
        .iter()
        .filter_map(|game| row(game, captured, champions, now_s))
        .collect();
    let wins = rows.iter().filter(|row| row.win).count();
    Some(HistoryView {
        empty: rows.is_empty(),
        summary: format!(
            "{} · {wins} V · {} D",
            plural(rows.len(), "partie"),
            rows.len() - wins
        ),
        captured: rows.iter().filter(|row| row.captured).count(),
        rows,
    })
}

/// Un joueur de la partie (`_player`).
fn player(
    participant: &Value,
    identity: &Value,
    mine: bool,
    most_damage: i64,
    champions: &Champions,
    minutes: f64,
) -> Option<HistoryPlayer> {
    let stats = field(participant, "stats")?;
    let who = field(identity, "player")?;
    let damage = int(stats, "totalDamageDealtToChampions")?;
    let champion = int(participant, "championId")?;
    let cs = cs(stats)?;
    let name = match text_or_empty(who, "gameName")? {
        "" => text(who, "summonerName")?,
        name => name,
    };
    let mut build = Vec::new();
    for slot in SLOTS {
        let item = int(stats, slot)?;
        if item != 0 {
            build.push(item);
        }
    }
    #[allow(clippy::cast_precision_loss, reason = "des dégâts")]
    let damage_percent = if most_damage == 0 {
        0
    } else {
        rounded(100.0 * damage as f64 / most_damage as f64)
    };
    Some(HistoryPlayer {
        mine,
        name: name.to_owned(),
        tag: text_or_empty(who, "tagLine")?.to_owned(),
        champion: champions.name(champion),
        portrait: champions.image(champion),
        level: int(stats, "champLevel")?,
        kda: kda(stats)?,
        cs,
        cs_min: per_minute(cs, minutes),
        gold: thousands(rounded(num(stats, "goldEarned")?)),
        damage: thousands(damage),
        damage_percent,
        vision: int(stats, "visionScore")?,
        build,
    })
}

/// Une équipe (`game_view`, boucle des équipes).
fn team(
    team: &Value,
    participants: &[Value],
    identities: &[(i64, &Value)],
    mine: Option<i64>,
    most_damage: i64,
    champions: &Champions,
    minutes: f64,
) -> Option<HistoryTeam> {
    let id = int(team, "teamId")?;
    let mut players = Vec::new();
    for participant in participants {
        if int(participant, "teamId")? != id {
            continue;
        }
        let pid = int(participant, "participantId")?;
        let identity = identities.iter().rev().find(|(known, _)| *known == pid)?.1;
        players.push(player(
            participant,
            identity,
            Some(pid) == mine,
            most_damage,
            champions,
            minutes,
        )?);
    }
    let mut bans = Vec::new();
    for ban in list(team, "bans")? {
        let champion = int(ban, "championId")?;
        if champion > 0 {
            bans.push(HistoryBan {
                name: champions.name(champion),
                portrait: champions.image(champion),
            });
        }
    }
    let mut objectives = Vec::new();
    for (key, label) in OBJECTIVES {
        objectives.push((int(team, key)?, label.to_owned()));
    }
    Some(HistoryTeam {
        name: TEAM_NAMES
            .iter()
            .find(|(known, _)| *known == id)
            .map_or_else(|| format!("Équipe {id}"), |(_, name)| (*name).to_owned()),
        win: text(team, "win")? == "Win",
        has_me: players.iter().any(|p| p.mine),
        players,
        objectives,
        bans,
    })
}

/// Le détail d'une partie : les deux équipes, leurs objectifs, leurs bannissements, les dix joueurs.
/// `puuid` repère le joueur parmi les dix. `None` si la réponse est incomplète.
#[must_use]
pub fn game_view(
    game: &Value,
    puuid: &str,
    captured: &BTreeSet<i64>,
    champions: &Champions,
    now_s: i64,
) -> Option<HistoryGame> {
    let mut identities = Vec::new();
    for identity in list(game, "participantIdentities")? {
        identities.push((int(identity, "participantId")?, identity));
    }
    let participants = list(game, "participants")?;
    let minutes = minutes(game)?;
    let mut most_damage = None;
    for participant in participants {
        let damage = int(field(participant, "stats")?, "totalDamageDealtToChampions")?;
        most_damage = Some(most_damage.map_or(damage, |best: i64| best.max(damage)));
    }
    let most_damage = most_damage?;
    let mut mine = None;
    for participant in participants {
        let pid = int(participant, "participantId")?;
        let identity = identities.iter().rev().find(|(known, _)| *known == pid)?.1;
        let who = field(identity, "player")?;
        if field(who, "puuid").and_then(Value::as_str) == Some(puuid) {
            mine = Some(pid);
            break;
        }
    }
    let mut teams = Vec::new();
    for entry in list(game, "teams")? {
        teams.push(team(
            entry,
            participants,
            &identities,
            mine,
            most_damage,
            champions,
            minutes,
        )?);
    }
    let mine_team = teams.iter().find(|team| team.has_me);
    let game_id = int(game, "gameId")?;
    let (floor, ceil) = moment(game)?;
    Some(HistoryGame {
        game_id,
        result: mine_team.map(|team| if team.win { "Victoire" } else { "Défaite" }.to_owned()),
        win: mine_team.is_some_and(|team| team.win),
        queue: queue(game)?,
        duration: clock(int(game, "gameDuration")?),
        date: date_fr(floor),
        ago: ago(ceil, now_s),
        captured: captured.contains(&game_id),
        teams,
    })
}
