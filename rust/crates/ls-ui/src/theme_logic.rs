//! Le thème de la page, sans navigateur (SPEC-70).

use ls_domain::config::client::{THEME_DEFAULT, THEMES};

/// Couleurs que les graphiques reçoivent de l'application (parité gelée : elles ne changent pas à la
/// source), et le jeton qui les remplace à l'affichage.
const CHART_TOKENS: [(&str, &str); 5] = [
    ("0.8 0.1 165", "--good"),
    ("0.74 0.11 55", "--copper"),
    ("0.82 0.15 165", "--chart-up"),
    ("0.72 0.21 345", "--rose"),
    ("0.88 0.16 130", "--chart-end"),
];

/// Un `SVG` de l'application aux couleurs du thème ; hors de la table, rien ne change.
pub(crate) fn themed(svg: &str) -> String {
    CHART_TOKENS
        .iter()
        .fold(svg.to_owned(), |svg, (literal, token)| {
            svg.replace(&format!("oklch({literal})"), &format!("var({token})"))
                .replace(
                    &format!("oklch({literal} / "),
                    &format!("oklch(from var({token}) l c h / "),
                )
        })
}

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
    fn chaque_couleur_de_la_table_devient_son_jeton() {
        for (literal, token) in CHART_TOKENS {
            assert_eq!(
                themed(&format!("stroke:oklch({literal});")),
                format!("stroke:var({token});")
            );
            assert_eq!(
                themed(&format!("fill:oklch({literal} / 0.12)")),
                format!("fill:oklch(from var({token}) l c h / 0.12)")
            );
        }
        let other = "fill:oklch(0.76 0.18 45);stroke:oklch(0.8 0.15 165)";
        assert_eq!(themed(other), other);
    }

    #[test]
    fn le_graphique_d_une_partie_ne_garde_aucune_couleur_de_la_table() {
        let scene = include_str!("../demo/partie.json");
        let themed = themed(scene);
        assert!(scene.contains("oklch(0.74 0.11 55 / "));
        for (literal, _) in CHART_TOKENS {
            assert!(!themed.contains(&format!("oklch({literal}")), "{literal}");
        }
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
