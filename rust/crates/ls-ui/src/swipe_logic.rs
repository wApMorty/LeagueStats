//! Règles du glisser de la carte d'échange, sans DOM (`pool_swipe.js`, SPEC-49 tâche 244) : glisser la carte
//! au pointeur, ou les flèches gauche et droite. À droite, « prendre » ; à gauche, « passer ».
//!
//! Un échange parti verrouille l'automate : la réponse de l'application remplace le panneau, donc la carte
//! et son automate (une réponse refusée remet ainsi la carte en place, avec la note du refus). Le glisser
//! au-delà de `drag_px` envoie, en deçà la carte revient. Les écouteurs et l'animation de sortie sont dans `screens/meta/aside.rs`.

/// Le côté d'un échange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    /// À droite : prendre.
    Take,
    /// À gauche : passer.
    Pass,
}

/// Ce que fait le pointeur relâché.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Release {
    /// Ce n'est pas notre glisser.
    Ignore,
    /// Trop court, ou rien à envoyer : la carte revient à sa place.
    Back,
    /// La carte part de ce côté.
    Send(Side),
}

/// Ce que fait une touche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Key {
    /// La touche est consommée : le navigateur ne la traite pas.
    pub(crate) prevent: bool,
    /// La carte part de ce côté.
    pub(crate) send: Option<Side>,
}

/// Les modificateurs et le contexte d'une touche.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Mods {
    /// Touche maintenue.
    pub(crate) repeat: bool,
    /// Alt, Ctrl ou Méta enfoncé.
    pub(crate) modified: bool,
    /// Le focus est dans un champ de saisie.
    pub(crate) in_field: bool,
}

/// Un glisser en cours : le pointeur, son point de départ, le chemin fait.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Drag {
    id: i32,
    start_x: f64,
    dx: f64,
}

/// L'automate du glisser.
#[derive(Debug, Clone, Default)]
pub(crate) struct Swiper {
    drag: Option<Drag>,
    busy: bool,
}

impl Swiper {
    /// Le pointeur `id` s'appuie sur la carte en `x` ; vrai si le glisser commence. Seul le bouton principal
    /// du pointeur principal compte, et pas pendant un échange.
    pub(crate) fn down(&mut self, id: i32, primary: bool, button: i16, x: f64) -> bool {
        if !primary || button != 0 || self.busy {
            return false;
        }
        self.drag = Some(Drag {
            id,
            start_x: x,
            dx: 0.0,
        });
        true
    }

    /// Le pointeur `id` bouge en `x` : le chemin fait, que la carte suit ; `None` si ce n'est pas notre
    /// glisser.
    pub(crate) fn moved(&mut self, id: i32, x: f64) -> Option<f64> {
        let drag = self.drag.as_mut().filter(|drag| drag.id == id)?;
        drag.dx = x - drag.start_x;
        Some(drag.dx)
    }

    /// Le pointeur `id` est relâché, ou annulé. `drag_px` : le glisser minimal ; `has_card` : la carte a ses
    /// boutons (sans eux, rien ne part).
    pub(crate) fn up(&mut self, id: i32, drag_px: f64, has_card: bool) -> Release {
        let Some(drag) = self.drag.filter(|drag| drag.id == id) else {
            return Release::Ignore;
        };
        self.drag = None;
        if drag.dx.abs() < drag_px {
            return Release::Back;
        }
        match self.start(
            has_card,
            if drag.dx > 0.0 {
                Side::Take
            } else {
                Side::Pass
            },
        ) {
            Some(side) => Release::Send(side),
            None => Release::Back,
        }
    }

    /// Une touche. Les flèches gauche et droite font partir la carte ; ignorées dans un champ, avec un
    /// modificateur, maintenues, pendant un échange ou un glisser.
    pub(crate) fn key(&mut self, name: &str, mods: Mods, has_card: bool) -> Key {
        let side = match name {
            "ArrowRight" => Side::Take,
            "ArrowLeft" => Side::Pass,
            _ => return Key::default(),
        };
        if mods.repeat || mods.modified || self.busy || self.drag.is_some() || mods.in_field {
            return Key::default();
        }
        if !has_card {
            return Key::default();
        }
        Key {
            prevent: true,
            send: self.start(true, side),
        }
    }

