//! Navigation latérale (`partials/nav.html`, `NAV` de `src/client/app.py`), choix du thème et réglage
//! Motion.
//!
//! Les écrans de la phase 6b pas encore portés gardent leur entrée visible mais grisée, sans `href`.

use leptos::prelude::*;
use leptos_router::hooks::use_location;
use ls_domain::config::client::{MOTION_MODES, THEMES};

use crate::shell::{MotionMode, ThemeMode};
use crate::{api, transition};

/// Entrée de la navigation ; sans `href`, l'écran n'existe pas encore (entrée grisée).
pub(crate) struct NavItem {
    pub(crate) key: &'static str,
    pub(crate) label: &'static str,
    /// Décorative : toujours accompagnée du libellé.
    pub(crate) rune: &'static str,
    pub(crate) href: Option<&'static str>,
}

/// Groupe d'entrées sous un titre.
pub(crate) struct NavGroup {
    pub(crate) label: &'static str,
    /// Teinte du titre et des runes du groupe.
    pub(crate) hue: u32,
    pub(crate) items: &'static [NavItem],
}

const fn item(
    key: &'static str,
    label: &'static str,
    rune: &'static str,
    href: Option<&'static str>,
) -> NavItem {
    NavItem {
        key,
        label,
        rune,
        href,
    }
}

/// La navigation : mêmes groupes, entrées et runes que le client Python. Seuls les écrans déjà
/// portés ont leur lien.
pub(crate) const NAV: [NavGroup; 3] = [
    NavGroup {
        label: "Coaching",
        hue: 165,
        items: &[
            item("accueil", "Accueil", "ᚨ", Some("/")),
            item("rang", "Rang", "ᚱ", Some("/rang")),
            item("progression", "Progression", "ᛏ", Some("/progression")),
            item("parties", "Parties", "ᛗ", Some("/parties")),
            item("calibration", "Calibration", "ᛉ", Some("/calibration")),
            item("meta", "Méta du poste", "ᛒ", Some("/meta")),
            item("donnees", "Données", "ᛚ", Some("/donnees")),
        ],
    },
    NavGroup {
        label: "Partie",
        hue: 55,
        items: &[
            item("draft", "Draft", "ᛟ", Some("/draft")),
            item("pool", "Pool", "ᚠ", Some("/pool")),
            item("plans", "Plans de jeu", "ᛈ", Some("/plans")),
            item("strategies", "Stratégies", "ᚾ", Some("/strategies")),
            item("en-partie", "En partie", "ᛊ", Some("/en-partie")),
            item("postgame", "Post-game", "ᛞ", Some("/postgame")),
        ],
    },
    NavGroup {
        label: "Client",
        hue: 245,
        items: &[
            item("profil", "Profil", "ᛒ", Some("/profil")),
            item("historique", "Historique", "ᛁ", Some("/historique")),
            item("collection", "Collection", "ᚲ", Some("/collection")),
            item("lobby", "Lobby", "ᚹ", Some("/lobby")),
            item("social", "Social", "ᛜ", Some("/social")),
        ],
    },
];

/// L'entrée active pour `path` : la première dont le chemin est celui de la page ou son préfixe.
pub(crate) fn active_key(path: &str) -> Option<&'static str> {
    NAV.iter()
        .flat_map(|group| group.items)
        .find(|item| {
            item.href
                .is_some_and(|href| path == href || (href != "/" && path.starts_with(href)))
        })
        .map(|item| item.key)
}

/// La draft occupe tout l'écran : la navigation revient à sa sortie.
pub(crate) fn visible(path: &str) -> bool {
    path != "/draft"
}

/// Une entrée : lien avec la transition, ou libellé grisé.
fn entry(item: &'static NavItem, active: Memo<Option<&'static str>>) -> impl IntoView {
    let body = view! {
        <span class="rune" aria-hidden="true">{item.rune}</span>
        <span>{item.label}</span>
    };
    match item.href {
        Some(href) => view! {
            <a
                class="nav-item"
                href=href
                aria-current=move || (active.get() == Some(item.key)).then_some("page")
                on:click=transition::on_click(href.to_owned())
            >
                {body}
            </a>
        }
        .into_any(),
        None => view! {
            <span class="nav-item" aria-disabled="true" title="Pas encore disponible">
                {body}
            </span>
        }
        .into_any(),
    }
}

