//! L'écran Stratégies (`strategies_view` de `src/client/strategies.py`) : les clés du dictionnaire du
//! Python sont les noms des champs.

use serde::{Deserialize, Serialize};

/// Ce que l'écran Stratégies affiche : la liste, la stratégie ouverte et ses poids.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StrategiesView {
    /// Le refus ou la confirmation de la dernière action.
    pub notice: Option<String>,
    /// L'aide sous le titre de la stratégie.
    pub help: String,
    /// Les bornes du formulaire.
    pub limits: StrategyLimits,
    /// Le nombre de stratégies, système comprises.
    pub count: usize,
    /// Le nom de la stratégie active.
    pub active: String,
    /// La stratégie ouverte.
    pub selected: StrategyOpen,
    /// Les stratégies : celles du système, puis les perso.
    pub strategies: Vec<StrategyItem>,
}

/// Les bornes du formulaire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StrategyLimits {
    /// Poids maximal d'un terme.
    pub weight_max: f64,
    /// Pas des curseurs.
    pub weight_step: f64,
    /// Longueur maximale d'un nom.
    pub name_max: usize,
    /// Nombre maximal de stratégies.
    pub max_count: usize,
}

/// La stratégie ouverte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "les clés du dictionnaire du Python"
)]
#[serde(deny_unknown_fields)]
pub struct StrategyOpen {
    /// Son nom.
    pub name: String,
    /// Stratégie du système.
    pub system: bool,
    /// Elle se modifie et se supprime (stratégie perso).
    pub editable: bool,
    /// C'est la stratégie active.
    pub active: bool,
    /// Elle anticipe le vis-à-vis.
    pub search: bool,
    /// Elle classe par l'arbre du pool.
    pub tree: bool,
    /// `Arbre`, `Anticipation` ou `Immédiat`.
    pub mode: String,
    /// Ses cinq poids, dans l'ordre de l'écran.
    pub weights: Vec<StrategyWeight>,
}

/// Le poids d'un terme.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StrategyWeight {
    /// `force`, `duel`, `other`, `synergy` ou `mastery`.
    pub key: String,
    /// Son libellé.
    pub label: String,
    /// Sa valeur.
    pub value: f64,
    /// Sa valeur à deux décimales, à la française.
    pub text: String,
}

/// Une ligne de la liste « Mes stratégies ».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StrategyItem {
    /// Son nom.
    pub name: String,
    /// Stratégie du système.
    pub system: bool,
    /// C'est la stratégie active.
    pub active: bool,
    /// C'est la stratégie ouverte.
    pub open: bool,
    /// `Arbre`, `Anticipation` ou `Immédiat`.
    pub mode: String,
}
