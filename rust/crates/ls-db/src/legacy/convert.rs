//! Conversions de la base Python vers les lignes des dépôts (SPEC-62 §4.3).
//!
//! Aucune lecture ni écriture ici : `source` fournit les lignes, `import` écrit le résultat.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;

use ls_domain::Role;

use super::ImportError;
use super::Scope;
use super::source::SourceRows;
use crate::repo::coaching::{CoachingGoalRow, GameFindingRow, GoalVerdictRow};
use crate::repo::games::{AccountRow, GameImpactRow, GameMetricRow, GameRow, RawGame};
use crate::repo::plans::GamePlanRow;
use crate::repo::predictions::{PredictionPickRow, PredictionRow};
use crate::repo::ranks::RankSnapshotRow;
use crate::repo::reference::{
    ChampionRoleRow, ChampionRow, ChampionScoreRow, MatchupRow, SynergyRow,
};

/// Convertit un horodatage Python en millisecondes depuis l'époque Unix (UTC).
///
/// Accepte RFC 3339 (`2026-12-09T10:00:00+00:00`, microsecondes facultatives) et la forme naïve
/// `2026-12-09 10:00:00.123456`, lue en UTC. Les microsecondes sont tronquées à la milliseconde.
#[must_use]
pub fn parse_timestamp_ms(value: &str) -> Option<i64> {
    if let Ok(timestamp) = value.parse::<jiff::Timestamp>() {
        return Some(timestamp.as_millisecond());
    }
    let civil = value.parse::<jiff::civil::DateTime>().ok()?;
    let timestamp = jiff::tz::TimeZone::UTC.to_timestamp(civil).ok()?;
    Some(timestamp.as_millisecond())
}

/// Choix d'une prédiction : alliés (champion, poste si `ally_lanes` est renseigné) et ennemis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picks {
    /// Alliés, dans l'ordre du CSV.
    pub ally: Vec<(i64, Option<Role>)>,
    /// Ennemis, dans l'ordre du CSV.
    pub enemy: Vec<i64>,
}

/// Découpe les listes CSV d'une prédiction (`ally_champions`, `enemy_champions`, `ally_lanes`).
///
/// Chaque liste fait exactement cinq éléments, les postes alliés sont validés. `prediction_id`
/// ne sert qu'à nommer la prédiction dans l'erreur.
///
/// # Errors
///
/// [`ImportError::BadCsv`] si une liste ne fait pas cinq éléments, si un identifiant n'est pas un
/// entier, ou si un poste n'est pas un poste de jeu.
pub fn split_picks(
    prediction_id: i64,
    ally: &str,
    enemy: &str,
    ally_lanes: Option<&str>,
) -> Result<Picks, ImportError> {
    let key = prediction_id.to_string();
    let bad = |value: &str| ImportError::BadCsv {
        table: "predictions",
        key: key.clone(),
        value: value.to_owned(),
    };
    let champions = |list: &str| -> Result<Vec<i64>, ImportError> {
        let items = list
            .split(',')
            .map(str::parse::<i64>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| bad(list))?;
        if items.len() == 5 {
            Ok(items)
        } else {
            Err(bad(list))
        }
    };
    let allies = champions(ally)?;
    let enemies = champions(enemy)?;
    let roles: Vec<Option<Role>> = match ally_lanes {
        None => vec![None; 5],
        Some(lanes) => {
            let roles = lanes
                .split(',')
                .map(|lane| lane.parse::<Role>().map(Some).map_err(|_| bad(lanes)))
                .collect::<Result<Vec<_>, _>>()?;
            if roles.len() != 5 {
                return Err(bad(lanes));
            }
            roles
        }
    };
    Ok(Picks {
        ally: allies.into_iter().zip(roles).collect(),
        enemy: enemies,
    })
}

