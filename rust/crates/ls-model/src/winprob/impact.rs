//! Impact de chaque événement sur la win chance, attribué aux joueurs (`winprob/impact.py`,
//! SPEC-20 §5).
//!
//! ΔP = P juste après − P juste avant (même instant, compteurs mis à jour), orienté du point de
//! vue de l'équipe concernée. Conventions (à revoir sur données) :
//!
//! - kill : la victime porte la baisse de son équipe ; tueur et assistants se partagent la
//!   hausse ;
//! - bâtiment, monstre épique : l'équipe qui marque porte ΔP, réparti entre tueur, assistants et
//!   coéquipiers présents (position à l'image la plus proche, rayon `WINPROB_PRESENCE_RADIUS`) ;
//!   l'équipe adverse porte la perte (`lost_<k>`, ΔP négatif) à parts égales entre ses joueurs
//!   absents (les cinq si aucun n'est absent) ;
//! - la variation entre deux événements est décomposée par joueur, exactement (le modèle est
//!   linéaire en logit sur des sommes par joueur) : `levels` (ses niveaux moins ceux de son
//!   adversaire de lane) et `respawn` (la récupération après une mort va à la victime, l'avance
//!   qui s'évapore débite son tueur et ses assistants) ; une ligne par joueur et par partie ;
//! - le reste (compteurs × temps, expiration des buffs, morts sans tueur) n'est pas attribuable à
//!   un joueur : il est renvoyé en résidu par équipe.

use std::collections::{BTreeMap, BTreeSet};

use ls_domain::Role;
use ls_domain::config::winprob::WINPROB_PRESENCE_RADIUS;

use crate::coaching::metrics::Roles;
use crate::raw::{Event, Game, Position, Timeline};
use crate::stats::py_sum;
use crate::winprob::model::WinModel;
use crate::winprob::state::{BLUE, RED, Segment, State, other, segments, teams_of, transitions};

/// Un kill est rangé sous le rôle du joueur : mort (seul ou non), kill ou assistance.
pub const KILL_TYPES: [&str; 4] = ["kill", "assist", "death", "death_solo"];

/// Nom court de l'événement suivi : `kill`, `tower`, `inhibitor`, `dragon`, `elder`, `baron`,
/// `herald`, `grubs` ; `None` pour un événement que le modèle ne suit pas (`event_kind`, dont le
/// `KeyError` est ici un `None`).
#[must_use]
pub fn event_kind(e: &Event) -> Option<&'static str> {
    if e.kind == "CHAMPION_KILL" {
        return Some("kill");
    }
    if e.kind == "BUILDING_KILL" {
        return match e.building_type.as_str() {
            "TOWER_BUILDING" => Some("tower"),
            "INHIBITOR_BUILDING" => Some("inhibitor"),
            _ => None,
        };
    }
    match e.monster_type.as_str() {
        "DRAGON" if e.monster_sub_type == "ELDER_DRAGON" => Some("elder"),
        "DRAGON" => Some("dragon"),
        "BARON_NASHOR" => Some("baron"),
        "RIFTHERALD" => Some("herald"),
        "HORDE" => Some("grubs"),
        _ => None,
    }
}

/// Équipe qui marque : l'autre que le propriétaire d'un bâtiment, l'équipe du tueur d'un monstre.
#[must_use]
pub fn scoring_team(e: &Event, teams: &BTreeMap<i64, i64>) -> Option<i64> {
    if e.kind == "BUILDING_KILL" {
        return Some(other(e.team_id));
    }
    teams.get(&e.killer_id).copied()
}

/// Coéquipiers à moins de `WINPROB_PRESENCE_RADIUS` de l'événement, à l'image la plus proche.
#[must_use]
pub fn present(timeline: &Timeline, e: &Event, team_players: &[i64]) -> Vec<i64> {
    let Some(position) = e.position.filter(Position::is_set) else {
        return Vec::new();
    };
    let Some(frame) = timeline
        .frames
        .iter()
        .min_by_key(|f| (f.timestamp - e.timestamp).abs())
    else {
        return Vec::new();
    };
    team_players
        .iter()
        .copied()
        .filter(|pid| {
            let at = frame
                .participant_frames
                .get(&pid.to_string())
                .and_then(|pf| pf.position)
                .filter(Position::is_set);
            match (at, position.x, position.y) {
                (Some(at), Some(x), Some(y)) => {
                    let (ax, ay) = (at.x.unwrap_or(0.0), at.y.unwrap_or(0.0));
                    (ax - x).hypot(ay - y) <= WINPROB_PRESENCE_RADIUS
                }
                _ => false,
            }
        })
        .collect()
}

