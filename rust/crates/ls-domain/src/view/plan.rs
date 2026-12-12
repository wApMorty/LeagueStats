//! Le plan de jeu compact sous la page de runes (`plan_view` de `src/client/game_plans.py`) : les clés du
//! dictionnaire du Python sont les noms des champs.

use serde::{Deserialize, Serialize};

/// Une rubrique de la fiche.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rubric {
    /// `prio_1`, `wave_plan`, `threats`…
    pub key: String,
    /// Son libellé.
    pub label: String,
    /// Le texte ; `None` si vide.
    pub text: Option<String>,
    /// Elle vient de la fiche du champion.
    pub inherited: bool,
}

/// Un indice mesuré, en texte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexLine {
    /// Son libellé.
    pub label: String,
    /// « +4,2 pour toi ».
    pub value: String,
    /// L'échantillon.
    pub sample: String,
}

/// Une valeur d'écart à une minute.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GapCell {
    /// La minute.
    pub minute: u32,
    /// « −116 ± 71 ».
    pub text: String,
}

/// Une ligne d'écarts : or, CS ou XP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GapRow {
    /// Libellé de la métrique.
    pub label: String,
    /// Ses valeurs par minute.
    pub cells: Vec<GapCell>,
}

/// Le bloc « One-tricks ».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DuelView {
    /// Titre.
    pub title: String,
    /// Victoires, or à 15 min, combats.
    pub summary: String,
    /// Les écarts.
    pub gaps: Vec<GapRow>,
    /// Solo kills.
    pub solo: String,
    /// Une ligne par tranche de durée jouée.
    pub durations: Vec<String>,
}

/// Une fiche et ses indices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanView {
    /// Mon champion ; `None` sans fiche ni identifiant.
    pub champion: Option<String>,
    /// L'adversaire.
    pub opponent: Option<String>,
    /// Le poste de la fiche.
    pub role: Option<String>,
    /// Les rubriques, dans l'ordre de la fiche ; vides sans fiche.
    pub rubrics: Vec<Rubric>,
    /// Les indices mesurés.
    pub indices: Vec<IndexLine>,
    /// Le duel des one-tricks.
    pub duel: Option<DuelView>,
}
