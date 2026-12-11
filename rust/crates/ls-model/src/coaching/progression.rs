//! Suivi dans le temps : schémas, profil, tendances, LP (`coaching/progression.py`, SPEC-19 §7).
//!
//! Tout se lit dans l'historique du joueur (`game_metrics`) et les relevés de rang, sans appel LCU.
//! Aucun verdict sous les seuils d'échantillon : l'ignorance reste visible.

use ls_db::repo::coaching::HistoryRow;
use ls_db::repo::ranks::RankShot;
use ls_domain::Role;
use ls_domain::config::coaching::{
    MIN_ABS_Z, MIN_NORM_SAMPLE, MIN_TREND_SAMPLE, RECURRENCE_ALPHA, RECURRENCE_WINDOW, TREND_MIN_T,
};

use crate::coaching::grid::grid_weights;
use crate::coaching::metrics::metric;
use crate::stats::{binomial_tail, py_sum, variance};

/// Paliers, du plus bas au plus haut.
pub const TIERS: [&str; 10] = [
    "IRON",
    "BRONZE",
    "SILVER",
    "GOLD",
    "PLATINUM",
    "EMERALD",
    "DIAMOND",
    "MASTER",
    "GRANDMASTER",
    "CHALLENGER",
];

/// Divisions, de la plus basse à la plus haute.
pub const DIVISIONS: [&str; 4] = ["IV", "III", "II", "I"];

/// Constat trop fréquent sur les dernières parties pour être du bruit.
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    /// Métrique.
    pub metric: &'static str,
    /// `negative` ou `positive`.
    pub polarity: &'static str,
    /// Parties qui franchissent le seuil.
    pub count: usize,
    /// Parties lues.
    pub games: usize,
    /// Probabilité du test binomial.
    pub p_value: f64,
}

/// Écart moyen d'une métrique sur une fenêtre de parties.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowGap {
    /// Métrique.
    pub metric: &'static str,
    /// `z_norm` moyen sur la fenêtre (parties à norme fiable seulement).
    pub mean_z: f64,
    /// Un z par partie, de la plus ancienne à la plus récente.
    pub zs: Vec<Option<f64>>,
    /// Parties, alignées sur `zs`.
    pub game_ids: Vec<i64>,
    /// Valeur moyenne de la fenêtre.
    pub mean_value: f64,
    /// Moyenne des normes des parties à norme fiable.
    pub mean_norm: Option<f64>,
    /// Objectif `OneTricks` de la dernière partie.
    pub objective: Option<f64>,
}

/// Valeur brute des dernières parties contre celles d'avant.
#[derive(Debug, Clone, PartialEq)]
pub struct Trend {
    /// Métrique.
    pub metric: &'static str,
    /// Moyenne de la moitié la plus ancienne.
    pub before: f64,
    /// Moyenne de la moitié la plus récente.
    pub after: f64,
    /// Écart orienté : positif = progrès.
    pub t: f64,
    /// Parties comparées.
    pub games: usize,
}

impl Trend {
    /// `progrès`, `recul` ou `stable`, selon `TREND_MIN_T`.
    #[must_use]
    pub fn verdict(&self) -> &'static str {
        if self.t >= TREND_MIN_T {
            "progrès"
        } else if self.t <= -TREND_MIN_T {
            "recul"
        } else {
            "stable"
        }
    }
}

/// Norme fiable : un `z_norm` calculé sur au moins `MIN_NORM_SAMPLE` valeurs.
fn reliable(row: &HistoryRow) -> bool {
    row.z_norm.is_some()
        && row
            .norm_n
            .is_some_and(|n| usize::try_from(n).is_ok_and(|n| n >= MIN_NORM_SAMPLE))
}

/// Lignes d'une métrique, de la plus récente à la plus ancienne.
fn series<'a>(history: &'a [HistoryRow], metric: &str, reliable_norm: bool) -> Vec<&'a HistoryRow> {
    history
        .iter()
        .filter(|r| r.metric == metric && (!reliable_norm || reliable(r)))
        .collect()
}

#[allow(clippy::cast_precision_loss)]
fn mean(values: impl IntoIterator<Item = f64>) -> f64 {
    let values: Vec<f64> = values.into_iter().collect();
    py_sum(values.iter().copied()) / values.len() as f64
}