/// Lignes des dépôts, prêtes à écrire, plus les octets des bruts avant compression.
#[derive(Debug, Default)]
pub(crate) struct Converted {
    pub champions: Vec<ChampionRow>,
    pub champion_roles: Vec<ChampionRoleRow>,
    pub matchups: Vec<MatchupRow>,
    pub synergies: Vec<SynergyRow>,
    pub champion_scores: Vec<ChampionScoreRow>,
    pub accounts: Vec<AccountRow>,
    pub games: Vec<(GameRow, RawGame)>,
    pub predictions: Vec<PredictionRow>,
    pub prediction_picks: Vec<PredictionPickRow>,
    pub rank_snapshots: Vec<RankSnapshotRow>,
    pub coaching_goals: Vec<CoachingGoalRow>,
    pub goal_verdicts: Vec<GoalVerdictRow>,
    pub game_findings: Vec<GameFindingRow>,
    pub game_metrics: Vec<GameMetricRow>,
    pub game_impacts: Vec<GameImpactRow>,
    pub game_plans: Vec<GamePlanRow>,
    pub raw_bytes_before: u64,
}

/// Convertit les lignes lues du périmètre demandé. Les bruts sont déplacés hors de `src`
/// (`mem::take`) : les longueurs des vecteurs restent celles de la source.
pub(crate) fn convert(src: &mut SourceRows, scope: Scope) -> Result<Converted, ImportError> {
    let mut out = Converted::default();
    if scope.reference {
        reference(src, &mut out)?;
    }
    if scope.personal {
        personal(src, &mut out)?;
        personal_metrics(src, &mut out)?;
    }
    Ok(out)
}

fn reference(src: &SourceRows, out: &mut Converted) -> Result<(), ImportError> {
    for c in &src.champions {
        out.champions.push(ChampionRow {
            id: c.id,
            slug: c.key.clone(),
            name: c.name.clone(),
            title: c.title.clone(),
        });
    }
    for l in &src.champion_lanes {
        out.champion_roles.push(ChampionRoleRow {
            champion_id: l.champion,
            role: parse_role("champion_lanes", l.champion, Some(l.lane.as_str()))?,
            share: l.share,
        });
    }
    for m in &src.matchups {
        out.matchups.push(MatchupRow {
            champion_id: m.champion,
            enemy_id: m.enemy,
            role: parse_role(
                "matchups",
                format!("{}/{}", m.champion, m.enemy),
                m.lane.as_deref(),
            )?,
            winrate: m.winrate,
            delta1: m.delta1,
            delta2: m.delta2,
            pickrate: m.pickrate,
            games: m.games,
        });
    }
    for s in &src.synergies {
        out.synergies.push(SynergyRow {
            champion_id: s.champion,
            ally_id: s.ally,
            role: parse_role(
                "synergies",
                format!("{}/{}", s.champion, s.ally),
                s.lane.as_deref(),
            )?,
            winrate: s.winrate,
            delta1: s.delta1,
            delta2: s.delta2,
            pickrate: s.pickrate,
            games: s.games,
        });
    }
    for s in &src.champion_scores {
        out.champion_scores.push(ChampionScoreRow {
            champion_id: s.id,
            scope: parse_scope(s.id, &s.lane)?,
            avg_delta2: s.avg_delta2,
            variance: s.variance,
            coverage: s.coverage,
            peak_impact: s.peak_impact,
            volatility: s.volatility,
            target_ratio: s.target_ratio,
        });
    }
    Ok(())
}

