//! La place de chaque joueur autour du grand cercle de la draft (thème Cercle, SPEC-70 §4.6).

use ls_domain::config::client::ROLE_LABELS;

/// Place de chaque joueur d'un camp, 0 (top) à 4 (support), d'après son poste affiché.
pub(crate) fn slots(roles: &[&str]) -> Vec<usize> {
    let mut taken = [false; ROLE_LABELS.len()];
    // D'abord les postes connus et libres, dans l'ordre reçu.
    let known: Vec<Option<usize>> = roles
        .iter()
        .map(|role| {
            let place = ROLE_LABELS.iter().position(|(_, label)| label == role)?;
            (!std::mem::replace(&mut taken[place], true)).then_some(place)
        })
        .collect();
    let mut free = (0..taken.len()).filter(|&place| !taken[place]);
    // Puis les autres, de haut en bas ; un camp n'a pas plus de joueurs que de places.
    known
        .into_iter()
        .map(|place| place.or_else(|| free.next()).unwrap_or_default())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::slots;

    #[test]
    fn cinq_postes_connus_prennent_leur_place() {
        assert_eq!(
            slots(&["Support", "Top", "Bot", "Jungle", "Mid"]),
            [4, 0, 3, 1, 2]
        );
    }

    #[test]
    fn mon_poste_me_revient_quel_qu_il_soit() {
        for (role, place) in [
            ("Top", 0),
            ("Jungle", 1),
            ("Mid", 2),
            ("Bot", 3),
            ("Support", 4),
        ] {
            assert_eq!(slots(&[role])[0], place);
        }
    }

    #[test]
    fn un_poste_inconnu_prend_la_premiere_place_libre() {
        assert_eq!(slots(&["Top", "—", "Support"]), [0, 1, 4]);
    }

    #[test]
    fn un_poste_pris_deux_fois_reste_au_premier() {
        assert_eq!(slots(&["Jungle", "Jungle", "Top"]), [1, 2, 0]);
    }

    #[test]
    fn des_postes_tous_inconnus_remplissent_dans_l_ordre() {
        assert_eq!(slots(&["—"; 5]), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn moins_de_cinq_joueurs_gardent_des_places_distinctes() {
        assert_eq!(slots(&["—", "Top"]), [1, 0]);
        assert!(slots(&[]).is_empty());
    }
}