/// P(Z <= z) pour une loi normale centrée réduite (`lower_tail`).
#[must_use]
pub fn lower_tail(z: f64) -> f64 {
    0.5 * (1.0 + libm::erf(z / std::f64::consts::SQRT_2))
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Constats trop fréquents sur les dernières parties pour être du bruit.
///
/// Sous l'hypothèse nulle (joueur au niveau de ses pairs), `z_norm` suit à peu près une loi
/// normale : un écart au-delà de `MIN_ABS_Z` a une probabilité connue, et le test binomial de
/// SPEC-15 §3.2.1 dit si sa fréquence la dépasse. Du plus net au moins net.
#[must_use]
pub fn patterns(history: &[HistoryRow], role: Role) -> Vec<Pattern> {
    let base_rate = lower_tail(-MIN_ABS_Z);
    let mut found = Vec::new();
    for &(name, _) in grid_weights(role) {
        let all = series(history, name, true);
        let recent = &all[..all.len().min(RECURRENCE_WINDOW)];
        if recent.len() < MIN_TREND_SAMPLE {
            continue;
        }
        let z_of = |r: &&HistoryRow| r.z_norm.unwrap_or(0.0);
        let sides = [
            (
                "negative",
                recent.iter().filter(|r| z_of(r) <= -MIN_ABS_Z).count(),
            ),
            (
                "positive",
                recent.iter().filter(|r| z_of(r) >= MIN_ABS_Z).count(),
            ),
        ];
        for (polarity, hits) in sides {
            let p_value = binomial_tail(count(recent.len()), base_rate, count(hits));
            if hits > 0 && p_value < RECURRENCE_ALPHA {
                found.push(Pattern {
                    metric: name,
                    polarity,
                    count: hits,
                    games: recent.len(),
                    p_value,
                });
            }
        }
    }
    found.sort_by(|a, b| a.p_value.total_cmp(&b.p_value));
    found
}

/// `(métrique, z_norm moyen, parties)`, du plus faible au plus fort.
#[must_use]
pub fn profile(history: &[HistoryRow], role: Role) -> Vec<(&'static str, f64, usize)> {
    let mut rows = Vec::new();
    for &(name, _) in grid_weights(role) {
        let rows_of = series(history, name, true);
        if rows_of.len() >= MIN_TREND_SAMPLE {
            rows.push((
                name,
                mean(rows_of.iter().filter_map(|r| r.z_norm)),
                rows_of.len(),
            ));
        }
    }
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    rows
}

/// `(métrique, z_objective moyen, parties)` sur les `RECURRENCE_WINDOW` dernières parties, du plus
/// bas au plus haut ; seules les métriques de la grille qui ont un objectif.
#[must_use]
pub fn objective_gaps(history: &[HistoryRow], role: Role) -> Vec<(&'static str, f64, usize)> {
    let mut rows = Vec::new();
    for &(name, _) in grid_weights(role) {
        let all = series(history, name, false);
        let zs: Vec<f64> = all[..all.len().min(RECURRENCE_WINDOW)]
            .iter()
            .filter_map(|r| r.z_objective)
            .collect();
        if zs.len() >= MIN_TREND_SAMPLE {
            rows.push((name, mean(zs.iter().copied()), zs.len()));
        }
    }
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    rows
}

/// Écart moyen de chaque métrique de la grille sur les `games` dernières parties du poste.
///
/// Du plus faible au plus fort, pondéré par le rang de la grille comme `Finding::weighted`. Une
/// métrique sous `MIN_TREND_SAMPLE` parties à norme fiable n'est pas classée.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn window_gaps(history: &[HistoryRow], role: Role, games: usize) -> Vec<WindowGap> {
    let mut found: Vec<(i64, WindowGap)> = Vec::new();
    for &(name, weight) in grid_weights(role) {
        let all = series(history, name, false);
        let recent = &all[..all.len().min(games)];
        let sure: Vec<&&HistoryRow> = recent.iter().filter(|r| reliable(r)).collect();
        if sure.len() < MIN_TREND_SAMPLE {
            continue;
        }
        let ordered: Vec<&&HistoryRow> = recent.iter().rev().collect();
        found.push((
            weight,
            WindowGap {
                metric: name,
                mean_z: mean(sure.iter().filter_map(|r| r.z_norm)),
                zs: ordered
                    .iter()
                    .map(|r| if reliable(r) { r.z_norm } else { None })
                    .collect(),
                game_ids: ordered.iter().map(|r| r.game_id).collect(),
                mean_value: mean(recent.iter().map(|r| r.value)),
                mean_norm: Some(mean(sure.iter().filter_map(|r| r.norm_mean))),
                objective: recent.first().and_then(|r| r.objective_value),
            },
        ));
    }
    found.sort_by(|a, b| (a.1.mean_z * a.0 as f64).total_cmp(&(b.1.mean_z * b.0 as f64)));
    found.into_iter().map(|(_, gap)| gap).collect()
}

