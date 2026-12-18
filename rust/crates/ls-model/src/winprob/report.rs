//! Rapport d'impact de fin de partie (`winprob/report.py`, SPEC-20 §5) : cumul du joueur, ses
//! trois événements les plus coûteux et les plus rentables, courbe de win chance.
//!
//! Les libellés et les arrondis sont ceux du Python : `round` est l'arrondi au pair
//! (`round_ties_even`).

use std::collections::BTreeMap;

use ls_domain::config::coaching::MIN_TREND_SAMPLE;

use crate::raw::{Event, Game, Timeline};
use crate::stats::py_sum;
use crate::winprob::impact::{ImpactRow, Impacts, KILL_TYPES, event_kind, scoring_team};
use crate::winprob::model::WinModel;
use crate::winprob::state::{BLUE, frame_states, other, teams_of};

/// Blocs de la courbe, du plus bas au plus haut.
pub const SPARK: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// Libellé d'un objectif (`LABELS`), dans l'ordre du Python.
const LABELS: [(&str, &str); 7] = [
    ("baron", "Nashor"),
    ("dragon", "dragon"),
    ("elder", "Ancien"),
    ("herald", "Héraut"),
    ("grubs", "larves"),
    ("tower", "tour"),
    ("inhibitor", "inhibiteur"),
];

/// Lignes `levels` et `respawn` : une par joueur et par partie, sans événement ni heure.
const PER_GAME: [(&str, &str); 2] = [
    ("levels", "niveaux face à ton adversaire de lane"),
    ("respawn", "récupération après mort"),
];

/// Une mort suivie d'un objectif adverse dans ce délai est signalée avec lui.
pub const FOLLOW_UP_MS: i64 = 60_000;

/// Événements listés par catégorie dans le rapport.
pub const TOP: usize = 3;

/// Libellé d'un objectif (`LABELS`), `None` pour une famille inconnue.
#[must_use]
pub fn label(kind: &str) -> Option<&'static str> {
    LABELS.iter().find(|(k, _)| *k == kind).map(|&(_, l)| l)
}

fn lookup(table: &[(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    table.iter().find(|(k, _)| *k == key).map(|&(_, v)| v)
}

/// Points de win chance signés, sans « -0 » (`_pts`).
#[must_use]
pub fn pts(delta: f64) -> String {
    #[allow(clippy::cast_possible_truncation)]
    let points = (delta * 100.0).round_ties_even() as i64;
    format!("{points:+}")
}

fn clock(ms: i64) -> String {
    format!(
        "{}:{:02}",
        ms.div_euclid(60_000),
        ms.div_euclid(1000).rem_euclid(60)
    )
}

/// `(minute, win chance de team)` à chaque image : les points de la courbe, avant son rendu.
/// `draft` : logit de draft de la partie (`winprob::draft`).
#[must_use]
pub fn curve_points(
    model: &WinModel,
    game: &Game,
    timeline: &Timeline,
    team: i64,
    draft: f64,
) -> Vec<(f64, f64)> {
    frame_states(game, timeline)
        .into_iter()
        .map(|state| {
            let probability = model.predict(&state.with_draft(draft));
            (
                state.time_min,
                if team == BLUE {
                    probability
                } else {
                    1.0 - probability
                },
            )
        })
        .collect()
}

/// Win chance de `team` à chaque image, en blocs ▁ à █ (0 % à 100 %).
#[must_use]
pub fn curve(model: &WinModel, game: &Game, timeline: &Timeline, team: i64) -> String {
    curve_points(model, game, timeline, team, 0.0)
        .into_iter()
        .map(|(_, p)| {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss
            )]
            let block = (p * SPARK.len() as f64) as usize;
            SPARK[block.min(SPARK.len() - 1)]
        })
        .collect()
}