/// Adversaire(s) de lane de chaque joueur : celui du même poste si les dix postes sont connus et
/// distincts par équipe, sinon les cinq joueurs de l'autre équipe (la somme d'équipe reste exacte).
fn lane_opponents(teams: &BTreeMap<i64, i64>, roles: Option<&Roles>) -> BTreeMap<i64, Vec<i64>> {
    let role_of = |p: i64| roles.and_then(|r| r.get(&p)).copied().flatten();
    let by_team = |t: i64| -> Vec<i64> {
        teams
            .iter()
            .filter(|&(_, &team)| team == t)
            .map(|(&p, _)| p)
            .collect()
    };
    let lanes =
        |t: i64| -> BTreeSet<Option<Role>> { by_team(t).into_iter().map(role_of).collect() };
    let (blue, red) = (lanes(BLUE), lanes(RED));
    let complete = |l: &BTreeSet<Option<Role>>| l.len() == 5 && !l.contains(&None);
    let paired = teams.len() == 10 && complete(&blue) && complete(&red) && blue == red;
    teams
        .iter()
        .map(|(&p, &t)| {
            let foes = by_team(other(t));
            let foes = if paired {
                foes.into_iter()
                    .filter(|&q| role_of(q) == role_of(p))
                    .collect()
            } else {
                foes
            };
            (p, foes)
        })
        .collect()
}

/// Une ligne d'impact : un joueur, un instant, un type d'événement et la variation de win chance
/// qu'on lui attribue.
#[derive(Debug, Clone, PartialEq)]
pub struct ImpactRow {
    /// Participant.
    pub participant_id: i64,
    /// Instant de l'événement, en ms de partie.
    pub event_time_ms: i64,
    /// `kill`, `assist`, `death`, `death_solo`, `tower`, `lost_tower`, `levels`, `respawn`, ...
    pub event_type: String,
    /// Variation de probabilité de victoire de son équipe.
    pub delta_p: f64,
}

/// Bilan d'une équipe : attribué, variation totale de P (début à fin des événements) et résidu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TeamSummary {
    /// Équipe (100 ou 200).
    pub team: i64,
    /// Somme des impacts de ses joueurs.
    pub attributed: f64,
    /// Variation totale de sa probabilité de victoire.
    pub total: f64,
    /// `total - attributed` : ce qui n'est attribuable à aucun joueur.
    pub unattributed: f64,
}

/// Impacts d'une partie : `rows` (une ligne par joueur et événement, plus `levels` et `respawn`
/// par joueur), `teams` (bleue puis rouge ; vide sans événement suivi).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Impacts {
    /// Lignes d'impact, dans l'ordre des événements puis `levels` et `respawn`.
    pub rows: Vec<ImpactRow>,
    /// Bilan par équipe.
    pub teams: Vec<TeamSummary>,
}

impl Impacts {
    /// Bilan d'une équipe, `None` sans événement suivi.
    #[must_use]
    pub fn team(&self, team: i64) -> Option<&TeamSummary> {
        self.teams.iter().find(|t| t.team == team)
    }
}

/// Lignes `levels` et `respawn` : la variation de P entre deux événements, par joueur.
///
/// Un joueur est évalué seul avec les poids du modèle (ses niveaux, sa mort), ce qui donne sa part
/// exacte du changement de logit ; le rapport ΔP / Δlogit du segment la convertit en probabilité,
/// orientée vers l'équipe du joueur.
fn segment_rows(
    model: &WinModel,
    timeline: &Timeline,
    teams: &BTreeMap<i64, i64>,
    roles: Option<&Roles>,
    segs: &[Segment],
) -> Vec<ImpactRow> {
    let has = |name: &str| model.inputs.iter().any(|n| n == name);
    let mut level: BTreeMap<i64, f64> = teams.keys().map(|&p| (p, 0.0)).collect();
    let mut respawn = level.clone();
    for seg in segs {
        let (p_a, p_b) = (model.predict(&seg.a), model.predict(&seg.b));
        let d_logit = model.logit(&seg.b) - model.logit(&seg.a);
        let ratio = if d_logit.abs() > 1e-9 {
            (p_b - p_a) / d_logit
        } else {
            p_a * (1.0 - p_a)
        };
        for &pid in teams.keys() {
            let solo = |s: &State, v: &crate::winprob::state::Players| State {
                time_min: s.time_min,
                level: if has("level") { v.level[&pid] } else { 0.0 },
                dead: if has("dead") { v.dead[&pid] } else { 0.0 },
                dead_s: if has("dead_s") { v.dead_s[&pid] } else { 0.0 },
                ..State::default()
            };
            let parts =
                model.logit_parts(&solo(&seg.a, &seg.players_a), &solo(&seg.b, &seg.players_b));
            let part = |name: &str| {
                parts
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map_or(0.0, |&(_, v)| v)
            };
            *level.entry(pid).or_default() += part("level") * ratio;
            let recovered = (part("dead") + part("dead_s")) * ratio;
            *respawn.entry(pid).or_default() += recovered;
            if let Some(killers) = seg.killers.get(&pid) {
                #[allow(clippy::cast_precision_loss)]
                let share = recovered / killers.len() as f64;
                for killer in killers {
                    *respawn.entry(*killer).or_default() -= share;
                }
            }
        }
    }
    let opponents = lane_opponents(teams, roles);
    let at = timeline.frames.last().map_or(0, |f| f.timestamp);
    let levels: Vec<(i64, f64)> = teams
        .keys()
        .map(|&p| {
            let foes = &opponents[&p];
            #[allow(clippy::cast_precision_loss)]
            let mean = if foes.is_empty() {
                0.0 // le Python lève ici (`statistics.mean` d'une liste vide) ; jamais vu en pratique
            } else {
                py_sum(foes.iter().map(|q| level[q])) / foes.len() as f64
            };
            (p, level[&p] - mean)
        })
        .collect();
    let respawns: Vec<(i64, f64)> = respawn.into_iter().collect();
    [("levels", levels), ("respawn", respawns)]
        .into_iter()
        .flat_map(|(label, values)| {
            values.into_iter().map(move |(pid, delta)| ImpactRow {
                participant_id: pid,
                event_time_ms: at,
                event_type: label.to_owned(),
                delta_p: delta,
            })
        })
        .collect()
}

