//! Ce que la boucle publie.

use ls_draft::final_analysis::FinalAnalysis;
use ls_draft::snapshot::DraftSnapshot;

use crate::ingame::InGame;
use crate::phase::PhaseInfo;
use crate::post_game::PostGameEvent;
use crate::scout::ScoutReport;

/// Un événement du Live Coach (les sujets du bus du Python), diffusé à tous les abonnés.
#[derive(Debug, Clone)]
pub enum Event {
    /// La phase du client a changé.
    Phase(PhaseInfo),
    /// Écran de draft ; `None` : la draft est quittée, il se vide.
    Draft(Option<Box<DraftSnapshot>>),
    /// Analyse de fin de draft, republiée quand les postes sont vérifiés en partie ; `None` : partie
    /// suivante.
    Final(Option<Box<FinalAnalysis>>),
    /// Un conseil appliqué dans le client : champion survolé.
    Recommendation {
        /// Nom du champion.
        champion: String,
        /// `"pick"` ou `"ban"`.
        action: &'static str,
        /// Pourquoi maintenant.
        reason: String,
    },
    /// Après-partie : issue, capture, bilan.
    PostGame(PostGameEvent),
    /// Forme des dix joueurs ; `None` : partie suivante.
    Scout(Option<ScoutReport>),
    /// Partie en cours.
    InGame(Box<InGame>),
    /// Alerte à montrer à l'utilisateur.
    Alert(String),
}
