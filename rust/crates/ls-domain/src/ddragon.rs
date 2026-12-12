//! Images de Data Dragon : les sortes acceptées, la forme de leurs noms et leurs chemins.
//!
//! Partagé par l'application (qui sert le cache, `assets.py`) et les écrans (qui bâtissent l'adresse
//! d'une image) : le front ne désigne jamais une adresse libre, seulement un couple (sorte, nom).

/// Sorte d'image (`_KINDS` de `assets.py`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Portrait d'un champion (`Ahri.png`).
    Champion,
    /// Sort d'invocateur (`SummonerFlash.png`).
    Spell,
    /// Objet (`3157.png`).
    Item,
    /// Icône de profil (`4567.png`).
    ProfileIcon,
    /// Rune ou arbre (`perk-images/Styles/Domination/Electrocute/Electrocute.png`).
    Perk,
    /// Écran de chargement d'un skin (`Ahri_0.jpg`).
    Loading,
    /// Illustration d'un skin (`Ahri_0.jpg`).
    Splash,
}

impl Kind {
    /// Toutes les sortes.
    pub const ALL: [Self; 7] = [
        Self::Champion,
        Self::Spell,
        Self::Item,
        Self::ProfileIcon,
        Self::Perk,
        Self::Loading,
        Self::Splash,
    ];

    /// Nom de la sorte dans l'adresse (`/champion/Ahri.png`).
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Champion => "champion",
            Self::Spell => "spell",
            Self::Item => "item",
            Self::ProfileIcon => "profileicon",
            Self::Perk => "perk",
            Self::Loading => "loading",
            Self::Splash => "splash",
        }
    }

    /// La sorte nommée `slug`, si elle existe.
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.slug() == slug)
    }

    /// L'adresse de l'image dépend de la version de Data Dragon.
    #[must_use]
    pub const fn versioned(self) -> bool {
        matches!(
            self,
            Self::Champion | Self::Spell | Self::Item | Self::ProfileIcon
        )
    }

    /// `name` a la forme que la sorte accepte. Aucun point hors de l'extension, aucun `..`, aucune
    /// barre oblique hors des runes : un nom accepté ne sort jamais de son dossier.
    #[must_use]
    pub fn accepts(self, name: &str) -> bool {
        match self {
            Self::Champion => name.strip_suffix(".png").is_some_and(segment),
            Self::Spell => name
                .strip_suffix(".png")
                .and_then(|stem| stem.strip_prefix("Summoner"))
                .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(alnum)),
            Self::Item | Self::ProfileIcon => name.strip_suffix(".png").is_some_and(digits),
            Self::Perk => name
                .strip_suffix(".png")
                .is_some_and(|stem| stem.split('/').all(segment)),
            Self::Loading | Self::Splash => name
                .strip_suffix(".jpg")
                .and_then(|stem| stem.split_once('_'))
                .is_some_and(|(champion, skin)| {
                    !champion.is_empty() && champion.bytes().all(alnum) && digits(skin)
                }),
        }
    }

    /// Chemin de l'image sous `cdn/` : `version` n'est lu que par les sortes versionnées.
    #[must_use]
    pub fn cdn_path(self, version: &str, name: &str) -> String {
        match self {
            Self::Champion | Self::Spell | Self::Item | Self::ProfileIcon => {
                format!("{version}/img/{}/{name}", self.slug())
            }
            Self::Perk => format!("img/{name}"),
            Self::Loading => format!("img/champion/loading/{name}"),
            Self::Splash => format!("img/champion/splash/{name}"),
        }
    }
}

/// Chemin demandé à l'application pour une image : `/<sorte>/<nom>`.
#[must_use]
pub fn asset_path(kind: Kind, name: &str) -> String {
    format!("/{}/{name}", kind.slug())
}

/// L'inverse de [`asset_path`] : `None` si la sorte est inconnue ou le nom refusé.
#[must_use]
pub fn parse_asset_path(path: &str) -> Option<(Kind, &str)> {
    let (slug, name) = path.strip_prefix('/')?.split_once('/')?;
    let kind = Kind::from_slug(slug)?;
    kind.accepts(name).then_some((kind, name))
}

/// Une version de Data Dragon : des nombres séparés par des points (`16.24.1`).
#[must_use]
pub fn is_version(text: &str) -> bool {
    let mut parts = text.split('.');
    parts.next().is_some_and(digits) && parts.clone().next().is_some() && parts.all(digits)
}