/// La navigation, ses groupes, le choix du thème et le réglage Motion.
#[component]
pub fn Nav() -> impl IntoView {
    let location = use_location();
    let active = Memo::new(move |_| active_key(&location.pathname.get()));
    let motion = expect_context::<MotionMode>().0;
    let theme = expect_context::<ThemeMode>().0;
    let themes = THEMES
        .iter()
        .map(|(name, label)| {
            view! {
                <button
                    type="button"
                    data-theme-name=*name
                    aria-pressed=move || (theme.get() == *name).to_string()
                    on:click=move |_| theme.set((*name).to_owned())
                >
                    {*label}
                </button>
            }
        })
        .collect_view();
    let groups = NAV
        .iter()
        .map(|group| {
            let items = group
                .items
                .iter()
                .map(|item| entry(item, active))
                .collect_view();
            view! {
                <div class="nav-group" style=format!("--h: {}", group.hue)>
                    <div class="nav-title">{group.label}</div>
                    {items}
                </div>
            }
        })
        .collect_view();
    let modes = MOTION_MODES
        .iter()
        .map(|(mode, label)| {
            view! {
                <button
                    type="button"
                    data-mode=*mode
                    aria-pressed=move || (motion.get() == *mode).to_string()
                    on:click=move |_| {
                        motion.set((*mode).to_owned());
                        leptos::task::spawn_local(async move {
                            if let Err(refusal) = api::set_motion(mode).await {
                                leptos::logging::error!("{}", refusal.message);
                            }
                        });
                    }
                >
                    {*label}
                </button>
            }
        })
        .collect_view();
    view! {
        <nav class="nav" aria-label="Sections">
            {groups}
            <div class="nav-foot">
                <div class="seg" role="group" aria-label="Thème">
                    {themes}
                </div>
                <span>"Motion"</span>
                <div class="seg" role="group" aria-label="Motion">
                    {modes}
                </div>
            </div>
        </nav>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_entree_active_suit_la_route() {
        for (path, key) in [
            ("/", Some("accueil")),
            ("/draft", Some("draft")),
            ("/en-partie", Some("en-partie")),
            ("/en-partie/stage", Some("en-partie")),
            ("/donnees", Some("donnees")),
            ("/pool", Some("pool")),
            ("/meta", Some("meta")),
            ("/plans", Some("plans")),
            ("/strategies", Some("strategies")),
            ("/parties", Some("parties")),
            ("/parties/8072516393", Some("parties")),
            ("/postgame", Some("postgame")),
            ("/rang", Some("rang")),
            ("/progression", Some("progression")),
            ("/calibration", Some("calibration")),
            ("/profil", Some("profil")),
            ("/historique", Some("historique")),
            ("/historique/8004684141", Some("historique")),
            ("/collection", Some("collection")),
            ("/lobby", Some("lobby")),
            ("/_motion", None),
            ("/social", Some("social")),
            ("/inconnue", None),
            ("", None),
        ] {
            assert_eq!(active_key(path), key, "{path}");
        }
    }

    #[test]
    fn seuls_les_ecrans_portes_ont_un_lien() {
        let linked: Vec<_> = NAV
            .iter()
            .flat_map(|group| group.items)
            .filter_map(|item| item.href)
            .collect();
        assert_eq!(
            linked,
            [
                "/",
                "/rang",
                "/progression",
                "/parties",
                "/calibration",
                "/meta",
                "/donnees",
                "/draft",
                "/pool",
                "/plans",
                "/strategies",
                "/en-partie",
                "/postgame",
                "/profil",
                "/historique",
                "/collection",
                "/lobby",
                "/social"
            ]
        );
        let total: usize = NAV.iter().map(|group| group.items.len()).sum();
        assert_eq!(
            total, 18,
            "les 18 entrées du client Python restent visibles"
        );
    }

    #[test]
    fn la_navigation_se_cache_sur_la_draft_seule() {
        assert!(!visible("/draft"));
        assert!(visible("/") && visible("/en-partie"));
    }
}
