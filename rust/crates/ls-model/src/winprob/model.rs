//! Régression logistique de la win chance, inférence seulement (`winprob/model.py`, SPEC-20 §4).
//!
//! Variables de [`State`] (différences bleu moins rouge) et leurs produits avec le temps, pour
//! qu'un écart de kills pèse différemment à 10 et à 30 min. L'ajustement (`fit`) vient avec la
//! tâche 337.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::stats::py_sum;
use crate::winprob::state::State;

/// Variables du modèle : tout sauf le temps, qui n'entre que par les produits, et les CS :
/// `creepScore` de la Live Client API est arrondi à la dizaine et ignore une partie du jeu en
/// forêt (spike du 2026-10-02), et le modèle ne perd que 0,001 de Brier sans eux.
pub const INPUTS: [&str; 12] = [
    "kills",
    "towers",
    "inhibitors",
    "dragons",
    "soul",
    "herald",
    "grubs",
    "baron",
    "elder",
    "level",
    "dead",
    "dead_s",
];

/// Le modèle de production ajoute l'a priori de draft (`winprob::draft`), absent de [`FEATURES`](crate::winprob::state::FEATURES) :
/// ce n'est pas un état de partie, et [`expand`] le prend à 0 quand il n'est pas renseigné.
pub const MODEL_INPUTS: [&str; 13] = [
    "kills",
    "towers",
    "inhibitors",
    "dragons",
    "soul",
    "herald",
    "grubs",
    "baron",
    "elder",
    "level",
    "dead",
    "dead_s",
    "draft",
];

/// Échelle du temps des produits variable × temps, en minutes.
pub const TIME_SCALE_MIN: f64 = 30.0;

/// Borne du logit avant la sigmoïde : la probabilité reste strictement dans ]0, 1[.
const LOGIT_CLAMP: f64 = 30.0;

/// Sigmoïde bornée à ±30 (`_sigmoid`).
#[must_use]
pub fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x.clamp(-LOGIT_CLAMP, LOGIT_CLAMP)).exp())
}

/// Vecteur du modèle : variables, puis variables × temps. Un nom inconnu de [`State::get`] vaut 0.
#[must_use]
pub fn expand<S: AsRef<str>>(state: &State, inputs: &[S]) -> Vec<f64> {
    let base: Vec<f64> = inputs
        .iter()
        .map(|name| state.get(name.as_ref()).unwrap_or(0.0))
        .collect();
    let t = state.time_min / TIME_SCALE_MIN;
    let timed = base.iter().map(|v| v * t);
    base.iter()
        .copied()
        .chain(timed.collect::<Vec<_>>())
        .collect()
}

/// Modèle de win chance illisible ou incohérent.
#[derive(Debug, thiserror::Error)]
pub enum WinModelError {
    /// JSON illisible.
    #[error("json : {0}")]
    Json(#[from] serde_json::Error),
    /// Entrée inconnue ou longueurs incohérentes.
    #[error("modèle invalide : {0}")]
    Invalid(String),
}

/// Forme sérialisée du modèle (le JSON de `data/winprob_model.json`).
#[derive(Debug, Serialize, Deserialize)]
struct Stored {
    inputs: Vec<String>,
    mean: Vec<f64>,
    scale: Vec<f64>,
    weights: Vec<f64>,
    #[serde(default)]
    meta: Option<serde_json::Value>,
}

/// Modèle de win chance : régression logistique sur variables centrées-réduites.
#[derive(Debug, Clone, PartialEq)]
pub struct WinModel {
    /// Variables d'entrée, dans l'ordre des poids.
    pub inputs: Vec<String>,
    /// Moyenne de chaque variable développée (`expand`).
    pub mean: Vec<f64>,
    /// Écart type de chaque variable développée.
    pub scale: Vec<f64>,
    /// Poids ; le dernier est le biais.
    pub weights: Vec<f64>,
    /// Parties, patch et date de l'entraînement.
    pub meta: Option<serde_json::Value>,
    version: String,
}

impl WinModel {
    /// Construit le modèle et calcule son identifiant : `wp-` suivi des 8 premiers hex du SHA-256
    /// du JSON `serde_json` des entrées et des poids.
    ///
    /// # Errors
    ///
    /// Une entrée inconnue de [`State::get`], ou des longueurs incohérentes (`mean` et `scale` de
    /// 2 × entrées, `weights` d'une case de plus pour le biais).
    pub fn new(
        inputs: Vec<String>,
        mean: Vec<f64>,
        scale: Vec<f64>,
        weights: Vec<f64>,
        meta: Option<serde_json::Value>,
    ) -> Result<Self, WinModelError> {
        if let Some(name) = inputs.iter().find(|n| State::default().get(n).is_none()) {
            return Err(WinModelError::Invalid(format!("entrée inconnue : {name}")));
        }
        let d = 2 * inputs.len();
        if mean.len() != d || scale.len() != d || weights.len() != d + 1 {
            return Err(WinModelError::Invalid(format!(
                "longueurs : {} entrées, {} moyennes, {} échelles, {} poids",
                inputs.len(),
                mean.len(),
                scale.len(),
                weights.len()
            )));
        }
        let version = version_of(&inputs, &weights)?;
        Ok(WinModel {
            inputs,
            mean,
            scale,
            weights,
            meta,
            version,
        })
    }