fn describe(
    e: &Event,
    pid: i64,
    teams: &BTreeMap<i64, i64>,
    events: &[&Event],
    lost: bool,
) -> Option<String> {
    let kind = event_kind(e)?;
    let at = clock(e.timestamp);
    if lost {
        let text = lookup(
            &[("tower", "tour perdue"), ("grubs", "larves perdues")],
            kind,
        )
        .map_or_else(
            || format!("{} perdu", label(kind).unwrap_or(kind)),
            str::to_owned,
        );
        return Some(format!("{text} à {at}"));
    }
    if kind == "kill" {
        if e.victim_id == pid {
            let solo = teams.contains_key(&e.killer_id) && e.assisting_participant_ids.is_empty();
            let enemy = other(*teams.get(&pid)?);
            let lost_objective = events.iter().find_map(|o| {
                let delay = o.timestamp - e.timestamp;
                let name = label(event_kind(o)?)?;
                (0 < delay && delay <= FOLLOW_UP_MS && scoring_team(o, teams) == Some(enemy))
                    .then_some(name)
            });
            let tail = lost_objective.map_or_else(String::new, |l| format!(", {l} perdu derrière"));
            return Some(format!(
                "mort{} à {at}{tail}",
                if solo { " solo" } else { "" }
            ));
        }
        let who = if e.killer_id == pid {
            "kill"
        } else {
            "assistance"
        };
        return Some(format!("{who} à {at}"));
    }
    let text = lookup(
        &[
            ("tower", "tour détruite"),
            ("inhibitor", "inhibiteur détruit"),
        ],
        kind,
    )
    .map_or_else(
        || format!("{} pris", label(kind).unwrap_or(kind)),
        str::to_owned,
    );
    Some(format!("{text} à {at}"))
}

/// Lignes du rapport pour le participant `pid`, depuis la sortie de [`crate::winprob::impact::impacts`].
///
/// `None` si `pid` n'est pas de la partie ou si une ligne d'impact ne retrouve pas son événement
/// (le `KeyError` du Python).
#[must_use]
pub fn impact_report(
    model: &WinModel,
    game: &Game,
    timeline: &Timeline,
    pid: i64,
    result: &Impacts,
) -> Option<Vec<String>> {
    let teams = teams_of(game);
    let team = *teams.get(&pid)?;
    let mine: Vec<&ImpactRow> = result
        .rows
        .iter()
        .filter(|r| r.participant_id == pid)
        .collect();
    let events: Vec<&Event> = timeline
        .frames
        .iter()
        .flat_map(|f| &f.events)
        .filter(|e| event_kind(e).is_some())
        .collect();
    let by_key: BTreeMap<(i64, &str), &Event> = events
        .iter()
        .filter_map(|&e| Some(((e.timestamp, event_kind(e)?), e)))
        .collect();
    let total = py_sum(mine.iter().map(|r| r.delta_p));
    let mut lines = vec![
        format!(
            "[DATA] Impact sur la win chance : {} pts cumulés",
            pts(total)
        ),
        format!(
            "  Courbe de ton équipe : {}",
            curve(model, game, timeline, team)
        ),
    ];
    let mut costly: Vec<&ImpactRow> = mine.iter().copied().filter(|r| r.delta_p < 0.0).collect();
    costly.sort_by(|a, b| a.delta_p.total_cmp(&b.delta_p));
    let mut profitable: Vec<&ImpactRow> =
        mine.iter().copied().filter(|r| r.delta_p > 0.0).collect();
    profitable.sort_by(|a, b| b.delta_p.total_cmp(&a.delta_p));
    for (title, rows) in [("Plus coûteux", costly), ("Plus rentables", profitable)] {
        for r in rows.into_iter().take(TOP) {
            let what = if let Some(text) = lookup(&PER_GAME, &r.event_type) {
                text.to_owned()
            } else {
                let lost = r.event_type.starts_with("lost_");
                let kind = r.event_type.strip_prefix("lost_").unwrap_or(&r.event_type);
                let kind = if KILL_TYPES.contains(&kind) {
                    "kill"
                } else {
                    kind
                };
                let e = by_key.get(&(r.event_time_ms, kind))?;
                describe(e, pid, &teams, &events, lost)?
            };
            lines.push(format!("  {title} : {} pts, {what}", pts(r.delta_p)));
        }
    }
    if let Some(summary) = result.team(team) {
        lines.push(format!(
            "  Temps (valeur des avances qui évolue avec l'horloge, non attribuable) : {} pts \
             pour ton équipe ; vision, placement et gestion de vague ne sont pas mesurés",
            pts(summary.unattributed)
        ));
    }
    Some(lines)
}

