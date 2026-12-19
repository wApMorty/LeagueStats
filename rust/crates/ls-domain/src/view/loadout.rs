//! La colonne loadout de la draft : arbres de runes, page prévue, pages au choix, résultat d'un envoi
//! (`runes_payload`, `plan`, `pages`, `send` de `src/client/draft_loadout.py`). Les champs portent les
//! clés des dictionnaires du Python.

use serde::{Deserialize, Serialize};

/// Une rune, ou un fragment : identifiant, nom et icône (chemin Data Dragon sous `perk-images/`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rune {
    /// Identifiant Riot.
    pub id: i64,
    /// Nom affiché.
    pub name: String,
    /// Icône.
    pub icon: String,
}

/// Un arbre de runes : couleur, icône et rangées (rangée 0 = runes majeures).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuneStyle {
    /// Identifiant Riot de l'arbre.
    pub id: i64,
    /// Nom affiché.
    pub name: String,
    /// Icône.
    pub icon: String,
    /// Couleur `OKLCH` de l'arbre.
    pub color: String,
    /// Les rangées de l'arbre.
    pub slots: Vec<Vec<Rune>>,
}

/// Une rangée de fragments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShardRow {
    /// « Offensif », « Flexible » ou « Défensif ».
    pub title: String,
    /// Les trois fragments au choix.
    pub options: Vec<Rune>,
}

/// Un sort d'invocateur du mode classique.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpellOption {
    /// Identifiant Riot.
    pub id: i64,
    /// Clé Data Dragon de l'image (`SummonerFlash`).
    pub key: String,
    /// Nom affiché.
    pub name: String,
}

/// Ce que la page de runes dessine : arbres, fragments, sorts (`/draft/runes`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunesPayload {
    /// Les arbres ; vides si Data Dragon n'est pas lisible.
    pub styles: Vec<RuneStyle>,
    /// Les trois rangées de fragments.
    pub shards: Vec<ShardRow>,
    /// Les neuf sorts.
    pub spells: Vec<SpellOption>,
}

/// Une page de runes rangée : une rune par rangée, deux runes au secondaire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunePage {
    /// Arbre principal.
    pub primary: i64,
    /// Arbre secondaire.
    pub sub: i64,
    /// Rune majeure.
    pub keystone: i64,
    /// Les trois runes de l'arbre principal.
    pub rows: Vec<i64>,
    /// Les deux runes de l'arbre secondaire.
    pub subs: Vec<i64>,
    /// Les trois fragments.
    pub shards: Vec<i64>,
}

/// Un bloc d'objets montré (départ, core, bottes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemBlock {
    /// Titre, sans le pourcentage.
    pub title: String,
    /// Les objets.
    pub ids: Vec<i64>,
}

/// La page prévue pour un champion : celle d'`OneTricks` ou de `LoLalytics`, ou celle déjà écrite dans le
/// client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanReady {
    /// Toujours vrai.
    pub available: bool,
    /// `client`, `onetricks` ou `lolalytics`.
    pub source: String,
    /// Le site d'une page déjà dans le client (`onetricks` ou `lolalytics`), s'il est connu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// Le champion.
    pub champion_id: u32,
    /// Parties derrière la page.
    pub games: i64,
    /// L'adversaire de lane si la page est celle du duel.
    pub opponent: Option<String>,
    /// La page de runes.
    pub page: RunePage,
    /// Les deux sorts.
    pub spells: Vec<i64>,
    /// Les blocs d'objets.
    pub items: Vec<ItemBlock>,
}

/// Une vue que le client ne peut pas donner, avec la raison.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unavailable {
    /// Toujours faux.
    pub available: bool,
    /// Pourquoi.
    pub reason: String,
}

impl Unavailable {
    /// Une vue indisponible, pour `reason`.
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            available: false,
            reason: reason.into(),
        }
    }
}

/// `/draft/loadout` : la page prévue, ou pourquoi il n'y en a pas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LoadoutPlan {
    /// La page.
    Ready(Box<PlanReady>),
    /// Pas de page.
    Unavailable(Unavailable),
}

/// Une page `OneTricks` au choix, avec ses parts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageChoice {
    /// La page.
    pub page: RunePage,
    /// Sa part des parties du champion ; `None` si elle n'est pas publiée.
    pub share: Option<f64>,
    /// Ses parties.
    pub games: Option<i64>,
    /// Sa part des parties du duel.
    pub duel_share: Option<f64>,
    /// Ses parties au duel.
    pub duel_games: Option<i64>,
}

/// Les pages `OneTricks` au choix pour un champion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PagesReady {
    /// Toujours vrai.
    pub available: bool,
    /// Le champion.
    pub champion_id: u32,
    /// Parties de la page du champion.
    pub games: i64,
    /// L'adversaire du duel.
    pub opponent: Option<String>,
    /// Parties du duel.
    pub duel_games: Option<i64>,
    /// Les fragments de la page n° 1.
    pub shards: Vec<i64>,
    /// Les pages.
    pub pages: Vec<PageChoice>,
}

/// `/draft/loadout/pages` : les pages au choix, ou pourquoi il n'y en a pas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LoadoutPages {
    /// Les pages.
    Ready(Box<PagesReady>),
    /// Pas de page.
    Unavailable(Unavailable),
}

/// Ce que le client a écrit d'un envoi : la raison de l'échec de chaque partie, `None` si écrite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendOutcome {
    /// Page de runes.
    pub runes: Option<String>,
    /// Sorts d'invocateur.
    pub sorts: Option<String>,
}