    /// Identifiant du modèle (`wp-xxxxxxxx`).
    #[must_use]
    pub fn version(&self) -> &str {
        &self.version
    }

    fn z(&self, state: &State) -> Vec<f64> {
        expand(state, &self.inputs)
            .into_iter()
            .zip(self.mean.iter().zip(&self.scale))
            .map(|(v, (m, s))| (v - m) / s)
            .collect()
    }

    /// Logit de la probabilité que l'équipe bleue gagne.
    #[must_use]
    pub fn logit(&self, state: &State) -> f64 {
        let z = self.z(state);
        let bias = self.weights.last().copied().unwrap_or(0.0);
        py_sum(self.weights.iter().zip(&z).map(|(w, v)| w * v)) + bias
    }

    /// Probabilité que l'équipe bleue gagne, dans ]0, 1[.
    #[must_use]
    pub fn predict(&self, state: &State) -> f64 {
        sigmoid(self.logit(state))
    }

    /// Contribution de chaque variable d'entrée (dans l'ordre de `inputs`) au changement de logit
    /// de `a` vers `b`, produit direct et produit avec le temps réunis ; leur somme vaut
    /// `logit(b) - logit(a)`.
    #[must_use]
    pub fn logit_parts(&self, a: &State, b: &State) -> Vec<(&str, f64)> {
        let d = self.inputs.len();
        let (ta, tb) = (a.time_min / TIME_SCALE_MIN, b.time_min / TIME_SCALE_MIN);
        self.inputs
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let (va, vb) = (a.get(name).unwrap_or(0.0), b.get(name).unwrap_or(0.0));
                let part = self.weights[i] / self.scale[i] * (vb - va)
                    + self.weights[d + i] / self.scale[d + i] * (vb * tb - va * ta);
                (name.as_str(), part)
            })
            .collect()
    }

    /// JSON du modèle, au même format que le Python (`inputs`, `mean`, `scale`, `weights`, `meta`).
    ///
    /// # Errors
    ///
    /// Valeur non finie (non représentable en JSON).
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&Stored {
            inputs: self.inputs.clone(),
            mean: self.mean.clone(),
            scale: self.scale.clone(),
            weights: self.weights.clone(),
            meta: self.meta.clone(),
        })
    }

    /// Relit un modèle depuis son JSON.
    ///
    /// # Errors
    ///
    /// JSON illisible ou modèle incohérent ([`WinModel::new`]).
    pub fn from_json(text: &str) -> Result<Self, WinModelError> {
        let stored: Stored = serde_json::from_str(text)?;
        Self::new(
            stored.inputs,
            stored.mean,
            stored.scale,
            stored.weights,
            stored.meta,
        )
    }
}

/// `wp-` + 8 premiers hex du SHA-256 du JSON des entrées et des poids.
fn version_of(inputs: &[String], weights: &[f64]) -> Result<String, serde_json::Error> {
    let digest = Sha256::digest(serde_json::to_string(&(inputs, weights))?.as_bytes());
    Ok(format!(
        "wp-{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::winprob::state::FEATURES;

    #[test]
    fn inputs_are_features_without_time_and_cs() {
        let expected: Vec<&str> = FEATURES
            .iter()
            .copied()
            .filter(|n| !["time_min", "cs"].contains(n))
            .collect();
        assert_eq!(expected, INPUTS);
        assert_eq!(MODEL_INPUTS[..12], INPUTS);
    }
}