/// Libellé d'un type d'impact dans le bilan (`TYPE_LABELS`) ; le type lui-même s'il est inconnu.
fn type_label(kind: &str) -> String {
    let fixed = match kind {
        "death_solo" => "Morts en solo",
        "death" => "Morts avec assistance adverse",
        "kill" => "Kills",
        "assist" => "Assistances",
        "baron" => "Nashor",
        "dragon" => "Dragon",
        "elder" => "Ancien",
        "herald" => "Héraut",
        "grubs" => "Larves",
        "tower" => "Tour",
        "inhibitor" => "Inhibiteur",
        "lost_baron" => "Nashors perdus",
        "lost_dragon" => "Dragons perdus",
        "lost_elder" => "Anciens perdus",
        "lost_herald" => "Hérauts perdus",
        "lost_grubs" => "Larves perdues",
        "lost_tower" => "Tours perdues",
        "lost_inhibitor" => "Inhibiteurs perdus",
        "levels" => "Niveaux face à ton adversaire de lane",
        "respawn" => "Récupération après mort",
        unknown => unknown,
    };
    fixed.to_owned()
}

/// Ligne d'impact d'une partie du joueur, telle que le dépôt la relit (plus récentes d'abord).
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewRow {
    /// Partie.
    pub game_id: i64,
    /// Type d'événement.
    pub event_type: String,
    /// Variation de probabilité de victoire.
    pub delta_p: f64,
}

#[allow(clippy::cast_precision_loss)]
fn mean(values: &[f64]) -> f64 {
    py_sum(values.iter().copied()) / values.len() as f64
}

/// Section du bilan (SPEC-20 §7) : impact par partie et par type d'événement, depuis les lignes
/// d'impact du joueur (plus récentes d'abord).
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn impact_review(rows: &[ReviewRow]) -> Vec<String> {
    let mut games: Vec<(i64, f64)> = Vec::new();
    let mut by_type: Vec<(&str, Vec<f64>)> = Vec::new();
    for r in rows {
        match games.iter_mut().find(|(g, _)| *g == r.game_id) {
            Some((_, total)) => *total += r.delta_p,
            None => games.push((r.game_id, r.delta_p)),
        }
        match by_type.iter_mut().find(|(t, _)| *t == r.event_type) {
            Some((_, values)) => values.push(r.delta_p),
            None => by_type.push((&r.event_type, vec![r.delta_p])),
        }
    }
    if games.is_empty() {
        return Vec::new();
    }
    // Ordre d'insertion : de la plus récente à la plus ancienne.
    let totals: Vec<f64> = games.iter().map(|&(_, t)| t).collect();
    let n = totals.len();
    let mut lines = vec![format!(
        "\n  Impact sur la win chance, sur {n} partie(s) : {} pts par partie en moyenne (tes \
         événements, niveaux et récupérations après mort compris)",
        pts(mean(&totals))
    )];
    let half = n / 2;
    if half >= MIN_TREND_SAMPLE {
        lines.push(format!(
            "    dernières {half} parties : {} pts, les {half} d'avant : {} pts",
            pts(mean(&totals[..half])),
            pts(mean(&totals[half..2 * half]))
        ));
    }
    let per_game: Vec<(&str, f64)> = by_type
        .iter()
        .map(|(t, v)| (*t, py_sum(v.iter().copied()) / n as f64))
        .collect();
    let mut ranked: Vec<usize> = (0..per_game.len()).collect();
    ranked.sort_by(|&a, &b| per_game[a].1.total_cmp(&per_game[b].1));
    let worst = ranked.iter().filter(|&&i| per_game[i].1 < 0.0).take(TOP);
    let best = ranked
        .iter()
        .rev()
        .filter(|&&i| per_game[i].1 > 0.0)
        .take(2);
    for &i in worst.chain(best) {
        let values = &by_type[i].1;
        lines.push(format!(
            "    {:<30} {} pts en moyenne, {:.1} par partie ({} pts par partie)",
            type_label(by_type[i].0),
            pts(mean(values)),
            values.len() as f64 / n as f64,
            pts(per_game[i].1)
        ));
    }
    lines
}
