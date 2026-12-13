//! L'écran Plans de jeu (`page_view` et `_card` de `src/client/game_plans.py`) : une carte par fiche, par
//! champion du pool du poste.

use serde::{Deserialize, Serialize};

use super::PlanView;

/// Une fiche telle qu'elle se saisit : le champion, le poste, l'adversaire (0 pour la fiche du champion)
/// et les onze rubriques. Sert à la saisie envoyée et à la fiche enregistrée de chaque carte.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanSheet {
    /// Le champion.
    pub champion: i64,
    /// Le poste.
    pub role: String,
    /// L'adversaire de voie ; 0 pour la fiche du champion.
    pub opponent: i64,
    /// Identité et repères (fiche champion seulement).
    pub identity: Option<String>,
    /// Pics de puissance (fiche champion seulement).
    pub power_spikes: Option<String>,
    /// Prio niveau 1 : `moi`, `lui` ou `egal`.
    pub prio_1: Option<String>,
    /// Prio niveau 2.
    pub prio_2: Option<String>,
    /// Prio niveau 3.
    pub prio_3: Option<String>,
    /// Note de prio.
    pub prio_note: Option<String>,
    /// Plan de vagues.
    pub wave_plan: Option<String>,
    /// Note de vagues.
    pub wave_note: Option<String>,
    /// Menaces et fenêtres.
    pub threats: Option<String>,
    /// Mid game.
    pub mid_game: Option<String>,
    /// Source.
    pub source: Option<String>,
}

/// Une carte : la fiche à montrer, ses indices, et la fiche enregistrée pour le formulaire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanCard {
    /// La fiche enregistrée (ou vide) : valeurs du formulaire.
    pub own: PlanSheet,
    /// La fiche résolue avec l'héritage, et ses indices.
    pub v: PlanView,
    /// Le refus de la dernière saisie.
    pub notice: Option<String>,
}

/// Un poste du bandeau.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanLane {
    /// `top`, `middle`…
    pub key: String,
    /// `Top`, `Mid`, `ADC`…
    pub label: String,
    /// C'est le poste de l'écran.
    pub on: bool,
}

/// Un adversaire qu'on peut ajouter comme matchup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanAddable {
    /// Son identifiant.
    pub id: i64,
    /// Son nom.
    pub name: String,
}

/// Un champion du pool : sa fiche, ses fiches de matchup, les adversaires à ajouter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanChampion {
    /// Son identifiant.
    pub id: i64,
    /// Son nom.
    pub name: String,
    /// Sa fiche de champion.
    pub card: PlanCard,
    /// Ses fiches de matchup.
    pub matchups: Vec<PlanCard>,
    /// Les adversaires sans fiche, du plus joué au moins joué.
    pub addable: Vec<PlanAddable>,
}

/// Ce que l'écran Plans de jeu affiche.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlansView {
    /// Le poste.
    pub role: String,
    /// Les cinq postes.
    pub lanes: Vec<PlanLane>,
    /// Les champions du pool du poste.
    pub cards: Vec<PlanChampion>,
}