fn personal(src: &mut SourceRows, out: &mut Converted) -> Result<(), ImportError> {
    let puuids = account_puuids(src)?;
    let ids: BTreeMap<String, i64> = puuids.into_iter().zip(1_i64..).collect();
    for (puuid, id) in &ids {
        out.accounts.push(AccountRow {
            id: *id,
            puuid: puuid.clone(),
        });
    }

    for g in &mut src.game_records {
        let account_id = account_of(
            &ids,
            "game_records",
            g.game_id,
            required_puuid("game_records", g.game_id, g.puuid.as_deref())?,
        )?;
        let raw = RawGame {
            game: std::mem::take(&mut g.raw_game),
            timeline: g.raw_timeline.take(),
            eog: g.raw_eog.take(),
        };
        let before = raw.game.len()
            + raw.timeline.as_deref().map_or(0, str::len)
            + raw.eog.as_deref().map_or(0, str::len);
        out.raw_bytes_before += u64::try_from(before).unwrap_or(u64::MAX);
        out.games.push((
            GameRow {
                id: g.game_id,
                account_id,
                queue_id: g.queue_id,
                created_ms: ts("game_records", g.game_id, &g.game_creation_utc)?,
                duration_s: g.duration_s,
                participant_id: g.player_participant_id,
                captured_ms: ts("game_records", g.game_id, &g.captured_utc)?,
            },
            raw,
        ));
    }

    for p in &src.predictions {
        let account_id = match p.puuid.as_deref() {
            Some(puuid) => Some(account_of(&ids, "predictions", p.id, puuid)?),
            None => None,
        };
        out.predictions.push(PredictionRow {
            id: p.id,
            account_id,
            created_ms: ts("predictions", p.id, &p.created_utc)?,
            game_id: p.game_id,
            strategy: p.strategy.clone(),
            model_version: p.model_version.clone(),
            probability: p.predicted_probability,
            outcome: p.outcome.map(|v| v != 0),
            recommended_champion_id: p.recommended_champion_id,
            picked_champion_id: p.picked_champion_id,
            adherence_gap_pts: p.adherence_gap_pts,
        });
        let picks = split_picks(
            p.id,
            &p.ally_champions,
            &p.enemy_champions,
            p.ally_lanes.as_deref(),
        )?;
        push_picks(out, p.id, picks);
    }

    for r in &src.rank_snapshots {
        let account_id = account_of(
            &ids,
            "rank_snapshots",
            r.id,
            required_puuid("rank_snapshots", r.id, r.puuid.as_deref())?,
        )?;
        out.rank_snapshots.push(RankSnapshotRow {
            id: r.id,
            account_id,
            captured_ms: ts("rank_snapshots", r.id, &r.captured_utc)?,
            queue: r.queue.clone(),
            tier: r.tier.clone(),
            division: r.division.clone(),
            lp: r.lp,
            wins: r.wins,
            losses: r.losses,
            lp_delta: r.lp_delta,
            game_id: r.game_id,
        });
    }

    Ok(())
}

