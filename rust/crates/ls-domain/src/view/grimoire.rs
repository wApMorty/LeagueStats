//! Vue du grimoire des champions (`grimoire_view` de `src/client/draft_grimoire.py`) : les clés des
//! dictionnaires du Python sont les noms des champs.

use serde::{Deserialize, Serialize};

use super::draft::Empty;

/// L'overlay de pick et de ban manuel : vide hors champ select, sinon ses tuiles et ses libellés.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum GrimoireView {
    /// Pas de champ select en cours.
    Empty(Empty),
    /// Le grimoire.
    Full(Box<Grimoire>),
}

/// Le grimoire d'un champ select.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grimoire {
    /// Toujours faux.
    pub empty: bool,
    /// `ban` ou `pick`.
    pub mode: String,
    /// Surtitre.
    pub kicker: String,
    /// `bannir` ou `verrouiller`.
    pub verb: String,
    /// « Pool X uniquement ».
    pub pool_label: String,
    /// Puces de rôle.
    pub chips: Vec<Chip>,
    /// Puce active à l'ouverture : mon poste, sinon `all`.
    pub default_role: String,
    /// Tuiles, triées : conseillés, pool, puis ordre alphabétique.
    pub tiles: Vec<Tile>,
    /// La première tuile disponible.
    pub first: Option<Tile>,
}

/// Une puce de rôle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chip {
    /// `all`, `top`, `jungle`…
    pub key: String,
    /// Libellé.
    pub label: String,
    /// Teinte `OKLCH`.
    pub hue: u32,
}

/// Un champion du grimoire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tile {
    /// Identifiant Riot.
    pub id: u32,
    /// Nom affiché.
    pub name: String,
    /// Portrait.
    pub img: Option<String>,
    /// Texte de la recherche : noms sans accents, en minuscules.
    pub search: String,
    /// Postes joués, séparés par des espaces.
    pub roles: String,
    /// Dans mon pool.
    pub pool: bool,
    /// 0 conseillé, 1 pool, 2 autre.
    pub rank: u8,
    /// Pourquoi indisponible (« banni », « allié »…), vide si libre.
    pub gone: String,
    /// Conseillé.
    pub marked: bool,
    /// Texte sous le nom.
    pub meta: String,
    /// `gone`, `ban`, `win` ou `pool`.
    pub tone: String,
    /// Détail de la barre basse.
    pub info: String,
    /// Infobulle.
    pub tip: String,
}
