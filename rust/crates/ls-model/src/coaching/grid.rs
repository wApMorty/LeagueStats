//! Grille par rôle et références : norme, objectif (`coaching/grid.py`, SPEC-19 §4, §5).
//!
//! - **Norme** : les autres joueurs du même poste dans les parties précédentes (`game_metrics`,
//!   lignes hors joueur), sur les `NORM_WINDOW_GAMES` dernières.
//! - **Objectif** : l'historique `OneTricks` (100 parties Master+ du champion) pour les métriques
//!   qu'il publie. Aucune valeur repère sourcée n'a été retenue pour les autres (§5.2) : elles ne se
//!   lisent que contre la norme.
//!
//! La lecture de la page (`onetricks_objective` du Python, avec son cache de session) reste à
//! l'appelant : `ls-model` reçoit l'historique décodé.

use std::collections::BTreeMap;

use ls_domain::Role;
use ls_domain::config::coaching::MIN_OBJECTIVE_SAMPLE;
use ls_domain::onetricks::{OneTricksGame, onetricks_role};

pub use ls_domain::config::coaching::GRID;

use crate::coaching::metrics::metric;
use crate::stats::{py_sum, variance};

/// Moyenne, écart-type et taille d'échantillon d'une référence.
#[derive(Debug, Clone, PartialEq)]
pub struct Reference {
    /// Moyenne.
    pub mean: f64,
    /// Écart-type d'échantillon, `None` sous deux valeurs.
    pub sd: Option<f64>,
    /// Taille de l'échantillon.
    pub n: usize,
    /// Origine (texte affiché), vide pour une norme.
    pub source: String,
}

/// Poids de chaque métrique de `role` dans la grille (2 : principale, 1 : secondaire).
#[must_use]
pub fn grid_weights(role: Role) -> &'static [(&'static str, i64)] {
    GRID.iter()
        .find(|(r, _)| *r == role)
        .map_or(&[], |&(_, weights)| weights)
}

#[allow(clippy::cast_precision_loss)]
fn count(n: usize) -> f64 {
    n as f64
}

/// Référence des `values` (`None` si vide) : moyenne, écart-type d'échantillon (`None` sous deux
/// valeurs), effectif.
#[must_use]
pub fn reference_from(values: &[f64], source: &str) -> Option<Reference> {
    if values.is_empty() {
        return None;
    }
    Some(Reference {
        mean: py_sum(values.iter().copied()) / count(values.len()),
        sd: variance(values).map(f64::sqrt),
        n: values.len(),
        source: source.to_owned(),
    })
}

/// Norme d'une métrique à partir des valeurs des pairs.
///
/// Un écart face à l'adversaire direct est à somme nulle : dans les parties du joueur, ses
/// adversaires de lane ont exactement l'opposé de son propre écart, et leur moyenne ne mesurerait
/// que lui. Sa norme est donc 0 par construction ; seule sa dispersion (écart quadratique autour de
/// 0) vient des pairs.
#[must_use]
pub fn norm_reference(name: &str, values: &[f64]) -> Option<Reference> {
    if !metric(name).is_some_and(|m| m.zero_sum) {
        return reference_from(values, "");
    }
    if values.is_empty() {
        return None;
    }
    let sd = (values.len() > 1)
        .then(|| (py_sum(values.iter().map(|v| v * v)) / count(values.len())).sqrt());
    Some(Reference {
        mean: 0.0,
        sd,
        n: values.len(),
        source: String::new(),
    })
}

/// Écart orienté : positif = bonne nouvelle. `None` sans référence ni écart-type (un écart-type nul
/// compte pour absent).
#[must_use]
pub fn z_score(value: f64, reference: Option<&Reference>, sense: i64) -> Option<f64> {
    let reference = reference?;
    let sd = reference.sd.filter(|sd| *sd != 0.0)?;
    #[allow(clippy::cast_precision_loss)]
    Some(sense as f64 * (value - reference.mean) / sd)
}

// ---------- objectif `OneTricks` ----------

/// Métriques que publie `OneTricks`, dans l'ordre de `_ONETRICKS_METRICS` du Python.
pub const ONETRICKS_METRICS: [&str; 5] = [
    "cs_per_min",
    "deaths_per_10",
    "kill_participation",
    "gold_diff_15",
    "xp_diff_15",
];

/// Valeur de `name` tirée d'une partie de `matchHistory` (forme relevée le 2026-09-29 sur la page
/// Olaf top) ; `None` si un champ manque, n'est pas un nombre, ou si la durée est nulle.
fn extract(name: &str, game: &OneTricksGame) -> Option<f64> {
    let details = || game.details.as_ref();
    let stats = || details()?.player_data.as_ref()?.stats.as_ref();
    let duration = || details()?.game_duration.filter(|d| *d != 0.0);
    let roles = || game.game_roles.as_ref();
    match name {
        "cs_per_min" => Some(stats()?.cs? / (duration()? / 60.0)),
        "deaths_per_10" => Some(stats()?.deaths? / (duration()? / 600.0)),
        "kill_participation" => {
            let team_kills = details()?.team_kills.filter(|k| *k != 0.0)?;
            let stats = stats()?;
            Some((stats.kills? + stats.assists?) / team_kills)
        }
        "gold_diff_15" => roles()?.gd15,
        "xp_diff_15" => roles()?.exp15,
        _ => None,
    }
}

/// Références par métrique, sur les parties du rôle joué ; les parties mal formées sont ignorées et
/// une métrique sous `MIN_OBJECTIVE_SAMPLE` valeurs est écartée.
#[must_use]
pub fn objective_from_history(
    history: &[OneTricksGame],
    lane: Role,
    source: &str,
) -> BTreeMap<String, Reference> {
    let role = onetricks_role(lane);
    let games: Vec<&OneTricksGame> = history
        .iter()
        .filter(|g| g.game_roles.as_ref().and_then(|r| r.player_role.as_deref()) == Some(role))
        .collect();
    let mut refs = BTreeMap::new();
    for name in ONETRICKS_METRICS {
        let values: Vec<f64> = games.iter().filter_map(|g| extract(name, g)).collect();
        let label = format!("{source} n={}", values.len());
        if let Some(reference) = reference_from(&values, &label)
            && reference.n >= MIN_OBJECTIVE_SAMPLE
        {
            refs.insert(name.to_owned(), reference);
        }
    }
    refs
}