    /// Un échange part : l'automate se verrouille. Faux sans carte ou déjà verrouillé.
    fn start(&mut self, has_card: bool, side: Side) -> Option<Side> {
        if !has_card || self.busy {
            return None;
        }
        self.busy = true;
        Some(side)
    }

    /// Un échange est en cours.
    #[cfg(test)]
    pub(crate) fn busy(&self) -> bool {
        self.busy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRAG: f64 = 80.0;

    #[test]
    fn un_glisser_assez_long_envoie_du_cote_du_geste() {
        let mut swiper = Swiper::default();
        assert!(swiper.down(1, true, 0, 100.0));
        assert_eq!(swiper.moved(1, 190.0), Some(90.0));
        assert_eq!(swiper.up(1, DRAG, true), Release::Send(Side::Take));
        assert!(swiper.busy());

        let mut swiper = Swiper::default();
        swiper.down(2, true, 0, 300.0);
        swiper.moved(2, 220.0);
        assert_eq!(swiper.up(2, DRAG, true), Release::Send(Side::Pass));
    }

    #[test]
    fn un_glisser_trop_court_ou_sans_carte_remet_la_carte_en_place() {
        let mut swiper = Swiper::default();
        swiper.down(1, true, 0, 100.0);
        swiper.moved(1, 179.0);
        assert_eq!(swiper.up(1, DRAG, true), Release::Back);
        assert!(!swiper.busy());
        // Un glisser relâché sans carte : rien ne part.
        swiper.down(1, true, 0, 100.0);
        swiper.moved(1, 300.0);
        assert_eq!(swiper.up(1, DRAG, false), Release::Back);
        assert!(!swiper.busy());
    }

    #[test]
    fn seul_le_pointeur_principal_au_bouton_principal_glisse() {
        let mut swiper = Swiper::default();
        assert!(!swiper.down(1, false, 0, 0.0));
        assert!(!swiper.down(1, true, 2, 0.0));
        assert_eq!(swiper.moved(1, 50.0), None);
        assert_eq!(swiper.up(1, DRAG, true), Release::Ignore);
        swiper.down(1, true, 0, 0.0);
        // Un autre pointeur ne touche pas au glisser.
        assert_eq!(swiper.moved(2, 500.0), None);
        assert_eq!(swiper.up(2, DRAG, true), Release::Ignore);
        assert_eq!(swiper.moved(1, 10.0), Some(10.0));
    }

    #[test]
    fn les_fleches_envoient_la_carte_et_le_verrou_tient_jusqu_au_remplacement_de_la_carte() {
        let mut swiper = Swiper::default();
        let key = swiper.key("ArrowRight", Mods::default(), true);
        assert_eq!(
            key,
            Key {
                prevent: true,
                send: Some(Side::Take)
            }
        );
        // Verrouillé : ni flèche, ni glisser.
        assert_eq!(
            swiper.key("ArrowLeft", Mods::default(), true),
            Key::default()
        );
        assert!(!swiper.down(1, true, 0, 0.0));
        // La réponse remplace la carte, donc l'automate : un neuf.
        let mut swiper = Swiper::default();
        let key = swiper.key("ArrowLeft", Mods::default(), true);
        assert_eq!(key.send, Some(Side::Pass));
    }

    #[test]
    fn les_fleches_sont_ignorees_dans_un_champ_avec_modificateur_ou_sans_carte() {
        let mut swiper = Swiper::default();
        let field = Mods {
            in_field: true,
            ..Mods::default()
        };
        let modified = Mods {
            modified: true,
            ..Mods::default()
        };
        let held = Mods {
            repeat: true,
            ..Mods::default()
        };
        for mods in [field, modified, held] {
            assert_eq!(swiper.key("ArrowRight", mods, true), Key::default());
        }
        assert_eq!(
            swiper.key("ArrowRight", Mods::default(), false),
            Key::default()
        );
        assert_eq!(swiper.key("Enter", Mods::default(), true), Key::default());
        assert!(!swiper.busy());
        // Pendant un glisser, les flèches attendent.
        swiper.down(1, true, 0, 0.0);
        assert_eq!(
            swiper.key("ArrowRight", Mods::default(), true),
            Key::default()
        );
    }
}
