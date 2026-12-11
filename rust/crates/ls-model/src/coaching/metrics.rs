//! Métriques de la grille pour les 10 participants (`coaching/metrics.py`, SPEC-19 §5.1) : postes des
//! participants, accès à la timeline, puis lignes de `game_metrics`. Fonctions pures sur le brut
//! LCU, sans base ni réseau.
//!
//! Chaque métrique est normalisée à la minute ou prise à un instant fixe, pour neutraliser la durée
//! de partie. Une métrique incalculable (partie trop courte, timeline absente, adversaire direct
//! inconnu) est omise plutôt que mise à 0.

use std::collections::BTreeMap;

use ls_domain::Role;
use ls_domain::config::coaching::{
    DIFF_MINUTE, EARLY_MINUTE, LANE_MINUTE, MONEYBALL_TRADE_WINDOW_S, ROLE_BOUND_ITEMS,
    SMITE_SPELL_ID,
};

use crate::raw::{Eog, Event, Game, Participant, ParticipantFrame, ParticipantStats, Timeline};
use crate::winprob::impact::scoring_team;
use crate::winprob::state::other;

/// Postes de l'écran de fin (`detectedTeamPosition`) et lanes internes.
pub const EOG_POSITIONS: [(&str, Role); 5] = [
    ("TOP", Role::Top),
    ("JUNGLE", Role::Jungle),
    ("MIDDLE", Role::Middle),
    ("BOTTOM", Role::Bottom),
    ("UTILITY", Role::Support),
];

/// Les cinq postes dans l'ordre de `EOG_POSITIONS` (`ROLES` du Python).
pub const ROLES: [Role; 5] = Role::ALL;

/// Poste de chaque participant (`participantId`), `None` quand il reste ambigu.
pub type Roles = BTreeMap<i64, Option<Role>>;

/// Lane d'un poste de l'écran de fin (`EOG_POSITIONS.get`).
#[must_use]
pub fn eog_position(position: &str) -> Option<Role> {
    EOG_POSITIONS
        .iter()
        .find(|(name, _)| *name == position)
        .map(|&(_, role)| role)
}

/// Poste de chaque participant, `None` si le poste reste ambigu.
///
/// L'écran de fin fait foi quand il existe ; sinon l'objet de quête de rôle (`roleBoundItem`),
/// puis Châtiment pour la jungle, puis l'élimination : le dernier inconnu d'une équipe prend le
/// dernier poste libre. Un joueur de l'écran de fin sans équipe ou sans champion est ignoré (le
/// Python levait `KeyError`).
#[must_use]
pub fn participant_roles(game: &Game, eog: Option<&Eog>) -> Roles {
    let mut positions: BTreeMap<(i64, i64), Role> = BTreeMap::new();
    for team in eog.and_then(|e| e.teams.as_ref()).into_iter().flatten() {
        for player in team.players.iter().flatten() {
            let lane = player
                .detected_team_position
                .as_deref()
                .and_then(eog_position);
            if let (Some(lane), Some(team_id), Some(champion)) =
                (lane, player.team_id, player.champion_id)
            {
                positions.insert((team_id, champion), lane);
            }
        }
    }

    let mut roles = Roles::new();
    let mut team_ids: Vec<i64> = game.participants.iter().map(|p| p.team_id).collect();
    team_ids.sort_unstable();
    team_ids.dedup();
    for team_id in team_ids {
        let mut guesses: Vec<(i64, Option<Role>)> = game
            .participants
            .iter()
            .filter(|p| p.team_id == team_id)
            .map(|p| (p.participant_id, guess_role(p, &positions)))
            .collect();
        let taken: Vec<Role> = guesses.iter().filter_map(|&(_, lane)| lane).collect();
        for (_, lane) in &mut guesses {
            // Un poste revendiqué deux fois est ambigu.
            if lane.is_some_and(|l| taken.iter().filter(|&&t| t == l).count() > 1) {
                *lane = None;
            }
        }
        let unknown: Vec<usize> = (0..guesses.len())
            .filter(|&i| guesses[i].1.is_none())
            .collect();
        let free: Vec<Role> = ROLES
            .into_iter()
            .filter(|role| !guesses.iter().any(|&(_, lane)| lane == Some(*role)))
            .collect();
        if let ([i], [role]) = (unknown.as_slice(), free.as_slice()) {
            guesses[*i].1 = Some(*role);
        }
        roles.extend(guesses);
    }
    roles
}

