//! Duel `OneTricks` de la page déjà en cache (`draft/duel_summary.py`, SPEC-59 §4.1) : lecture pure,
//! aucune requête.
//!
//! `matchupSummary` de la page du duel, réduit à `selected` (le duel contre l'adversaire de
//! `?matchup=`) et à ses courbes minute par minute (`frame`). Les courbes donnent des sommes et des
//! sommes de carrés par minute : moyenne `F[m] / tF[m]`, variance `F2[m] / tF[m] − moyenne²`.
//!
//! Les nombres se lisent comme `int()` et `float()` du Python sur du JSON : un décimal se tronque en
//! entier ; une chaîne ou un booléen donne `None` (le Python les convertirait), cas que
//! `OneTricks` n'envoie pas.

use ls_domain::config::draft::{
    DUEL_DURATION_LABELS, DUEL_GAP_MINUTES, DUEL_SOLO_KILL_MINUTES, DUEL_Z,
};
use ls_model::stats::py_sum;
use serde::Serialize;
use serde_json::Value;

/// Métrique affichée -> (somme, somme des carrés) dans les courbes `OneTricks`.
const CURVES: [(&str, &str, &str); 3] = [
    ("gold", "gF", "gF2"),
    ("cs", "cF", "cF2"),
    ("xp", "eF", "eF2"),
];

/// Un écart moyen : `(minute, métrique, moyenne, demi-intervalle à 95 %, parties à la minute)`.
pub type Gap = (usize, &'static str, f64, f64, i64);

/// Ce que les one-tricks de mon champion font contre mon vis-à-vis (`DuelSummary`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DuelSummary {
    /// Identifiant `OneTricks` de l'adversaire (« Darius »).
    pub opponent: String,
    /// Parties du duel.
    pub games: i64,
    /// Taux de victoire.
    pub win_rate: f64,
    /// Écart d'or à 15 minutes.
    pub gold_diff_15: f64,
    /// Combats en solo gagnés, `None` si absent.
    pub fight_win_rate: Option<f64>,
    /// Écarts moyens aux minutes de `DUEL_GAP_MINUTES`.
    pub gaps: Vec<Gap>,
    /// Solo kills avant `DUEL_SOLO_KILL_MINUTES`.
    pub solo_kills: i64,
    /// Solo morts avant `DUEL_SOLO_KILL_MINUTES`.
    pub solo_deaths: i64,
    /// `(libellé, victoires, parties)` par tranche de durée.
    pub by_duration: Vec<(String, i64, i64)>,
}

/// `int(valeur)` : entier tel quel, décimal tronqué vers zéro.
#[allow(clippy::cast_possible_truncation)]
fn to_int(value: &Value) -> Option<i64> {
    let number = value.as_number()?;
    number.as_i64().or_else(|| {
        let float = number.as_f64()?;
        (float.abs() < 9.0e18).then_some(float.trunc() as i64)
    })
}

/// `float(valeur)`.
fn to_float(value: &Value) -> Option<f64> {
    value.as_number()?.as_f64()
}

/// Valeur de vérité Python d'un JSON (`if selected.get("lowSample")`).
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|x| x != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// Le tableau `frame[key]`.
fn series<'a>(frame: &'a Value, key: &str) -> Option<&'a Vec<Value>> {
    frame.get(key)?.as_array()
}

/// Les écarts moyens et leur demi-intervalle à 95 % (`_gaps`).
#[allow(clippy::cast_precision_loss)]
fn gaps(frame: &Value) -> Option<Vec<Gap>> {
    let mut gaps = Vec::new();
    for minute in DUEL_GAP_MINUTES {
        let games = to_int(series(frame, "tF")?.get(minute)?)?;
        if games <= 0 {
            continue;
        }
        let n = games as f64;
        for (metric, total, squares) in CURVES {
            let mean = to_float(series(frame, total)?.get(minute)?)? / n;
            let variance =
                (to_float(series(frame, squares)?.get(minute)?)? / n - mean * mean).max(0.0);
            gaps.push((minute, metric, mean, DUEL_Z * (variance / n).sqrt(), games));
        }
    }
    Some(gaps)
}

/// `int(sum(frame[key][:DUEL_SOLO_KILL_MINUTES]))` : somme exacte des entiers, sinon des flottants.
#[allow(clippy::cast_possible_truncation)]
fn solo_sum(frame: &Value, key: &str) -> Option<i64> {
    let head: Vec<&Value> = series(frame, key)?
        .iter()
        .take(DUEL_SOLO_KILL_MINUTES)
        .collect();
    if head.iter().all(|v| v.is_i64()) {
        return Some(head.iter().filter_map(|v| v.as_i64()).sum());
    }
    let total = py_sum(
        head.iter()
            .map(|v| to_float(v))
            .collect::<Option<Vec<f64>>>()?,
    );
    (total.abs() < 9.0e18).then_some(total.trunc() as i64)
}

/// Victoires et parties par tranche ; les tranches sans libellé s'ajoutent à la dernière
/// (`_by_duration`). `None` si `wF` et `lF` n'ont pas la même longueur.
fn by_duration(frame: &Value) -> Option<Vec<(String, i64, i64)>> {
    let (won, lost) = (series(frame, "wF")?, series(frame, "lF")?);
    if won.len() != lost.len() {
        return None;
    }
    let slots = DUEL_DURATION_LABELS.len();
    let (mut wins, mut games) = (vec![0_i64; slots], vec![0_i64; slots]);
    for (index, (w, l)) in won.iter().zip(lost).enumerate() {
        let (w, l) = (to_int(w)?, to_int(l)?);
        let slot = index.min(slots - 1);
        wins[slot] += w;
        games[slot] += w + l;
    }
    Some(
        DUEL_DURATION_LABELS
            .iter()
            .zip(wins.into_iter().zip(games))
            .map(|(label, (wins, games))| ((*label).to_owned(), wins, games))
            .collect(),
    )
}

/// Résumé du duel d'une page réduite par `_trim` (`read`).
///
/// `None` si la page est absente, sans `matchupSummary`, marquée `lowSample` par `OneTricks`, ou si
/// sa structure diffère. Ne panique jamais.
#[must_use]
pub fn read(page: Option<&Value>) -> Option<DuelSummary> {
    let summary = page?.get("matchupSummary")?;
    let (selected, frame) = (summary.get("selected")?, summary.get("frame")?);
    if !selected.is_object() || selected.get("lowSample").is_some_and(truthy) {
        return None;
    }
    let fight = selected.get("fightWR").filter(|v| !v.is_null());
    Some(DuelSummary {
        opponent: match selected.get("id")? {
            Value::String(text) => text.clone(),
            other => to_int(other)?.to_string(),
        },
        games: to_int(selected.get("games")?)?,
        win_rate: to_float(selected.get("wr")?)?,
        gold_diff_15: to_float(selected.get("gd15")?)?,
        fight_win_rate: match fight {
            Some(value) => Some(to_float(value)?),
            None => None,
        },
        gaps: gaps(frame)?,
        solo_kills: solo_sum(frame, "skF")?,
        solo_deaths: solo_sum(frame, "sdF")?,
        by_duration: by_duration(frame)?,
    })
}
