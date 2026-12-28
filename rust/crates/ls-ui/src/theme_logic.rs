//! Le thème de la page, sans navigateur (SPEC-70).

use ls_domain::config::client::{THEME_DEFAULT, THEMES};

/// Un nom de [`THEMES`], ou le thème par défaut.
pub(crate) fn known(name: &str) -> &'static str {
    THEMES
        .iter()
        .find(|(key, _)| *key == name)
        .map_or(THEME_DEFAULT, |&(key, _)| key)
}

#[cfg(test)]
mod tests {
    use ls_domain::config::client::THEME_KEY;

    use super::*;

    #[test]
    fn un_theme_connu_est_garde_les_autres_rendent_le_defaut() {
        assert_eq!(known("cercle"), "cercle");
        assert_eq!(known("alchimie"), "alchimie");
        assert_eq!(known("sombre"), THEME_DEFAULT);
        assert_eq!(known(""), THEME_DEFAULT);
    }

    #[test]
    fn la_page_porte_le_defaut() {
        let page = include_str!("../index.html");
        assert!(page.contains(&format!(r#"data-theme="{THEME_DEFAULT}""#)));
    }

    #[test]
    fn le_script_de_demarrage_nomme_les_themes_et_la_cle() {
        let script = include_str!("../assets/static/theme.js");
        assert!(script.contains(&format!("getItem('{THEME_KEY}')")));
        for (theme, _) in THEMES {
            assert!(script.contains(&format!("theme === '{theme}'")), "{theme}");
        }
    }
}