fn guess_role(participant: &Participant, positions: &BTreeMap<(i64, i64), Role>) -> Option<Role> {
    if let Some(&known) = positions.get(&(participant.team_id, participant.champion_id)) {
        return Some(known);
    }
    let item = participant.stats.role_bound_item.unwrap_or(0);
    if let Some(&(_, role)) = ROLE_BOUND_ITEMS.iter().find(|&&(id, _)| id == item) {
        return Some(role);
    }
    if [participant.spell1_id, participant.spell2_id].contains(&Some(SMITE_SPELL_ID)) {
        return Some(Role::Jungle);
    }
    (item != 0).then_some(Role::Bottom)
}

/// Partie écourtée (remake) : rien à juger.
#[must_use]
pub fn is_remake(game: &Game) -> bool {
    game.participants
        .iter()
        .any(|p| p.stats.game_ended_in_early_surrender)
}

/// `participantFrames` à la minute donnée (une image par minute), ou `None`.
#[must_use]
pub fn frame(
    timeline: Option<&Timeline>,
    minute: usize,
) -> Option<&BTreeMap<String, ParticipantFrame>> {
    timeline?.frames.get(minute).map(|f| &f.participant_frames)
}

/// Événements de la timeline du type `kind`, dans l'ordre des images.
#[must_use]
pub fn events<'a>(timeline: Option<&'a Timeline>, kind: &str) -> Vec<&'a Event> {
    timeline
        .into_iter()
        .flat_map(|t| &t.frames)
        .flat_map(|f| &f.events)
        .filter(|e| e.kind == kind)
        .collect()
}

/// Monstres épiques de la présence aux objectifs (dragons, larves, Héraut, Baron, Atakhan).
pub const ELITE_MONSTERS: [&str; 5] = ["DRAGON", "HORDE", "RIFTHERALD", "BARON_NASHOR", "ATAKHAN"];

/// Format d'affichage d'une valeur : `{:.Nf}`, `{:+.Nf}` ou `{:.N%}` du Python.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fmt {
    /// `{:.Nf}` : N décimales.
    Fixed(usize),
    /// `{:+.Nf}` : N décimales, signe toujours affiché.
    Signed(usize),
    /// `{:.N%}` : la valeur fois 100, N décimales, puis `%`.
    Percent(usize),
}

/// Définition d'une métrique : libellé console, sens et format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Metric {
    /// Libellé console.
    pub label: &'static str,
    /// +1 si plus est mieux, -1 sinon.
    pub sense: i64,
    /// Format de la valeur.
    pub fmt: Fmt,
    /// Écart face à l'adversaire direct (`grid.norm_reference`).
    pub zero_sum: bool,
}

const fn metric_of(label: &'static str, sense: i64, fmt: Fmt) -> Metric {
    Metric {
        label,
        sense,
        fmt,
        zero_sum: false,
    }
}

/// Les 17 métriques, dans l'ordre du Python (`METRICS`).
pub const METRICS: [(&str, Metric); 17] = [
    ("cs_10", metric_of("CS @10", 1, Fmt::Fixed(0))),
    ("cs_14", metric_of("CS @14", 1, Fmt::Fixed(0))),
    ("cs_per_min", metric_of("CS/min", 1, Fmt::Fixed(1))),
    (
        "gold_diff_15",
        Metric {
            zero_sum: true,
            ..metric_of("Écart d'or @15", 1, Fmt::Signed(0))
        },
    ),
    (
        "xp_diff_15",
        Metric {
            zero_sum: true,
            ..metric_of("Écart d'XP @15", 1, Fmt::Signed(0))
        },
    ),
    (
        "deaths_before_14",
        metric_of("Morts avant 14 min", -1, Fmt::Fixed(0)),
    ),
    ("solo_deaths", metric_of("Morts en solo", -1, Fmt::Fixed(0))),
    (
        "deaths_per_10",
        metric_of("Morts / 10 min", -1, Fmt::Fixed(1)),
    ),
    (
        "untraded_deaths_14",
        metric_of("Morts sans contrepartie avant 14 min", -1, Fmt::Fixed(0)),
    ),
    (
        "kill_participation",
        metric_of("Participation aux kills", 1, Fmt::Percent(0)),
    ),
    (
        "objective_presence",
        metric_of("Présence aux objectifs", 1, Fmt::Percent(0)),
    ),
    (
        "damage_per_min",
        metric_of("Dégâts / min", 1, Fmt::Fixed(0)),
    ),
    (
        "damage_share",
        metric_of("Part des dégâts", 1, Fmt::Percent(0)),
    ),
    (
        "structure_damage_per_min",
        metric_of("Dégâts aux structures / min", 1, Fmt::Fixed(0)),
    ),
    (
        "vision_per_min",
        metric_of("Vision / min", 1, Fmt::Fixed(2)),
    ),
    (
        "wards_killed_per_10",
        metric_of("Wards détruites / 10 min", 1, Fmt::Fixed(1)),
    ),
    (
        "control_wards_per_10",
        metric_of("Pinks achetées / 10 min", 1, Fmt::Fixed(1)),
    ),
];

