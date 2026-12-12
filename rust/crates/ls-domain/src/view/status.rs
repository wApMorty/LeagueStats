//! Refus d'une commande, et état du client `LoL`.

use serde::{Deserialize, Serialize};

/// Commande refusée : rien n'a été écrit, le message s'affiche tel quel (le 409 du client Python).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refusal {
    /// Pourquoi, en une phrase.
    pub message: String,
}

impl Refusal {
    /// Refus motivé par `message`.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// Pastilles de la barre de titre : phase de jeu et client `LoL`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientStatus {
    /// Famille de phase (`idle`, `queue`, `draft`, `game`, `post`, `closed`, `error`, `unknown`).
    pub kind: String,
    /// Son libellé.
    pub label: String,
    /// Le client `LoL` répond.
    pub open: bool,
}