/// Type du contenu d'une image.
#[must_use]
pub fn media_type(name: &str) -> &'static str {
    // Les noms acceptés sont en minuscules : `accepts` a déjà tranché.
    if name.strip_suffix(".jpg").is_some() {
        "image/jpeg"
    } else {
        "image/png"
    }
}

fn alnum(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Un segment de chemin : lettres, chiffres, `_` et `-`, jamais vide.
fn segment(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| alnum(byte) || byte == b'_' || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_noms_valides_de_chaque_sorte_sont_acceptes() {
        for (kind, name) in [
            (Kind::Champion, "Ahri.png"),
            (Kind::Champion, "Nunu_Willump-2.png"),
            (Kind::Spell, "SummonerFlash.png"),
            (Kind::Item, "3157.png"),
            (Kind::ProfileIcon, "4567.png"),
            (
                Kind::Perk,
                "perk-images/Styles/Domination/Electrocute/Electrocute.png",
            ),
            (Kind::Perk, "Rune.png"),
            (Kind::Loading, "Ahri_0.jpg"),
            (Kind::Splash, "MonkeyKing_12.jpg"),
        ] {
            assert!(kind.accepts(name), "{kind:?} {name}");
        }
    }

    #[test]
    fn un_nom_qui_sort_du_dossier_ou_de_la_forme_est_refuse() {
        for (kind, name) in [
            (Kind::Champion, "../Ahri.png"),
            (Kind::Champion, "..png"),
            (Kind::Champion, "Ahri.gif"),
            (Kind::Champion, "Ahri"),
            (Kind::Champion, "sous/Ahri.png"),
            (Kind::Champion, "Ahri.png.png"),
            (Kind::Champion, "A%2e.png"),
            (Kind::Champion, "A\\hri.png"),
            (Kind::Spell, "Flash.png"),
            (Kind::Spell, "Summoner.png"),
            (Kind::Item, "abc.png"),
            (Kind::Item, ".png"),
            (Kind::Perk, "../secret.png"),
            (Kind::Perk, "a/../b.png"),
            (Kind::Perk, "/abs.png"),
            (Kind::Perk, "a//b.png"),
            (Kind::Perk, "a/b.jpg"),
            (Kind::Loading, "Ahri_0.png"),
            (Kind::Loading, "Ahri.jpg"),
            (Kind::Loading, "Ah_ri_0.jpg"),
            (Kind::Splash, "Ahri_x.jpg"),
        ] {
            assert!(!kind.accepts(name), "{kind:?} {name}");
        }
    }

    #[test]
    fn le_chemin_d_une_image_fait_l_aller_retour() {
        for (kind, name) in [
            (Kind::Champion, "Ahri.png"),
            (Kind::Perk, "perk-images/Styles/Rune.png"),
            (Kind::Splash, "Ahri_0.jpg"),
        ] {
            let path = asset_path(kind, name);
            assert_eq!(parse_asset_path(&path), Some((kind, name)));
        }
        for path in [
            "",
            "/",
            "/champion",
            "/champion/",
            "champion/Ahri.png",
            "/inconnue/Ahri.png",
            "/champion/../Ahri.png",
            "/champion/Ahri.png/..",
        ] {
            assert_eq!(parse_asset_path(path), None, "{path}");
        }
    }

    #[test]
    fn les_chemins_du_cdn() {
        assert_eq!(
            Kind::Champion.cdn_path("16.24.1", "Ahri.png"),
            "16.24.1/img/champion/Ahri.png"
        );
        assert_eq!(Kind::Perk.cdn_path("x", "a/b.png"), "img/a/b.png");
        assert_eq!(
            Kind::Splash.cdn_path("x", "Ahri_0.jpg"),
            "img/champion/splash/Ahri_0.jpg"
        );
        assert!(Kind::Item.versioned() && !Kind::Loading.versioned());
        assert_eq!(media_type("Ahri_0.jpg"), "image/jpeg");
        assert_eq!(media_type("Ahri.png"), "image/png");
    }

    #[test]
    fn une_version_est_des_nombres_separes_par_des_points() {
        assert!(is_version("16.24.1") && is_version("14.1"));
        for text in ["", "16", "16.", ".1", "16..1", "16.a", "../1", "16.24.1 "] {
            assert!(!is_version(text), "{text:?}");
        }
        assert!(is_version(crate::config::client::DEMO_DDRAGON_VERSION));
    }
}