/// Définition de la métrique `name`, `None` si elle est inconnue.
#[must_use]
pub fn metric(name: &str) -> Option<&'static Metric> {
    METRICS.iter().find(|(key, _)| *key == name).map(|(_, m)| m)
}

/// Valeur mise en forme selon le format de la métrique (`format_value`), `None` si elle est
/// inconnue (le Python levait `KeyError`).
#[must_use]
pub fn format_value(name: &str, value: f64) -> Option<String> {
    Some(match metric(name)?.fmt {
        Fmt::Fixed(d) => format!("{value:.d$}"),
        Fmt::Signed(d) => format!("{value:+.d$}"),
        Fmt::Percent(d) => format!("{:.d$}%", value * 100.0),
    })
}

/// Une mort et l'événement de son équipe qui l'échange (`None` : sans contrepartie).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeathTrade<'a> {
    /// La mort.
    pub death: &'a Event,
    /// L'événement de l'équipe de la victime qui l'échange.
    pub trade: Option<&'a Event>,
}

/// Ligne de `game_metrics` : une métrique d'un participant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetricRow {
    /// Participant dans la partie.
    pub participant_id: i64,
    /// Équipe (100 ou 200).
    pub team_id: i64,
    /// Poste, `None` s'il reste ambigu.
    pub role: Option<Role>,
    /// Champion joué.
    pub champion_id: i64,
    /// Clé de la métrique (`METRICS`).
    pub metric: &'static str,
    /// Valeur mesurée.
    pub value: f64,
}

/// Champ du brut que les métriques lisent et que la partie ne porte pas : le Python levait
/// `KeyError`, la partie est alors laissée à l'analyse suivante.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("champ « {0} » absent du brut")]
pub struct MissingField(pub &'static str);

/// Minute en millisecondes de partie.
fn minute_ms(minute: usize) -> i64 {
    i64::try_from(minute)
        .unwrap_or(i64::MAX)
        .saturating_mul(60_000)
}

/// (événement, équipe qu'il rapporte) : un kill rapporte à l'équipe adverse de la victime, un monstre
/// épique ou un bâtiment à l'équipe qui le marque.
#[must_use]
pub fn scoring_events<'a>(
    timeline: Option<&'a Timeline>,
    team_of: &BTreeMap<i64, i64>,
) -> Vec<(&'a Event, i64)> {
    let mut out = Vec::new();
    for e in events(timeline, "CHAMPION_KILL") {
        if let Some(&team) = team_of.get(&e.victim_id) {
            out.push((e, other(team)));
        }
    }
    for kind in ["ELITE_MONSTER_KILL", "BUILDING_KILL"] {
        for e in events(timeline, kind) {
            if let Some(team) = scoring_team(e, team_of) {
                out.push((e, team));
            }
        }
    }
    out
}

