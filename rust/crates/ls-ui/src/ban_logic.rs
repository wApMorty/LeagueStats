//! Règles de visée d'un ban, sans DOM (`ban_logic.js`, SPEC-24 tâche 97).
//!
//! Une cible n'existe que si elle a été cliquée ou déjà envoyée au client `LoL` (survol de ban) : le
//! conseil, lui, n'est qu'une suggestion affichée, jamais une présélection silencieuse.

use ls_domain::view::StageState;

/// L'état de la rangée de bans, tel que le lisent ces règles.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BanState<'a> {
    /// `ban` ou `pick`.
    pub(crate) kind: Option<&'a str>,
    /// Mon ban posé (0 : aucun).
    pub(crate) my_ban_id: u32,
    /// Mon ban survolé dans le client (0 : aucun).
    pub(crate) ban_hover_id: u32,
    /// Les bans conseillés, le meilleur d'abord.
    pub(crate) bans: &'a [Option<u32>],
}

impl<'a> From<&'a StageState> for BanState<'a> {
    fn from(state: &'a StageState) -> Self {
        Self {
            kind: state.kind.as_deref(),
            my_ban_id: state.my_ban_id,
            ban_hover_id: state.ban_hover_id,
            bans: &state.bans,
        }
    }
}

impl BanState<'_> {
    fn banning(self) -> bool {
        self.kind == Some("ban")
    }
}

/// Cible courante : mon ban posé, sinon la cible cliquée, sinon le survol déjà dans le client.
pub(crate) fn target(state: BanState<'_>, clicked: Option<u32>) -> Option<u32> {
    if !state.banning() {
        return None;
    }
    [state.my_ban_id, clicked.unwrap_or(0), state.ban_hover_id]
        .into_iter()
        .find(|id| *id != 0)
}

/// Le conseil à mettre en avant tant qu'aucune cible n'est choisie.
pub(crate) fn suggestion(state: BanState<'_>, clicked: Option<u32>) -> Option<u32> {
    if !state.banning() || target(state, clicked).is_some() {
        return None;
    }
    state.bans.first().copied().flatten().filter(|id| *id != 0)
}

/// Un clic sur `id` part dans le client `LoL` (survol de ban) sauf si c'est déjà la cible ou si mon ban
/// est posé.
pub(crate) fn should_send_hover(state: BanState<'_>, clicked: Option<u32>, id: u32) -> bool {
    state.banning() && state.my_ban_id == 0 && target(state, clicked) != Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BANS: [Option<u32>; 2] = [Some(122), Some(266)];

    fn state(my_ban_id: u32, ban_hover_id: u32) -> BanState<'static> {
        BanState {
            kind: Some("ban"),
            my_ban_id,
            ban_hover_id,
            bans: &BANS,
        }
    }

    #[test]
    fn aucune_cible_a_l_ouverture_le_conseil_n_est_qu_une_suggestion() {
        let open = state(0, 0);
        assert_eq!(target(open, None), None); // le bouton « Bannir » reste inactif
        assert_eq!(suggestion(open, None), Some(122));
    }

    #[test]
    fn un_clic_sur_la_premiere_carte_envoie_un_survol() {
        assert!(should_send_hover(state(0, 0), None, 122));
    }

    #[test]
    fn cliquer_la_cible_deja_envoyee_n_envoie_rien() {
        assert!(!should_send_hover(state(0, 122), None, 122));
        assert!(!should_send_hover(state(0, 0), Some(122), 122));
    }

    #[test]
    fn un_autre_clic_change_la_cible_et_l_envoie() {
        let hovered = state(0, 122);
        assert_eq!(target(hovered, Some(266)), Some(266));
        assert!(!should_send_hover(hovered, Some(266), 266)); // déjà la cible cliquée
        assert!(should_send_hover(hovered, None, 266));
    }

    #[test]
    fn ban_pose_ou_hors_phase_de_bans_rien_ne_part() {
        let posed = state(122, 0);
        assert_eq!(target(posed, None), Some(122));
        assert_eq!(suggestion(posed, None), None);
        assert!(!should_send_hover(posed, None, 266));
        let pick = BanState {
            kind: Some("pick"),
            ..state(0, 0)
        };
        assert_eq!((target(pick, None), suggestion(pick, None)), (None, None));
        assert!(!should_send_hover(pick, None, 122));
    }

    #[test]
    fn une_suggestion_sans_ban_conseille_n_existe_pas() {
        let none = BanState {
            bans: &[],
            ..state(0, 0)
        };
        assert_eq!(suggestion(none, None), None);
    }
}
