//! La file d'attente de la barre de titre et la partie trouvée (`file_state` de `src/client/lobby.py`,
//! `state` de `src/client/found.py`) : les clés des dictionnaires du Python sont les noms des champs.

use serde::{Deserialize, Serialize};

/// Ce que la barre de titre affiche de la file : lancer, la recherche en cours, ou rien. Une forme
/// inattendue du lobby donne l'état vide (`QueueState::default()`), jamais une erreur.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "les clés de `file_state` du Python"
)]
pub struct QueueState {
    /// Phase du client (`Lobby`, `Matchmaking`…) ; `None` client fermé.
    pub phase: Option<String>,
    /// Un lobby existe.
    pub in_lobby: bool,
    /// Le chef du groupe peut lancer la recherche.
    pub can_start: bool,
    /// Une recherche est en cours.
    pub searching: bool,
    /// Temps passé en file, en secondes.
    #[serde(default)]
    pub elapsed: f64,
    /// Estimation du client, en secondes ; 0 sans estimation.
    #[serde(default)]
    pub estimated: f64,
    /// Nom de la file du lobby.
    #[serde(default)]
    pub queue: Option<String>,
    /// L'auto-accept du Live Coach est actif.
    #[serde(default)]
    pub auto_accept: bool,
}

/// Le ready-check du client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadyCheck {
    /// `InProgress`, `Invalid`…
    pub state: Option<String>,
    /// Ma réponse : `None`, `Accepted`, `Declined`.
    pub response: Option<String>,
}

/// Phase du client et, pendant la partie trouvée, ce qu'il reste pour répondre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FoundState {
    /// Phase du client ; `None` client fermé.
    pub phase: Option<String>,
    /// Le ready-check, lu seulement en `ReadyCheck`.
    pub ready_check: Option<ReadyCheck>,
    /// Secondes restantes pour répondre.
    pub remaining: f64,
    /// Secondes laissées en tout.
    pub total: f64,
    /// Une fois acceptée, la partie trouvée reste au plus ce délai à l'écran (secondes).
    pub hold_max: f64,
    /// Attente du chargement de la draft sous la partie trouvée (secondes).
    pub enter_wait: f64,
    /// L'auto-accept du Live Coach est actif.
    pub auto_accept: bool,
}
