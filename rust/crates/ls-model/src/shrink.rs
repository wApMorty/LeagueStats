//! Shrink des paires (SPEC-13, `analysis/shrink.py`) : K de `confidence(games, K)` mesuré sur la
//! table des paires (`d_obs = d_vrai + bruit`, bruit de variance `C/n`), lecture du K stocké dans
//! `derived_values`, et winrate de lane rétréci vers la moyenne de la lane (SPEC-18, SPEC-43).
//!
//! Le calcul ne fait aucune écriture : `refresh_shrink_k` (écriture dans `derived_values`) revient à
//! la tâche 340.

use ls_db::Db;
use ls_db::repo::derived::{DerivedKey, get_derived};
use ls_domain::config::analysis::{
    CONFIDENCE_K, SHRINK_K_MAX, SHRINK_K_MIN, SHRINK_MAX_SIGNAL_VARIANCE,
};
use ls_domain::{ChampionId, Role};

use crate::ModelError;
use crate::matrix::MatchupMatrix;
use crate::stats::{confidence, py_sum};

/// Un échantillon `(delta2 en points de winrate, winrate en %, games)` (`Sample` du Python).
pub type Sample = (f64, f64, i64);

/// Table de paires dont le K est mesuré (`_TABLES` du Python).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairKind {
    /// Table `matchups` (`shrink_k_matchup`).
    Matchups,
    /// Table `synergies` (`shrink_k_synergy`).
    Synergies,
}

/// Nombre d'itérations de la bissection de [`estimate_signal_variance`] (défaut du Python).
const BISECTION_ITERATIONS: u32 = 60;

/// K de chaque table de paires. `None` : pas de signal mesurable (le Python garde alors sa valeur).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ShrinkK {
    /// K des matchups, s'il est mesuré ou stocké.
    pub matchup: Option<f64>,
    /// K des synergies, s'il est mesuré ou stocké.
    pub synergy: Option<f64>,
}

impl ShrinkK {
    /// K des matchups, ou le repli `CONFIDENCE_K` (`read_shrink_k`).
    #[must_use]
    pub fn matchup_or_fallback(&self) -> f64 {
        self.matchup.unwrap_or(CONFIDENCE_K)
    }

    /// K des synergies, ou le repli `CONFIDENCE_K` (`read_shrink_k`).
    #[must_use]
    pub fn synergy_or_fallback(&self) -> f64 {
        self.synergy.unwrap_or(CONFIDENCE_K)
    }

    /// Vrai quand les deux K viennent d'une mesure, pas du repli (`shrink_is_measured`).
    #[must_use]
    pub fn is_measured(&self) -> bool {
        self.matchup.is_some() && self.synergy.is_some()
    }
}

/// Variance d'échantillonnage d'un winrate sur `games` parties, en points de winrate²
/// (`noise_variance` : `10000 · p (1 − p) / games`).
#[must_use]
pub fn noise_variance(winrate_pct: f64, games: i64) -> f64 {
    let p = winrate_pct / 100.0;
    #[allow(clippy::cast_precision_loss)]
    let games = games as f64;
    10000.0 * p * (1.0 - p) / games
}

/// Échantillons d'une table : lignes à `games > 0` (`fetch_samples`).
#[must_use]
pub fn samples(matrix: &MatchupMatrix, kind: PairKind) -> Vec<Sample> {
    let rows = match kind {
        PairKind::Matchups => matrix.raw_matchups(),
        PairKind::Synergies => matrix.raw_synergies(),
    };
    rows.iter()
        .filter(|r| r.games > 0)
        .map(|r| (r.delta2, r.winrate, r.games))
        .collect()
}