/// Morts de `pid` avant `minute`, dans l'ordre, avec l'événement de son équipe qui les échange.
///
/// Un événement de l'équipe échange la mort s'il est à ± `MONEYBALL_TRADE_WINDOW_S` ; le plus proche
/// l'emporte, à égalité le plus ancien. `trade` vaut `None` si aucun ne tombe dans la fenêtre.
#[must_use]
pub fn death_trades<'a>(
    game: &Game,
    timeline: &'a Timeline,
    pid: i64,
    minute: usize,
) -> Vec<DeathTrade<'a>> {
    let team_of = team_map(game);
    // `int(MONEYBALL_TRADE_WINDOW_S * 1000)` : troncature voulue, la fenêtre est un nombre entier de ms.
    #[allow(clippy::cast_possible_truncation)]
    let window = (MONEYBALL_TRADE_WINDOW_S * 1000.0) as i64;
    let cutoff = minute_ms(minute);
    let team = team_of.get(&pid).copied();
    let own: Vec<&Event> = scoring_events(Some(timeline), &team_of)
        .into_iter()
        .filter(|&(_, t)| Some(t) == team)
        .map(|(e, _)| e)
        .collect();
    events(Some(timeline), "CHAMPION_KILL")
        .into_iter()
        .filter(|death| death.victim_id == pid && death.timestamp < cutoff)
        .map(|death| {
            let at = death.timestamp;
            let trade = own
                .iter()
                .copied()
                .filter(|e| (e.timestamp - at).abs() <= window)
                .min_by_key(|e| ((e.timestamp - at).abs(), e.timestamp));
            DeathTrade { death, trade }
        })
        .collect()
}

/// `participantId -> teamId` de la partie.
fn team_map(game: &Game) -> BTreeMap<i64, i64> {
    game.participants
        .iter()
        .map(|p| (p.participant_id, p.team_id))
        .collect()
}

/// Compteurs d'un participant lus par les métriques.
struct Counts {
    kills: f64,
    deaths: f64,
    assists: f64,
    damage: f64,
    turrets: f64,
    minions: f64,
    vision: f64,
    wards_killed: f64,
    control_wards: f64,
}

fn counts(s: &ParticipantStats) -> Result<Counts, MissingField> {
    let need = |value: Option<f64>, name| value.ok_or(MissingField(name));
    Ok(Counts {
        kills: need(s.kills, "kills")?,
        deaths: need(s.deaths, "deaths")?,
        assists: need(s.assists, "assists")?,
        damage: need(
            s.total_damage_dealt_to_champions,
            "totalDamageDealtToChampions",
        )?,
        turrets: need(s.damage_dealt_to_turrets, "damageDealtToTurrets")?,
        minions: need(s.total_minions_killed, "totalMinionsKilled")?
            + need(s.neutral_minions_killed, "neutralMinionsKilled")?,
        vision: need(s.vision_score, "visionScore")?,
        wards_killed: need(s.wards_killed, "wardsKilled")?,
        control_wards: need(s.vision_wards_bought_in_game, "visionWardsBoughtInGame")?,
    })
}