/// Impacts de la partie. `roles` (`participant_roles`) apparie les adversaires de lane ; sans lui,
/// la moyenne adverse.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn impacts(
    model: &WinModel,
    game: &Game,
    timeline: &Timeline,
    roles: Option<&Roles>,
) -> Impacts {
    let teams = teams_of(game);
    let mut rows: Vec<ImpactRow> = Vec::new();
    let mut start: Option<f64> = None;
    let mut end = 0.0;
    for (e, before, after) in transitions(game, timeline) {
        let (p_before, p_after) = (model.predict(&before), model.predict(&after));
        start.get_or_insert(p_before);
        end = p_after;
        let Some(kind) = event_kind(e) else { continue };
        let ts = e.timestamp;
        let mut give = |pid: i64, team: i64, share: f64, label: &str| {
            let delta = p_after - p_before;
            rows.push(ImpactRow {
                participant_id: pid,
                event_time_ms: ts,
                event_type: label.to_owned(),
                delta_p: share * if team == BLUE { delta } else { -delta },
            });
        };
        let assists: Vec<i64> = e
            .assisting_participant_ids
            .iter()
            .copied()
            .filter(|a| teams.contains_key(a))
            .collect();
        let killer: Vec<i64> = if teams.contains_key(&e.killer_id) {
            vec![e.killer_id]
        } else {
            Vec::new()
        };
        let team;
        let gainers: Vec<i64>;
        if kind == "kill" {
            let victim = e.victim_id;
            let Some(&victim_team) = teams.get(&victim) else {
                continue;
            };
            // Même définition que `solo_deaths` (SPEC-19).
            let solo = !killer.is_empty() && assists.is_empty();
            give(
                victim,
                victim_team,
                1.0,
                if solo { "death_solo" } else { "death" },
            );
            gainers = killer
                .iter()
                .chain(&assists)
                .copied()
                .filter(|p| teams[p] != victim_team)
                .collect();
            team = other(victim_team);
        } else {
            let Some(scorer) = scoring_team(e, &teams) else {
                continue;
            };
            team = scorer;
            let mates: Vec<i64> = teams
                .iter()
                .filter(|&(_, &t)| t == team)
                .map(|(&p, _)| p)
                .collect();
            let mut near: BTreeSet<i64> = killer.iter().chain(&assists).copied().collect();
            near.extend(present(timeline, e, &mates));
            gainers = near.into_iter().filter(|p| mates.contains(p)).collect();
        }
        #[allow(clippy::cast_precision_loss)]
        let share = 1.0 / gainers.len() as f64;
        for &pid in &gainers {
            let label = if kind == "kill" && pid != e.killer_id {
                "assist"
            } else {
                kind
            };
            give(pid, team, share, label);
        }
        if kind != "kill" {
            let loser = other(team);
            let foes: Vec<i64> = teams
                .iter()
                .filter(|&(_, &t)| t == loser)
                .map(|(&p, _)| p)
                .collect();
            let near = present(timeline, e, &foes);
            let absent: Vec<i64> = foes.iter().copied().filter(|p| !near.contains(p)).collect();
            let losers = if absent.is_empty() { &foes } else { &absent };
            #[allow(clippy::cast_precision_loss)]
            let share = 1.0 / losers.len() as f64;
            for &pid in losers {
                give(pid, loser, share, &format!("lost_{kind}"));
            }
        }
    }
    let Some(start) = start else {
        return Impacts::default();
    };
    rows.extend(segment_rows(
        model,
        timeline,
        &teams,
        roles,
        &segments(game, timeline),
    ));
    let summary = [(BLUE, 1.0), (RED, -1.0)]
        .into_iter()
        .map(|(team, sign)| {
            let attributed = py_sum(
                rows.iter()
                    .filter(|r| teams[&r.participant_id] == team)
                    .map(|r| r.delta_p),
            );
            let total = sign * (end - start);
            TeamSummary {
                team,
                attributed,
                total,
                unattributed: total - attributed,
            }
        })
        .collect();
    Impacts {
        rows,
        teams: summary,
    }
}