/// Variance du signal, hors bruit d'échantillonnage (MLE à un paramètre, bissection à
/// [`BISECTION_ITERATIONS`] pas). `0.0` quand la table ne dépasse pas son propre bruit : aucun
/// signal mesurable, pas une erreur.
#[must_use]
pub fn estimate_signal_variance(samples: &[Sample]) -> f64 {
    let terms: Vec<(f64, f64)> = samples
        .iter()
        .filter(|&&(_, wr, games)| games > 0 && 0.0 < wr && wr < 100.0)
        .map(|&(d2, wr, games)| (d2 * d2, noise_variance(wr, games)))
        .collect();
    if terms.is_empty() {
        return 0.0;
    }
    let score = |v: f64| {
        py_sum(
            terms
                .iter()
                .map(|&(d2, c)| (d2 - (v + c)) / (v + c).powf(2.0)),
        )
    };
    let mut low = 0.0_f64;
    let mut high = SHRINK_MAX_SIGNAL_VARIANCE;
    if score(low) <= 0.0 {
        return 0.0;
    }
    if score(high) >= 0.0 {
        return high;
    }
    // Moyennes écrites comme le Python : `f64::midpoint` peut différer d'un ulp.
    #[allow(clippy::manual_midpoint)]
    for _ in 0..BISECTION_ITERATIONS {
        let mid = (low + high) / 2.0;
        if score(mid) > 0.0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    #[allow(clippy::manual_midpoint)]
    {
        (low + high) / 2.0
    }
}

/// `K = C / var_signal` pour `confidence(games, K)`, borné à `[SHRINK_K_MIN, SHRINK_K_MAX]` ;
/// `None` si l'échantillon est vide ou sans signal mesurable (`estimate_shrink_k`).
#[must_use]
pub fn estimate_shrink_k(samples: &[Sample]) -> Option<f64> {
    let usable: Vec<Sample> = samples
        .iter()
        .copied()
        .filter(|&(_, wr, games)| games > 0 && 0.0 < wr && wr < 100.0)
        .collect();
    if usable.is_empty() {
        return None;
    }
    let variance = estimate_signal_variance(&usable);
    if variance <= 0.0 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let count = usable.len() as f64;
    let mean_c = py_sum(usable.iter().map(|&(_, wr, _)| noise_variance(wr, 1))) / count;
    Some((mean_c / variance).clamp(SHRINK_K_MIN, SHRINK_K_MAX))
}

/// K mesuré de chaque table, ce que `refresh_shrink_k` écrirait (l'écriture est en tâche 340).
#[must_use]
pub fn shrink_k_values(matrix: &MatchupMatrix) -> ShrinkK {
    ShrinkK {
        matchup: estimate_shrink_k(&samples(matrix, PairKind::Matchups)),
        synergy: estimate_shrink_k(&samples(matrix, PairKind::Synergies)),
    }
}

/// Lit le K stocké dans `derived_values` (clé `shrink_k`, `{"matchups", "synergies"}`). Une valeur
/// absente, non finie ou non positive donne `None` pour sa table (`_stored_k`).
///
/// # Errors
///
/// Erreur de lecture de la base, ou JSON stocké illisible.
pub async fn read_shrink_k(db: &Db) -> Result<ShrinkK, ModelError> {
    let Some(stored) = get_derived(db, DerivedKey::ShrinkK).await? else {
        return Ok(ShrinkK::default());
    };
    Ok(ShrinkK {
        matchup: stored_k(&stored.value, "matchups"),
        synergy: stored_k(&stored.value, "synergies"),
    })
}

/// K d'une table dans la valeur JSON stockée, s'il est fini et strictement positif.
fn stored_k(value: &serde_json::Value, key: &str) -> Option<f64> {
    value
        .get(key)
        .and_then(serde_json::Value::as_f64)
        .filter(|k| k.is_finite() && *k > 0.0)
}

/// `({champion: winrate rétréci}, moyenne pondérée)` ; vide et `0.0` sans parties (`_shrunk`).
fn shrink_raw(raw: &[(ChampionId, f64, i64)]) -> (Vec<(ChampionId, f64)>, f64) {
    let total_games: i64 = raw.iter().map(|&(_, _, games)| games).sum();
    if total_games == 0 {
        return (Vec::new(), 0.0);
    }
    #[allow(clippy::cast_precision_loss)]
    let mean = py_sum(raw.iter().map(|&(_, wr, games)| wr * games as f64)) / total_games as f64;
    let samples: Vec<Sample> = raw
        .iter()
        .map(|&(_, wr, games)| (wr - mean, wr, games))
        .collect();
    let k = estimate_shrink_k(&samples).unwrap_or(CONFIDENCE_K);
    let shrunk = raw
        .iter()
        .map(|&(id, wr, games)| (id, mean + (wr - mean) * confidence(games, Some(k))))
        .collect();
    (shrunk, mean)
}

/// Winrate de chaque champion sur `role`, rétréci vers la moyenne de la lane (SPEC-18), par
/// identifiant croissant. Vide sans données (`shrunk_lane_winrates`).
#[must_use]
pub fn shrunk_lane_winrates(matrix: &MatchupMatrix, role: Option<Role>) -> Vec<(ChampionId, f64)> {
    shrink_raw(&matrix.lane_winrates(role)).0
}

/// Force de chaque champion sur `role` : winrate rétréci moins la moyenne de la lane (SPEC-43),
/// par identifiant croissant (`lane_strength`). Le Python rend les clés en minuscules : c'est au
/// test de les produire.
#[must_use]
pub fn lane_strength(matrix: &MatchupMatrix, role: Option<Role>) -> Vec<(ChampionId, f64)> {
    let (shrunk, mean) = shrink_raw(&matrix.lane_winrates(role));
    shrunk
        .into_iter()
        .map(|(id, value)| (id, value - mean))
        .collect()
}
