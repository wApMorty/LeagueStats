//! Le plan de jeu compact de la colonne loadout : la fiche du champion contre mon vis-à-vis, ses indices
//! mesurés et le duel des one-tricks (`resolve` de `src/repositories/game_plans.py`, `plan_view` et
//! `duel_view` de `src/client/game_plans.py`).
//!
//! Fonctions pures : les fiches lues en base, les indices et les noms entrent, la vue de
//! [`ls_domain::view`] sort (sonde de parité `client_loadout`).

use std::collections::HashMap;
use std::hash::BuildHasher;

use ls_db::repo::plans::GamePlanRow;
use ls_domain::config::client::DUEL_GAP_LABELS;
use ls_domain::config::draft::DUEL_SOLO_KILL_MINUTES;
use ls_domain::view::{DuelView, GapCell, GapRow, IndexLine, PlanView, Rubric};
use ls_draft::duel::DuelSummary;
use ls_model::lane_indices::Expected;
use serde_json::Value;

use super::draft::games_count;
use super::text::{fr, signed};

/// Rubriques d'une fiche, dans l'ordre des colonnes : `identity` et `power_spikes` sont propres au
/// champion.
const FIELDS: [&str; 11] = [
    "identity",
    "power_spikes",
    "prio_1",
    "prio_2",
    "prio_3",
    "prio_note",
    "wave_plan",
    "wave_note",
    "threats",
    "mid_game",
    "source",
];
/// Les rubriques que seule la fiche du champion porte.
const CHAMPION_ONLY: [&str; 2] = ["identity", "power_spikes"];
const PRIO_FIELDS: [&str; 3] = ["prio_1", "prio_2", "prio_3"];
const PRIO_LABELS: [(&str, &str); 3] = [("moi", "Moi"), ("lui", "Lui"), ("egal", "Égal")];
const WAVE_LABELS: [(&str, &str); 6] = [
    ("crash_2", "Crash vague 2"),
    ("crash_3", "Crash vague 3"),
    ("crash_5", "Crash vague 5"),
    ("slow_push", "Slow push"),
    ("freeze", "Freeze"),
    ("let_push", "Laisser pousser"),
];
const RUBRIC_LABELS: [(&str, &str); 11] = [
    ("identity", "Identité et repères"),
    ("power_spikes", "Pics de puissance"),
    ("prio_1", "Prio niveau 1"),
    ("prio_2", "Prio niveau 2"),
    ("prio_3", "Prio niveau 3"),
    ("prio_note", "Note de prio"),
    ("wave_plan", "Plan de vagues"),
    ("wave_note", "Note de vagues"),
    ("threats", "Menaces et fenêtres"),
    ("mid_game", "Mid game"),
    ("source", "Source"),
];

/// Une fiche ; `inherited` dit quelles rubriques viennent de la fiche du champion (résolution seule).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GamePlan {
    /// Le champion.
    pub champion: i64,
    /// Le poste.
    pub role: String,
    /// L'adversaire de voie, 0 pour une fiche champion.
    pub opponent: i64,
    /// Les rubriques, dans l'ordre de `FIELDS`.
    pub fields: [Option<String>; 11],
    /// Les rubriques venues de la fiche du champion.
    pub inherited: Vec<&'static str>,
}

impl GamePlan {
    /// La fiche d'une ligne de `game_plans`.
    #[must_use]
    pub fn from_row(row: &GamePlanRow) -> Self {
        Self {
            champion: row.champion_id,
            role: row.role.clone(),
            opponent: row.opponent_id,
            fields: [
                row.identity.clone(),
                row.power_spikes.clone(),
                row.prio_1.clone(),
                row.prio_2.clone(),
                row.prio_3.clone(),
                row.prio_note.clone(),
                row.wave_plan.clone(),
                row.wave_note.clone(),
                row.threats.clone(),
                row.mid_game.clone(),
                row.source.clone(),
            ],
            inherited: Vec::new(),
        }
    }
}

impl GamePlan {
    /// La fiche d'une charge de l'analyse de fin de draft, `{champion, role, opponent, <rubriques>,
    /// inherited}` (`GamePlan(**raw)`) ; `None` si une clé est inconnue, si `champion` ou `role`
    /// manque, ou si une rubrique n'est pas du texte.
    #[must_use]
    pub fn from_value(raw: &Value) -> Option<Self> {
        let given = raw.as_object()?;
        let known = |key: &str| matches!(key, "champion" | "role" | "opponent" | "inherited");
        if !given
            .keys()
            .all(|key| known(key) || FIELDS.contains(&key.as_str()))
        {
            return None;
        }
        let mut fields: [Option<String>; 11] = Default::default();
        for (slot, name) in fields.iter_mut().zip(FIELDS) {
            *slot = match given.get(name) {
                None | Some(Value::Null) => None,
                Some(Value::String(text)) => Some(text.clone()),
                Some(_) => return None,
            };
        }
        let inherited = match given.get("inherited") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(names)) => names
                .iter()
                .filter_map(|name| FIELDS.iter().find(|known| Some(**known) == name.as_str()))
                .copied()
                .collect(),
            Some(_) => return None,
        };
        Some(Self {
            champion: given.get("champion")?.as_i64()?,
            role: given.get("role")?.as_str()?.to_owned(),
            opponent: given.get("opponent").map_or(Some(0), Value::as_i64)?,
            fields,
            inherited,
        })
    }
}