/// Objectifs, verdicts, constats, métriques, impacts et plans : tables liées aux parties.
fn personal_metrics(src: &SourceRows, out: &mut Converted) -> Result<(), ImportError> {
    for g in &src.coaching_goals {
        out.coaching_goals.push(CoachingGoalRow {
            id: g.id,
            metric: g.metric.clone(),
            role: parse_role("coaching_goals", g.id, Some(g.role.as_str()))?,
            target: g.target,
            origin: g.origin.clone(),
            status: g.status.clone(),
            reference: g.reference.clone(),
            started_ms: ts("coaching_goals", g.id, &g.started_utc)?,
            acquired_ms: ts_opt("coaching_goals", g.id, g.acquired_utc.as_deref())?,
        });
    }
    for v in &src.goal_verdicts {
        out.goal_verdicts.push(GoalVerdictRow {
            goal_id: v.goal_id,
            game_id: v.game_id,
            value: v.value,
            held: v.held != 0,
        });
    }
    for f in &src.game_findings {
        out.game_findings.push(GameFindingRow {
            game_id: f.game_id,
            metric: f.metric.clone(),
            polarity: f.polarity.clone(),
            z: f.z,
            reference: f.reference.clone(),
            rank: f.rank,
        });
    }
    for m in &src.game_metrics {
        out.game_metrics.push(GameMetricRow {
            game_id: m.game_id,
            participant_id: m.participant_id,
            metric: m.metric.clone(),
            is_player: m.is_player != 0,
            role: m.role.clone(),
            champion_id: m.champion_id,
            value: m.value,
            norm_mean: m.norm_mean,
            norm_sd: m.norm_sd,
            norm_n: m.norm_n,
            z_norm: m.z_norm,
            objective_value: m.objective_value,
            objective_sd: m.objective_sd,
            objective_source: m.objective_source.clone(),
            z_objective: m.z_objective,
            grid_version: m.grid_version,
        });
    }
    for i in &src.game_impact {
        out.game_impacts.push(GameImpactRow {
            game_id: i.game_id,
            participant_id: i.participant_id,
            event_ms: i.event_time_ms,
            event_type: i.event_type.clone(),
            delta_p: i.delta_p,
            model_version: i.model_version.clone(),
        });
    }
    for p in &src.game_plans {
        out.game_plans.push(GamePlanRow {
            id: p.id,
            champion_id: p.champion,
            role: parse_role("game_plans", p.id, Some(p.role.as_str()))?,
            opponent_id: p.opponent,
            identity: p.identity.clone(),
            power_spikes: p.power_spikes.clone(),
            prio_1: p.prio_1.clone(),
            prio_2: p.prio_2.clone(),
            prio_3: p.prio_3.clone(),
            prio_note: p.prio_note.clone(),
            wave_plan: p.wave_plan.clone(),
            wave_note: p.wave_note.clone(),
            threats: p.threats.clone(),
            mid_game: p.mid_game.clone(),
            source: p.source.clone(),
            updated_ms: ts("game_plans", p.id, &p.updated_utc)?,
        });
    }
    Ok(())
}

/// Écrit les choix d'une prédiction : alliés avec leur poste, puis ennemis, par emplacement.
fn push_picks(out: &mut Converted, prediction_id: i64, picks: Picks) {
    for ((champion_id, role), slot) in picks.ally.into_iter().zip(0_i64..) {
        out.prediction_picks.push(PredictionPickRow {
            prediction_id,
            side: "ally".to_owned(),
            slot,
            champion_id,
            role: role.map(|r| r.as_str().to_owned()),
        });
    }
    for (champion_id, slot) in picks.enemy.into_iter().zip(0_i64..) {
        out.prediction_picks.push(PredictionPickRow {
            prediction_id,
            side: "enemy".to_owned(),
            slot,
            champion_id,
            role: None,
        });
    }
}

/// `puuid` distincts des trois tables, triés. Une partie ou un relevé sans `puuid` est refusé
/// (décision D2) ; une prédiction sans `puuid` n'a pas de compte (extrait anonymisé).
fn account_puuids(src: &SourceRows) -> Result<BTreeSet<String>, ImportError> {
    let mut puuids = BTreeSet::new();
    for g in &src.game_records {
        let puuid = required_puuid("game_records", g.game_id, g.puuid.as_deref())?;
        puuids.insert(puuid.to_owned());
    }
    for r in &src.rank_snapshots {
        let puuid = required_puuid("rank_snapshots", r.id, r.puuid.as_deref())?;
        puuids.insert(puuid.to_owned());
    }
    for p in &src.predictions {
        if let Some(puuid) = p.puuid.as_deref() {
            puuids.insert(puuid.to_owned());
        }
    }
    Ok(puuids)
}

fn required_puuid<'a>(
    table: &'static str,
    key: i64,
    puuid: Option<&'a str>,
) -> Result<&'a str, ImportError> {
    puuid.ok_or_else(|| ImportError::BadValue {
        table,
        key: key.to_string(),
        value: "puuid NULL".to_owned(),
    })
}

fn account_of(
    ids: &BTreeMap<String, i64>,
    table: &'static str,
    key: i64,
    puuid: &str,
) -> Result<i64, ImportError> {
    ids.get(puuid)
        .copied()
        .ok_or_else(|| ImportError::BadValue {
            table,
            key: key.to_string(),
            value: puuid.to_owned(),
        })
}

