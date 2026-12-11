//! Calculs de l'écran Résultats (`coaching/results.py`, SPEC-57 §4.6).
//!
//! Module pur, sans accès base : les entrées sont les parties de `result_games`, de la plus
//! ancienne à la plus récente. Toutes les bornes viennent de `ls-domain::config::coaching`. Les
//! instants se comptent en secondes entières, comme `fromisoformat(created[:19])` du Python.

use ls_db::repo::coaching::ResultGame;
use ls_domain::config::coaching::{
    RESULTS_DURATION_BOUNDS_MIN, RESULTS_GOLD_BAND, RESULTS_SESSION_GAP_MIN, RESULTS_SESSION_RANKS,
};

/// Libellé, parties, victoires d'un groupe.
pub type Row = (String, usize, usize);

/// Parties, victoires et défaites de la session en cours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionCount {
    /// Parties de la session.
    pub games: usize,
    /// Victoires.
    pub wins: usize,
    /// Défaites.
    pub losses: usize,
}

/// Début de la partie, en secondes depuis l'époque Unix.
fn start(game: &ResultGame) -> i64 {
    game.created_ms.div_euclid(1000)
}

/// Fin de la partie : début plus durée (0 si la durée est inconnue).
fn end(game: &ResultGame) -> i64 {
    start(game) + game.duration_s.unwrap_or(0)
}

fn row(label: String, games: &[&ResultGame]) -> Row {
    (label, games.len(), games.iter().filter(|g| g.win).count())
}

/// Découpe les parties en sessions : une pause de plus de `gap_min` minutes entre la fin d'une
/// partie et le début de la suivante ouvre une nouvelle session.
#[must_use]
pub fn sessions(games: &[ResultGame], gap_min: i64) -> Vec<&[ResultGame]> {
    let gap = gap_min * 60;
    let mut result = Vec::new();
    let mut from = 0;
    for i in 1..games.len() {
        if start(&games[i]) - end(&games[i - 1]) > gap {
            result.push(&games[from..i]);
            from = i;
        }
    }
    if !games.is_empty() {
        result.push(&games[from..]);
    }
    result
}

/// Parties, victoires et défaites de la session en cours. Tout à zéro si la dernière partie s'est
/// terminée il y a plus de `gap_min` minutes avant `now_ms` (UTC).
#[must_use]
pub fn current_session(games: &[ResultGame], now_ms: i64, gap_min: i64) -> SessionCount {
    let idle = SessionCount {
        games: 0,
        wins: 0,
        losses: 0,
    };
    let Some(last) = games.last() else {
        return idle;
    };
    if now_ms - end(last) * 1000 > gap_min * 60_000 {
        return idle;
    }
    let session = sessions(games, gap_min).pop().unwrap_or_default();
    let wins = session.iter().filter(|g| g.win).count();
    SessionCount {
        games: session.len(),
        wins,
        losses: session.len() - wins,
    }
}

/// Avance, équilibre et retard à 15 min, aux bornes `RESULTS_GOLD_BAND` (bornes incluses dans
/// l'équilibre). Une partie sans `gold_diff_15` n'entre dans aucune ligne.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn by_gold(games: &[ResultGame]) -> Vec<Row> {
    let band = RESULTS_GOLD_BAND as f64;
    let known: Vec<(&ResultGame, f64)> = games
        .iter()
        .filter_map(|g| g.gold_diff_15.map(|d| (g, d)))
        .collect();
    let pick = |keep: &dyn Fn(f64) -> bool| -> Vec<&ResultGame> {
        known
            .iter()
            .filter(|(_, d)| keep(*d))
            .map(|(g, _)| *g)
            .collect()
    };
    vec![
        row(
            format!("Avance > {RESULTS_GOLD_BAND}"),
            &pick(&|d| d > band),
        ),
        row(
            format!("Égalité ±{RESULTS_GOLD_BAND}"),
            &pick(&|d| -band <= d && d <= band),
        ),
        row(
            format!("Retard > {RESULTS_GOLD_BAND}"),
            &pick(&|d| d < -band),
        ),
    ]
}

/// Parties courtes, moyennes et longues, aux bornes `RESULTS_DURATION_BOUNDS_MIN` (borne basse
/// incluse, borne haute exclue). Une partie sans durée n'entre dans aucune ligne.
#[must_use]
pub fn by_duration(games: &[ResultGame]) -> Vec<Row> {
    let (low_min, high_min) = RESULTS_DURATION_BOUNDS_MIN;
    let (low, high) = (low_min * 60, high_min * 60);
    let timed: Vec<(&ResultGame, i64)> = games
        .iter()
        .filter_map(|g| g.duration_s.map(|d| (g, d)))
        .collect();
    let pick = |keep: &dyn Fn(i64) -> bool| -> Vec<&ResultGame> {
        timed
            .iter()
            .filter(|(_, d)| keep(*d))
            .map(|(g, _)| *g)
            .collect()
    };
    vec![
        row(format!("< {low_min} min"), &pick(&|d| d < low)),
        row(
            format!("{low_min} à {high_min} min"),
            &pick(&|d| low <= d && d < high),
        ),
        row(format!("{high_min} min et +"), &pick(&|d| d >= high)),
    ]
}

/// Parties selon leur rang dans leur session (sessions de `RESULTS_SESSION_GAP_MIN`) : 1 à
/// `RESULTS_SESSION_RANKS.0` - 1, à partir de `RESULTS_SESSION_RANKS.0`, puis à partir de
/// `RESULTS_SESSION_RANKS.1` (ligne « dont », sous-ensemble de la précédente).
#[must_use]
pub fn by_session_rank(games: &[ResultGame]) -> Vec<Row> {
    let (first, late) = RESULTS_SESSION_RANKS;
    let ranked: Vec<(i64, &ResultGame)> = sessions(games, RESULTS_SESSION_GAP_MIN)
        .into_iter()
        .flat_map(|session| (1_i64..).zip(session))
        .collect();
    let pick = |keep: &dyn Fn(i64) -> bool| -> Vec<&ResultGame> {
        ranked
            .iter()
            .filter(|(r, _)| keep(*r))
            .map(|(_, g)| *g)
            .collect()
    };
    vec![
        row(format!("Parties 1 à {}", first - 1), &pick(&|r| r < first)),
        row(format!("Parties {first}+"), &pick(&|r| r >= first)),
        row(format!("dont {late}+"), &pick(&|r| r >= late)),
    ]
}

/// `((suivies, victoires), (non suivies, victoires))`. Le conseil est suivi si mon pick est le
/// n° 1 recommandé ; les parties sans l'un des deux ids sont ignorées.
#[must_use]
pub fn adherence(games: &[ResultGame]) -> ((usize, usize), (usize, usize)) {
    let paired = games
        .iter()
        .filter_map(|g| Some((g, g.recommended_champion_id? == g.picked_champion_id?)));
    let (mut followed, mut others) = ((0, 0), (0, 0));
    for (game, is_followed) in paired {
        let side = if is_followed {
            &mut followed
        } else {
            &mut others
        };
        side.0 += 1;
        side.1 += usize::from(game.win);
    }
    (followed, others)
}
