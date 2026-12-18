//! L'écran Parties : la liste des parties capturées, de la plus récente à la plus ancienne (`games_view`
//! de `src/client/review.py`, SPEC-21 §4.4). Une partie au brut illisible est passée : elle ne doit pas
//! masquer les autres.

use std::collections::BTreeMap;

use ls_db::repo::games::{CapturedGame, GameImpactRow};
use ls_db::repo::ranks::RankAfterGame;
use ls_domain::view::{GameListRow, GamesView};
use ls_model::raw::Game;

use super::Champions;
use super::game::{duration_of, ended_s, opponent_of, player_impact, pts, queue_name};
use super::ranking::role_label;
use super::text::{ago, clock, date_fr, plural, signed};

/// Ce que la base sait d'une partie de la liste, en dehors de son brut.
#[derive(Debug, Clone, Default)]
pub struct ListReads {
    /// Poste de chaque participant (vide si la partie n'est pas analysée).
    pub roles: BTreeMap<i64, String>,
    /// Les lignes d'impact de la partie.
    pub rows: Vec<GameImpactRow>,
    /// La photo de rang prise à la fin de la partie.
    pub rank: Option<RankAfterGame>,
}

/// La variation de LP d'une partie : « +18 LP », « 0 LP » ; `None` si elle est inconnue.
fn lp_text(rank: Option<&RankAfterGame>) -> Option<String> {
    let delta = rank?.lp_delta?;
    #[allow(clippy::cast_precision_loss)]
    Some(if delta == 0 {
        "0 LP".to_owned()
    } else {
        format!("{} LP", signed(delta as f64, 0))
    })
}

/// La ligne d'une partie ; `None` si son brut est illisible (`_row`).
fn row(
    record: &CapturedGame,
    reads: &ListReads,
    champions: &Champions,
    now_s: i64,
) -> Option<GameListRow> {
    let game: Game = serde_json::from_str(&record.game).ok()?;
    let pid = record.participant_id?;
    let me = game.participants.iter().find(|p| p.participant_id == pid)?;
    let stats = &me.stats;
    let kda = format!("{} / {} / {}", stats.kills?, stats.deaths?, stats.assists?);
    let ended = ended_s(record, &game);
    Some(GameListRow {
        game_id: record.id,
        href: format!("/parties/{}", record.id),
        win: stats.win?,
        champion: champions.name(me.champion_id),
        portrait: champions.image(me.champion_id),
        role: role_label(reads.roles.get(&pid).map(String::as_str)),
        opponent: opponent_of(&game, &reads.roles, pid).map(|p| champions.name(p.champion_id)),
        kda,
        duration: clock(duration_of(record, &game)),
        queue: queue_name(record.queue_id),
        date: date_fr(ended),
        ago: ago(ended, now_s),
        lp: lp_text(reads.rank.as_ref()),
        impact: player_impact(&reads.rows, pid).map(|impact| format!("{} pts", pts(impact))),
    })
}

/// La liste des parties capturées. `games` : les parties et ce que la base en sait, de la plus récente à
/// la plus ancienne.
#[must_use]
pub fn games_view(
    games: &[(CapturedGame, ListReads)],
    champions: &Champions,
    now_s: i64,
) -> GamesView {
    let rows: Vec<GameListRow> = games
        .iter()
        .filter_map(|(record, reads)| row(record, reads, champions, now_s))
        .collect();
    let wins = rows.iter().filter(|row| row.win).count();
    GamesView {
        empty: rows.is_empty(),
        summary: format!(
            "{} capturée{} · {wins} V · {} D",
            plural(rows.len(), "partie"),
            if rows.len() > 1 { "s" } else { "" },
            rows.len() - wins,
        ),
        rows,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn record(id: i64, game: &str) -> CapturedGame {
        CapturedGame {
            id,
            queue_id: 420,
            created_ms: 1_795_168_800_000,
            duration_s: Some(1935),
            participant_id: Some(1),
            game: game.to_owned(),
            timeline: None,
        }
    }

    fn game(win: bool) -> String {
        json!({"participants": [
            {"participantId": 1, "teamId": 100, "championId": 1,
             "stats": {"win": win, "kills": 7, "deaths": 2, "assists": 5}},
            {"participantId": 2, "teamId": 200, "championId": 2,
             "stats": {"win": !win, "kills": 1, "deaths": 7, "assists": 1}},
        ]})
        .to_string()
    }

    #[test]
    fn une_partie_illisible_est_passee_sans_masquer_les_autres() {
        let games = [
            (record(1, &game(true)), ListReads::default()),
            (record(2, "pas du json"), ListReads::default()),
            (record(3, &game(false)), ListReads::default()),
        ];
        let view = games_view(&games, &Champions::default(), 1_795_168_800 + 1935 + 7200);
        assert!(!view.empty);
        assert_eq!(view.rows.len(), 2);
        assert_eq!(view.summary, "2 parties capturées · 1 V · 1 D");
        let first = &view.rows[0];
        assert_eq!(first.href, "/parties/1");
        assert_eq!(
            (
                first.kda.as_str(),
                first.duration.as_str(),
                first.queue.as_str()
            ),
            ("7 / 2 / 5", "32:15", "Classée solo/duo")
        );
        assert_eq!(
            (first.date.as_str(), first.ago.as_str()),
            ("20 nov.", "il y a 2 h")
        );
        assert_eq!((&first.lp, &first.impact), (&None, &None));
        assert_eq!(first.champion, "Champion 1");
    }

    #[test]
    fn sans_partie_lisible_la_liste_est_vide() {
        let view = games_view(&[], &Champions::default(), 0);
        assert!(view.empty && view.rows.is_empty());
        assert_eq!(view.summary, "0 partie capturée · 0 V · 0 D");
    }

    #[test]
    fn le_lp_et_l_impact_se_disent_avec_leurs_signes() {
        let reads = |lp_delta| ListReads {
            rows: vec![GameImpactRow {
                game_id: 1,
                participant_id: 1,
                event_ms: 0,
                event_type: "kill".to_owned(),
                delta_p: 0.0421,
                model_version: "wp-x+c3".to_owned(),
            }],
            rank: Some(RankAfterGame {
                queue: "RANKED_SOLO_5x5".to_owned(),
                tier: "EMERALD".to_owned(),
                division: Some("II".to_owned()),
                lp: 40,
                lp_delta,
            }),
            ..ListReads::default()
        };
        let games = [
            (record(1, &game(true)), reads(Some(18))),
            (record(2, &game(true)), reads(Some(0))),
            (record(3, &game(true)), reads(Some(-14))),
            (record(4, &game(true)), reads(None)),
        ];
        let view = games_view(&games, &Champions::default(), 0);
        let lp: Vec<_> = view.rows.iter().map(|row| row.lp.as_deref()).collect();
        assert_eq!(lp, [Some("+18 LP"), Some("0 LP"), Some("−14 LP"), None]);
        assert_eq!(view.rows[0].impact.as_deref(), Some("+4,2 pts"));
    }
}