/// Rôle de jeu d'une valeur de la base Python ; `None` (NULL) est refusé.
fn parse_role(
    table: &'static str,
    key: impl Display,
    lane: Option<&str>,
) -> Result<String, ImportError> {
    let value = lane.unwrap_or("NULL");
    match value.parse::<Role>() {
        Ok(role) => Ok(role.as_str().to_owned()),
        Err(_) => Err(ImportError::BadValue {
            table,
            key: key.to_string(),
            value: value.to_owned(),
        }),
    }
}

/// Portée d'un score : `all` ou un poste.
fn parse_scope(champion_id: i64, lane: &str) -> Result<String, ImportError> {
    if lane == "all" {
        Ok(lane.to_owned())
    } else {
        parse_role("champion_scores", champion_id, Some(lane))
    }
}

fn ts(table: &'static str, key: impl Display, value: &str) -> Result<i64, ImportError> {
    parse_timestamp_ms(value).ok_or_else(|| ImportError::BadTimestamp {
        table,
        key: key.to_string(),
        value: value.to_owned(),
    })
}

fn ts_opt(
    table: &'static str,
    key: impl Display,
    value: Option<&str>,
) -> Result<Option<i64>, ImportError> {
    value.map(|v| ts(table, key, v)).transpose()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn horodatage_rfc_3339_avec_et_sans_microsecondes() {
        // 2026-12-01 10:00:00 UTC, puis +250 ms : la fraction est tronquée à la milliseconde.
        let base = parse_timestamp_ms("2026-12-01T10:00:00+00:00").unwrap();
        assert_eq!(
            parse_timestamp_ms("2026-12-01T10:00:00.250000+00:00"),
            Some(base + 250)
        );
        assert_eq!(parse_timestamp_ms("2026-12-01T10:00:00Z"), Some(base));
    }

    #[test]
    fn horodatage_naif_lu_en_utc() {
        let base = parse_timestamp_ms("2026-12-01T10:00:00+00:00").unwrap();
        assert_eq!(parse_timestamp_ms("2026-12-01 10:00:00"), Some(base));
        assert_eq!(
            parse_timestamp_ms("2026-12-01 10:00:00.123456"),
            Some(base + 123)
        );
    }

    #[test]
    fn horodatage_illisible_refuse() {
        assert_eq!(parse_timestamp_ms("pas une date"), None);
        assert_eq!(parse_timestamp_ms(""), None);
    }

    #[test]
    fn split_picks_decoupe_cinq_alliés_et_cinq_ennemis() {
        let picks = split_picks(
            1,
            "11,22,33,44,55",
            "6,7,8,9,10",
            Some("top,jungle,middle,bottom,support"),
        )
        .unwrap();
        assert_eq!(picks.ally[0], (11, Some(Role::Top)));
        assert_eq!(picks.ally[4], (55, Some(Role::Support)));
        assert_eq!(picks.enemy, vec![6, 7, 8, 9, 10]);
    }

    #[test]
    fn split_picks_sans_postes_alliés() {
        let picks = split_picks(1, "1,2,3,4,5", "6,7,8,9,10", None).unwrap();
        assert!(picks.ally.iter().all(|(_, role)| role.is_none()));
    }

    #[test]
    fn split_picks_refuse_une_liste_qui_n_a_pas_cinq_elements() {
        let err = split_picks(7, "1,2,3,4", "6,7,8,9,10", None).unwrap_err();
        assert!(
            matches!(err, ImportError::BadCsv { table: "predictions", ref key, .. } if key == "7")
        );
        assert!(split_picks(7, "1,2,3,4,5", "6,7,8,9,10,11", None).is_err());
    }

    #[test]
    fn split_picks_refuse_un_poste_inconnu() {
        assert!(matches!(
            split_picks(
                7,
                "1,2,3,4,5",
                "6,7,8,9,10",
                Some("top,jungle,midlane,bottom,support")
            ),
            Err(ImportError::BadCsv { .. })
        ));
    }
}
