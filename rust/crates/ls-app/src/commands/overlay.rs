//! L'overlay de win chance, ouvert depuis l'écran « En partie » (le Python le lance à part, sans bouton).

use ls_domain::view::Refusal;
use tauri::{AppHandle, Manager as _};

use crate::overlay;

/// Ce que fait la bascule.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Open,
    Close,
}

/// L'overlay n'existe que sous Windows : ailleurs, les clics ne le traversent pas.
fn available() -> bool {
    cfg!(windows)
}

/// La décision de la bascule : refus si l'overlay n'est pas disponible, sinon fermer l'overlay ouvert ou
/// ouvrir celui qui ne l'est pas.
fn step(available: bool, open: bool) -> Result<Step, Refusal> {
    match (available, open) {
        (false, _) => Err(Refusal::new(
            "L'overlay n'est disponible que sous Windows.".to_owned(),
        )),
        (true, true) => Ok(Step::Close),
        (true, false) => Ok(Step::Open),
    }
}

/// L'overlay est-il disponible sur ce système ?
#[tauri::command]
pub(crate) fn overlay_available() -> bool {
    available()
}

/// Ouvre l'overlay, ou le ferme s'il est ouvert. `async` : créer une fenêtre dans une commande
/// synchrone bloque `WebView2`.
#[tauri::command]
pub(crate) async fn overlay_toggle(app: AppHandle) -> Result<(), Refusal> {
    let open = app.get_webview_window(overlay::LABEL).is_some();
    match step(available(), open)? {
        Step::Open => overlay::open(&app),
        Step::Close => overlay::close(&app),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_bascule_ouvre_ferme_ou_refuse_selon_la_disponibilite() {
        assert_eq!(step(true, false).ok(), Some(Step::Open));
        assert_eq!(step(true, true).ok(), Some(Step::Close));
        for open in [false, true] {
            let refusal = step(false, open).err();
            assert!(
                refusal.is_some_and(|r| r.message.contains("Windows")),
                "{open}"
            );
        }
    }

    #[test]
    fn la_disponibilite_suit_le_systeme() {
        assert_eq!(available(), cfg!(windows));
        assert_eq!(overlay_available(), available());
    }
}