/// Le duel d'une charge `asdict(DuelSummary)` ; `None` si elle est illisible (le bloc « One-tricks »
/// n'est alors pas montré, comme `duel_view` du Python).
#[must_use]
pub fn duel_from_value(raw: &Value) -> Option<DuelSummary> {
    let int = |value: &Value| value.as_i64();
    let gaps = raw["gaps"]
        .as_array()?
        .iter()
        .map(|gap| {
            let gap = gap.as_array()?;
            let metric = DUEL_GAP_LABELS
                .iter()
                .find_map(|(known, _)| (Some(*known) == gap.get(1)?.as_str()).then_some(*known))?;
            Some((
                usize::try_from(gap.first()?.as_u64()?).ok()?,
                metric,
                gap.get(2)?.as_f64()?,
                gap.get(3)?.as_f64()?,
                int(gap.get(4)?)?,
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    let by_duration = raw["by_duration"]
        .as_array()?
        .iter()
        .map(|row| {
            let row = row.as_array()?;
            Some((
                row.first()?.as_str()?.to_owned(),
                int(row.get(1)?)?,
                int(row.get(2)?)?,
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(DuelSummary {
        opponent: raw["opponent"].as_str()?.to_owned(),
        games: int(&raw["games"])?,
        win_rate: raw["win_rate"].as_f64()?,
        gold_diff_15: raw["gold_diff_15"].as_f64()?,
        fight_win_rate: match &raw["fight_win_rate"] {
            Value::Null => None,
            value => Some(value.as_f64()?),
        },
        gaps,
        solo_kills: int(&raw["solo_kills"])?,
        solo_deaths: int(&raw["solo_deaths"])?,
        by_duration,
    })
}

/// La fiche (champion, poste, adversaire) parmi `rows`.
fn find(rows: &[GamePlanRow], champion: i64, role: &str, opponent: i64) -> Option<GamePlan> {
    rows.iter()
        .find(|row| row.champion_id == champion && row.role == role && row.opponent_id == opponent)
        .map(GamePlan::from_row)
}

/// La fiche à montrer : la fiche matchup complétée rubrique par rubrique par la fiche champion
/// (`inherited` nomme les rubriques complétées), la fiche champion seule sans adversaire ou sans fiche
/// matchup, `None` si aucune des deux n'existe. `identity` et `power_spikes` viennent toujours de la
/// fiche champion.
#[must_use]
pub fn resolve(
    rows: &[GamePlanRow],
    champion: i64,
    role: &str,
    opponent: Option<i64>,
) -> Option<GamePlan> {
    let base = find(rows, champion, role, 0);
    let matchup = opponent
        .filter(|opponent| *opponent != 0)
        .and_then(|opponent| find(rows, champion, role, opponent));
    let (Some(base), Some(mut matchup)) = (base.clone(), matchup.clone()) else {
        return matchup.or(base);
    };
    for (index, name) in FIELDS.iter().enumerate() {
        let own = if CHAMPION_ONLY.contains(name) {
            None
        } else {
            matchup.fields[index].clone()
        };
        if own.is_none() && base.fields[index].is_some() {
            matchup.fields[index].clone_from(&base.fields[index]);
            matchup.inherited.push(name);
        } else {
            matchup.fields[index] = own;
        }
    }
    Some(matchup)
}

/// Texte affiché d'une rubrique : libellé pour une prio ou une vague, saisie sinon ; `None` si vide.
fn shown(name: &str, value: Option<&String>) -> Option<String> {
    let value = value.filter(|value| !value.is_empty())?;
    let labels: &[(&str, &str)] = if PRIO_FIELDS.contains(&name) {
        &PRIO_LABELS
    } else if name == "wave_plan" {
        &WAVE_LABELS
    } else {
        return Some(value.clone());
    };
    let label = labels.iter().find(|(known, _)| known == value);
    Some(label.map_or(value.as_str(), |(_, label)| label).to_owned())
}

/// Un indice mesuré en texte : « +4,2 pour toi », avec son échantillon (noms si connus).
fn index_line(entry: &Expected, me: Option<&str>, them: Option<&str>) -> IndexLine {
    let side = if entry.value > 0.0 {
        "pour toi"
    } else if entry.value < 0.0 {
        "pour lui"
    } else {
        "égal"
    };
    let named = |name: Option<&str>| {
        name.filter(|name| !name.is_empty())
            .map_or_else(String::new, |name| format!("{name} "))
    };
    // Les kills échangés valent quelques centièmes par partie : une décimale les écraserait à « +0,0 ».
    let digits = if entry.metric == "kills_6" { 2 } else { 1 };
    IndexLine {
        label: entry.label.to_string(),
        value: format!("{} {side}", signed(entry.value, digits)),
        sample: format!(
            "{}{} parties, {}{}",
            named(me),
            games_count(entry.n_me),
            named(them),
            games_count(entry.n_them)
        ),
    }
}

/// Pourcentage entier : « 55 % » (l'arrondi va au pair, comme `round`).
fn pct(share: f64) -> String {
    format!("{} %", (share * 100.0).round_ties_even())
}

/// Le bloc « One-tricks » en texte. `them` est le nom affiché de l'adversaire, repli sur l'identifiant
/// `OneTricks` du duel.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn duel_view(duel: &DuelSummary, me: Option<&str>, them: Option<&str>) -> DuelView {
    let foe = them
        .filter(|name| !name.is_empty())
        .unwrap_or(duel.opponent.as_str());
    let head = match me.filter(|name| !name.is_empty()) {
        Some(me) => format!("{me} contre {foe}"),
        None => format!("contre {foe}"),
    };
    let mut summary = vec![
        format!("{} de victoires", pct(duel.win_rate)),
        format!("{} or à 15 min", signed(duel.gold_diff_15, 0)),
    ];
    if let Some(fights) = duel.fight_win_rate {
        summary.push(format!("{} des combats en solo gagnés", pct(fights)));
    }
    let mut gaps: Vec<GapRow> = Vec::new();
    for (minute, metric, mean, half, _) in &duel.gaps {
        let digits = usize::from(*metric == "cs");
        let label = DUEL_GAP_LABELS
            .iter()
            .find_map(|(known, label)| (known == metric).then_some(*label))
            .unwrap_or_default();
        let cell = GapCell {
            minute: u32::try_from(*minute).unwrap_or(u32::MAX),
            text: format!("{} ± {}", signed(*mean, digits), fr(*half, digits)),
        };
        match gaps.iter_mut().find(|row| row.label == label) {
            Some(row) => row.cells.push(cell),
            None => gaps.push(GapRow {
                label: label.to_owned(),
                cells: vec![cell],
            }),
        }
    }
    DuelView {
        title: format!("One-tricks {head}, {} parties", games_count(duel.games)),
        summary: summary.join(" · "),
        gaps,
        solo: format!(
            "Solo kills avant {DUEL_SOLO_KILL_MINUTES} min : {} pour, {} contre",
            duel.solo_kills, duel.solo_deaths
        ),
        durations: duel
            .by_duration
            .iter()
            .filter(|(_, _, games)| *games > 0)
            .map(|(label, won, games)| {
                format!(
                    "{label} min : {} ({won}/{games})",
                    pct(*won as f64 / *games as f64)
                )
            })
            .collect(),
    }
}

/// Vue d'une fiche et de ses indices. `plan` est la fiche à montrer (déjà résolue) ; sans fiche seuls
/// les indices sont rendus, et `champion` / `opponent` (identifiants) donnent les noms de
/// l'échantillon. Avec une fiche, ses identifiants priment.
#[must_use]
pub fn plan_view<S: BuildHasher>(
    plan: Option<&GamePlan>,
    indices: &[Expected],
    names: &HashMap<i64, String, S>,
    champion: Option<i64>,
    opponent: Option<i64>,
    duel: Option<&DuelSummary>,
) -> PlanView {
    let name = |id: Option<i64>| id.and_then(|id| names.get(&id)).cloned();
    let (champion_name, opponent_name, role, rubrics) = match plan {
        None => (
            name(champion),
            name(opponent.filter(|id| *id != 0)),
            None,
            Vec::new(),
        ),
        Some(plan) => (
            name(Some(plan.champion)),
            name(Some(plan.opponent).filter(|id| *id != 0)),
            Some(plan.role.clone()),
            FIELDS
                .iter()
                .zip(&plan.fields)
                .map(|(key, value)| Rubric {
                    key: (*key).to_owned(),
                    label: RUBRIC_LABELS
                        .iter()
                        .find_map(|(known, label)| (known == key).then_some(*label))
                        .unwrap_or_default()
                        .to_owned(),
                    text: shown(key, value.as_ref()),
                    inherited: plan.inherited.contains(key),
                })
                .collect(),
        ),
    };
    PlanView {
        indices: indices
            .iter()
            .map(|entry| index_line(entry, champion_name.as_deref(), opponent_name.as_deref()))
            .collect(),
        duel: duel.map(|duel| duel_view(duel, champion_name.as_deref(), opponent_name.as_deref())),
        champion: champion_name,
        opponent: opponent_name,
        role,
        rubrics,
    }
}