/// Valeur brute des dernières parties contre celles d'avant, par métrique : deux moitiés de
/// fenêtre et un t de Welch, du plus net au moins net.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn trends(history: &[HistoryRow], role: Role) -> Vec<Trend> {
    let mut found = Vec::new();
    for &(name, _) in grid_weights(role) {
        let all = series(history, name, false);
        let values: Vec<f64> = all[..all.len().min(2 * RECURRENCE_WINDOW)]
            .iter()
            .map(|r| r.value)
            .collect();
        let half = values.len() / 2;
        if half < MIN_TREND_SAMPLE {
            continue;
        }
        let (recent, older) = (&values[..half], &values[half..2 * half]);
        let (Some(var_recent), Some(var_older)) = (variance(recent), variance(older)) else {
            continue;
        };
        let spread = (var_recent / half as f64 + var_older / half as f64).sqrt();
        if spread == 0.0 {
            continue;
        }
        let sense = metric(name).map_or(1, |m| m.sense);
        let (after, before) = (mean(recent.iter().copied()), mean(older.iter().copied()));
        found.push(Trend {
            metric: name,
            before,
            after,
            t: sense as f64 * (after - before) / spread,
            games: 2 * half,
        });
    }
    found.sort_by(|a, b| b.t.abs().total_cmp(&a.t.abs()));
    found
}

/// Rang en échelle continue : palier × 400 + division × 100 + LP (SPEC-19 §8).
#[must_use]
pub fn lp_scale(tier: &str, division: Option<&str>, lp: i64) -> i64 {
    let index = TIERS.iter().position(|t| *t == tier).unwrap_or(0);
    let mut division_index = division
        .and_then(|d| DIVISIONS.iter().position(|x| *x == d))
        .unwrap_or(0);
    if index >= 7 {
        // MASTER et au-dessus n'ont pas de division
        division_index = 0;
    }
    let (index, division_index) = (
        i64::try_from(index).unwrap_or(0),
        i64::try_from(division_index).unwrap_or(0),
    );
    index * 400 + division_index * 100 + lp
}

/// Évolution d'une file : première photo, dernière photo, écart en LP sur l'échelle continue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LpChange {
    /// File.
    pub queue: String,
    /// Première photo de la file.
    pub first: RankShot,
    /// Dernière photo de la file.
    pub last: RankShot,
    /// Écart en LP.
    pub delta: i64,
}

/// Une évolution par file, dans l'ordre de première apparition (`lp_changes`).
#[must_use]
pub fn lp_changes(snapshots: &[RankShot]) -> Vec<LpChange> {
    let mut queues: Vec<&str> = Vec::new();
    for shot in snapshots {
        if !queues.contains(&shot.queue.as_str()) {
            queues.push(&shot.queue);
        }
    }
    queues
        .into_iter()
        .filter_map(|queue| {
            let mut shots = snapshots.iter().filter(|s| s.queue == queue);
            let first = shots.next()?;
            let last = shots.next_back().unwrap_or(first);
            let scale = |s: &RankShot| lp_scale(&s.tier, s.division.as_deref(), s.lp);
            Some(LpChange {
                queue: queue.to_owned(),
                first: first.clone(),
                last: last.clone(),
                delta: scale(last) - scale(first),
            })
        })
        .collect()
}