/// Toutes les métriques calculables, pour les 10 participants ; rien pour un remake ou une partie
/// sans durée.
///
/// # Errors
///
/// [`MissingField`] si un compteur lu par les métriques manque au brut (le Python levait
/// `KeyError`).
#[allow(clippy::too_many_lines)] // port ligne à ligne de `compute_metrics`, lu contre le Python
pub fn compute_metrics(
    game: &Game,
    timeline: Option<&Timeline>,
    eog: Option<&Eog>,
) -> Result<Vec<MetricRow>, MissingField> {
    let Some(duration) = game.game_duration.filter(|d| *d != 0.0) else {
        return Ok(Vec::new());
    };
    if is_remake(game) {
        return Ok(Vec::new());
    }
    let minutes = duration / 60.0;
    let roles = participant_roles(game, eog);
    let team_of = team_map(game);
    let mut stats: BTreeMap<i64, Counts> = BTreeMap::new();
    let mut team_kills: BTreeMap<i64, f64> = BTreeMap::new();
    let mut team_damage: BTreeMap<i64, f64> = BTreeMap::new();
    for p in &game.participants {
        let c = counts(&p.stats)?;
        *team_kills.entry(p.team_id).or_default() += c.kills;
        *team_damage.entry(p.team_id).or_default() += c.damage;
        stats.insert(p.participant_id, c);
    }

    let kills = events(timeline, "CHAMPION_KILL");
    let monsters: Vec<&Event> = events(timeline, "ELITE_MONSTER_KILL")
        .into_iter()
        .filter(|e| {
            ELITE_MONSTERS.contains(&e.monster_type.as_str()) && team_of.contains_key(&e.killer_id)
        })
        .collect();
    let at_minute = |minute| frame(timeline, minute).filter(|f| !f.is_empty());
    let (early, lane, diff) = (
        at_minute(EARLY_MINUTE),
        at_minute(LANE_MINUTE),
        at_minute(DIFF_MINUTE),
    );
    let lane_cutoff = minute_ms(LANE_MINUTE);
    let to_f = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));

    let mut rows = Vec::new();
    for p in &game.participants {
        let (pid, team) = (p.participant_id, p.team_id);
        let Some(c) = stats.get(&pid) else {
            continue;
        };
        let mut values: Vec<(&'static str, Option<f64>)> = vec![
            ("cs_per_min", Some(c.minions / minutes)),
            ("deaths_per_10", Some(c.deaths / minutes * 10.0)),
            (
                "kill_participation",
                ratio(c.kills + c.assists, team_kills[&team]),
            ),
            ("damage_per_min", Some(c.damage / minutes)),
            ("damage_share", ratio(c.damage, team_damage[&team])),
            ("structure_damage_per_min", Some(c.turrets / minutes)),
            ("vision_per_min", Some(c.vision / minutes)),
            ("wards_killed_per_10", Some(c.wards_killed / minutes * 10.0)),
            (
                "control_wards_per_10",
                Some(c.control_wards / minutes * 10.0),
            ),
        ];
        if let Some(tl) = timeline.filter(|t| !t.frames.is_empty()) {
            let victim = || kills.iter().filter(|e| e.victim_id == pid);
            values.push((
                "deaths_before_14",
                Some(to_f(victim().filter(|e| e.timestamp < lane_cutoff).count())),
            ));
            values.push((
                "solo_deaths",
                Some(to_f(
                    victim()
                        .filter(|e| {
                            team_of.contains_key(&e.killer_id)
                                && e.assisting_participant_ids.is_empty()
                        })
                        .count(),
                )),
            ));
            if tl.frames.len() > LANE_MINUTE {
                values.push((
                    "untraded_deaths_14",
                    Some(to_f(
                        death_trades(game, tl, pid, LANE_MINUTE)
                            .iter()
                            .filter(|d| d.trade.is_none())
                            .count(),
                    )),
                ));
            }
            let team_monsters: Vec<&&Event> = monsters
                .iter()
                .filter(|e| team_of.get(&e.killer_id) == Some(&team))
                .collect();
            let present = team_monsters
                .iter()
                .filter(|e| e.killer_id == pid || e.assisting_participant_ids.contains(&pid))
                .count();
            values.push((
                "objective_presence",
                ratio(to_f(present), to_f(team_monsters.len())),
            ));
        }
        for (name, f) in [("cs_10", early), ("cs_14", lane)] {
            if let Some(f) = f {
                values.push((name, Some(cs(f, pid)?)));
            }
        }
        if let (Some(diff), Some(opponent)) = (diff, opponent(pid, &roles, &team_of)) {
            let mine = diff.get(&pid.to_string());
            let theirs = diff.get(&opponent.to_string());
            let (Some(mine), Some(theirs)) = (mine, theirs) else {
                return Err(MissingField("participantFrames"));
            };
            #[allow(clippy::cast_precision_loss)]
            let gold = (mine.total_gold - theirs.total_gold) as f64;
            values.push(("gold_diff_15", Some(gold)));
            values.push(("xp_diff_15", Some(mine.xp - theirs.xp)));
        }

        rows.extend(values.into_iter().filter_map(|(metric, value)| {
            value.map(|value| MetricRow {
                participant_id: pid,
                team_id: team,
                role: roles.get(&pid).copied().flatten(),
                champion_id: p.champion_id,
                metric,
                value,
            })
        }));
    }
    Ok(rows)
}

/// `part / total`, `None` si `total` est nul.
fn ratio(part: f64, total: f64) -> Option<f64> {
    (total != 0.0).then(|| part / total)
}

/// Sbires et monstres de la jungle tués par `pid` à l'image `frame`.
fn cs(frame: &BTreeMap<String, ParticipantFrame>, pid: i64) -> Result<f64, MissingField> {
    let player = frame
        .get(&pid.to_string())
        .ok_or(MissingField("participantFrames"))?;
    #[allow(clippy::cast_precision_loss)]
    Ok((player.minions_killed + player.jungle_minions_killed) as f64)
}

/// Adversaire direct : même poste, autre équipe.
fn opponent(pid: i64, roles: &Roles, team_of: &BTreeMap<i64, i64>) -> Option<i64> {
    let lane = roles.get(&pid).copied().flatten()?;
    roles
        .iter()
        .find(|&(other, &l)| l == Some(lane) && team_of.get(other) != team_of.get(&pid))
        .map(|(&other, _)| other)
}
