//! Fenêtre principale, sans cadre du système : la page dessine la barre de titre.

use std::sync::Mutex;

use ls_domain::config::client::{WINDOW_BACKGROUND, WINDOW_MIN_SIZE, WINDOW_SIZE, WINDOW_TITLE};
use tauri::window::Color;
use tauri::{App, WebviewUrl, WebviewWindowBuilder};

/// Nom interne de la fenêtre principale.
pub(crate) const MAIN: &str = "main";

/// Ouvre la fenêtre principale.
pub(crate) fn open_main(app: &App) -> tauri::Result<()> {
    let (red, green, blue) = WINDOW_BACKGROUND;
    WebviewWindowBuilder::new(app, MAIN, WebviewUrl::default())
        .title(WINDOW_TITLE)
        .inner_size(WINDOW_SIZE.0, WINDOW_SIZE.1)
        .min_inner_size(WINDOW_MIN_SIZE.0, WINDOW_MIN_SIZE.1)
        .decorations(false)
        .background_color(Color(red, green, blue, 0xff))
        .build()?;
    Ok(())
}

/// Rectangle d'écran en pixels physiques : ceux de Tauri, sans arrondi d'échelle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rect {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// Taille que la fenêtre avait avant « Agrandir », si elle est agrandie.
#[derive(Debug, Default)]
pub(crate) struct Placement(pub(crate) Mutex<Option<Rect>>);

/// « Agrandir » : remplit la zone utile de l'écran (`maximize()` recouvrirait la barre des tâches) ;
/// rappelé, revient à la taille d'avant. Rend ce qu'il faut garder et le rectangle à appliquer.
pub(crate) fn toggle(saved: Option<Rect>, window: Rect, work: Rect) -> (Option<Rect>, Rect) {
    match saved {
        Some(before) => (None, before),
        None => (Some(window), work),
    }
}

/// Le bord ou le coin tenu, sous le nom de `ResizeDirection` de Tauri, que l'on ne peut pas nommer
/// sans dépendre de `tauri-runtime` : `start_resize_dragging` en infère le type.
pub(crate) fn direction_name(edge: &str) -> Option<&'static str> {
    Some(match edge {
        "n" => "North",
        "s" => "South",
        "e" => "East",
        "w" => "West",
        "ne" => "NorthEast",
        "nw" => "NorthWest",
        "se" => "SouthEast",
        "sw" => "SouthWest",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Rect = Rect {
        x: 200,
        y: 100,
        width: 1280,
        height: 800,
    };
    const WORK: Rect = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1040,
    };

    #[test]
    fn agrandir_remplit_la_zone_utile_puis_rend_la_taille_d_avant() {
        let (saved, target) = toggle(None, WINDOW, WORK);
        assert_eq!((saved, target), (Some(WINDOW), WORK));
        let moved = Rect { x: 5, ..WORK };
        let (saved, target) = toggle(saved, moved, WORK);
        assert_eq!((saved, target), (None, WINDOW));
        // Et ainsi de suite : le cycle recommence avec la taille du moment.
        assert_eq!(toggle(saved, WINDOW, WORK), (Some(WINDOW), WORK));
    }

    #[test]
    fn les_huit_bords_ont_une_direction_et_le_reste_est_refuse() {
        for edge in ["n", "s", "e", "w", "ne", "nw", "se", "sw"] {
            assert!(direction_name(edge).is_some(), "{edge}");
        }
        for edge in ["", "N", "x", "../", "nn"] {
            assert_eq!(direction_name(edge), None, "{edge}");
        }
    }
}
