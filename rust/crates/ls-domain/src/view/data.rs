//! L'écran Données (`donnees_view` de `src/client/donnees.py`, plus `tier` et `tiers` de la route
//! `/donnees`) : les clés du dictionnaire du Python sont les noms des champs. Même type pour la réponse de
//! `data_status` et la charge de l'événement `scrape`.

use serde::{Deserialize, Serialize};

/// Ce que l'écran Données affiche : l'état de la mise à jour, le bouton de lancement, le dernier
/// passage et l'ELO du prochain scrape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataView {
    /// Une mise à jour tourne.
    pub running: bool,
    /// « Actualiser » est permis.
    pub can_start: bool,
    /// Pourquoi il est grisé ; `None` s'il est permis.
    pub reason: Option<String>,
    /// L'étape en cours, en toutes lettres.
    pub step: String,
    /// Une barre par poste du plan.
    pub lanes: Vec<DataLane>,
    /// Durée écoulée (« 12 min ») ; `None` avant tout run.
    pub elapsed: Option<String>,
    /// Temps restant estimé (« ≈ 9 min restantes ») ; `None` tant que l'estimation n'est pas fiable.
    pub eta: Option<String>,
    /// Issue du dernier run de la session ; `None` pendant un run ou avant le premier.
    pub outcome: Option<DataOutcome>,
    /// Dernier passage réussi, lu en base.
    pub last: DataLast,
    /// ELO du prochain scrape (clé de `tiers`).
    pub tier: String,
    /// ELO proposés : valeur, libellé.
    pub tiers: Vec<(String, String)>,
}

/// La progression d'un poste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataLane {
    /// Libellé du poste.
    pub label: String,
    /// Pages lues.
    pub done: usize,
    /// Pages du plan.
    pub total: usize,
    /// Pages en échec.
    pub failed: usize,
    /// Champions en cours de lecture, triés, séparés par une virgule.
    pub current: String,
}

/// L'issue d'un run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataOutcome {
    /// `ok`, `partial` ou `failed` (classe `donnees-<kind>`).
    pub kind: String,
    /// Le texte affiché.
    pub text: String,
}

/// Le dernier passage réussi : date, statut, volumes et postes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataLast {
    /// « 12 déc. (il y a 3 j) », ou « Jamais ».
    pub when: String,
    /// `OK`, `Partiel`, `Échec` ou `Inconnu`.
    pub status: String,
    /// Matchups en base, groupés par milliers.
    pub matchups: String,
    /// Synergies en base, groupées par milliers.
    pub synergies: String,
    /// Une ligne par poste scrapé.
    pub lanes: Vec<DataLastLane>,
}

/// Le bilan d'un poste au dernier passage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataLastLane {
    /// Libellé du poste.
    pub label: String,
    /// « 37/38 en 4 min, 1 échec ».
    pub text: String,
}
