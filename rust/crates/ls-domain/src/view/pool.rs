//! L'écran Pool (`pools_view` de `src/client/pools.py`, `tree_view` de `pool_tree.py`) : les clés des
//! dictionnaires du Python sont les noms des champs.

use serde::{Deserialize, Serialize};

/// Ce que l'écran Pool affiche : la liste des pools, le pool ouvert et le pool résolu de chaque poste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolView {
    /// Le refus ou la confirmation de la dernière édition.
    pub notice: Option<String>,
    /// Le pool par défaut, s'il existe encore.
    pub active: Option<String>,
    /// Le pool résolu pour chaque poste, dans l'ordre de l'écran.
    pub roles: Vec<PoolRole>,
    /// Le pool ouvert ; `None` sans aucun pool.
    pub selected: Option<PoolDetail>,
    /// Les pools : ceux de l'utilisateur d'abord, puis ceux du système, par nom.
    pub pools: Vec<PoolItem>,
}

/// Le pool résolu pour un poste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolRole {
    /// Le poste (`top`, `middle`…).
    pub lane: String,
    /// Son libellé (`Mid`, `ADC`).
    pub label: String,
    /// Le pool résolu ; `None` si aucun ne couvre le poste.
    pub pool: Option<String>,
    /// D'où il vient : `poste`, `défaut` ou `système`.
    pub source: String,
}

/// Le pool ouvert et sa grille de champions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolDetail {
    /// Son nom.
    pub name: String,
    /// Sa description, vide sans.
    pub description: String,
    /// Le pool est à l'utilisateur : modifiable.
    pub editable: bool,
    /// C'est le pool par défaut.
    pub active: bool,
    /// Le nombre de champions du pool.
    pub size: usize,
    /// Tous les champions connus, dans l'ordre alphabétique, avec leur appartenance au pool.
    pub champions: Vec<PoolChampion>,
    /// Les postes où il est désigné.
    pub roles_on: Vec<String>,
}

/// Un champion de la grille.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolChampion {
    /// Son nom.
    pub name: String,
    /// Il est dans le pool.
    pub on: bool,
}

/// Une ligne de la liste « Mes pools ».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolItem {
    /// Son nom.
    pub name: String,
    /// Le nombre de champions.
    pub size: usize,
    /// Pool du système.
    pub system: bool,
    /// Pool par défaut.
    pub active: bool,
    /// C'est le pool ouvert.
    pub open: bool,
    /// Les libellés des postes qui le désignent.
    pub roles: Vec<String>,
}

/// L'arbre de décision d'un pool (`partials/pool_tree.html`) : l'arbre, ou la raison de son absence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolTreeView {
    /// L'arbre ; `None` s'il manque.
    pub t: Option<TreePayload>,
    /// Pourquoi il manque.
    pub message: Option<String>,
}

/// L'arbre prêt à dessiner (`tree_payload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreePayload {
    /// Vis-à-vis inconnu : tout le pool, dans l'ordre du blind.
    pub blind: Vec<TreeBlind>,
    /// Une ligne par adversaire assez joué.
    pub rows: Vec<TreeRow>,
}

/// Un champion et son portrait ; `img` est vide si Data Dragon ne le connaît pas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Portrait {
    /// Son nom.
    pub name: String,
    /// L'adresse de son portrait.
    pub img: Option<String>,
}

/// Une ligne de l'ordre de blind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreeBlind {
    /// Son nom.
    pub name: String,
    /// L'adresse de son portrait.
    pub img: Option<String>,
    /// Sa valeur, en points (« +0,42 »).
    pub value: String,
}

/// Une ligne du tableau : le vis-à-vis, le choix du pool et son premier repli.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreeRow {
    /// L'adversaire.
    pub enemy: Portrait,
    /// Sa popularité (« 4,2 % »).
    pub popularity: String,
    /// Le meilleur champion du pool contre lui.
    pub choice: Portrait,
    /// Sa valeur.
    pub value: String,
    /// Le deuxième meilleur ; `None` si le pool n'a qu'un champion.
    pub fallback: Option<Portrait>,
    /// La valeur du repli.
    pub fallback_value: Option<String>,
}
