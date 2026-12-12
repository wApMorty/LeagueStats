//! Ordres de l'interface à la boucle de draft (`draft/commands.py`, partie que le client dépose).

use ls_domain::{ChampionId, Role};

/// Un ordre de l'interface, déposé par [`crate::Shared::command`] et appliqué au prochain tour de
/// draft. Un ordre resté en attente à l'ouverture d'une autre draft est oublié : il parlait de la
/// précédente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Corrige le poste d'un champion, jusqu'à la fin de la draft ; sans effet s'il n'y est pas.
    Role {
        /// Champion corrigé.
        champion: ChampionId,
        /// Son vrai poste.
        lane: Role,
    },
    /// La page de runes est choisie à la main (vrai) : elle prime sur l'import du lock-in ; ou rendue à
    /// l'import (faux), qui la refait au même tour.
    ManualLoadout(bool),
    /// Stratégie, pool ou réglage changé en base : le contexte de la draft est relu.
    Reload,
}
