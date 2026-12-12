//! Une fonction typée par commande de l'application : les écrans n'appellent que ce module.

use ls_domain::view::{ClientStatus, Refusal};
use serde_json::json;

use crate::backend::{Backend, Current};

/// Phase de jeu et état du client `LoL`.
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn client_status() -> Result<ClientStatus, Refusal> {
    Current::invoke("client_status", &()).await
}

/// Appelle `on` à chaque changement de phase du client, **une seule fois pour toute la page** : à
/// n'appeler que depuis la racine.
pub fn on_phase(on: impl Fn(ClientStatus) + 'static) {
    Current::listen("phase", on);
}

/// Le réglage Motion (`systeme`, `complet` ou `reduit`).
///
/// # Errors
///
/// [`Refusal`] si l'application ne répond pas.
pub async fn get_motion() -> Result<String, Refusal> {
    Current::invoke("get_motion", &()).await
}

/// Mémorise le réglage Motion.
///
/// # Errors
///
/// [`Refusal`] si le mode est inconnu ou n'a pas pu être enregistré.
pub async fn set_motion(mode: &str) -> Result<(), Refusal> {
    Current::invoke("set_motion", &json!({ "mode": mode })).await
}

/// Réduit la fenêtre.
///
/// # Errors
///
/// [`Refusal`] si la fenêtre refuse.
pub async fn minimize() -> Result<(), Refusal> {
    Current::invoke("minimize", &()).await
}

/// « Agrandir » : la zone utile de l'écran, puis la taille d'avant.
///
/// # Errors
///
/// [`Refusal`] si la fenêtre refuse.
pub async fn toggle_maximize() -> Result<(), Refusal> {
    Current::invoke("toggle_maximize", &()).await
}

/// Ferme la fenêtre.
///
/// # Errors
///
/// [`Refusal`] si la fenêtre refuse.
pub async fn close() -> Result<(), Refusal> {
    Current::invoke("close", &()).await
}

/// Déplacement natif de la fenêtre, à l'appui dans la barre de titre.
///
/// # Errors
///
/// [`Refusal`] si la fenêtre refuse.
pub async fn start_dragging() -> Result<(), Refusal> {
    Current::invoke("start_dragging", &()).await
}

/// Redimensionnement natif depuis un bord (`n`, `s`, `e`, `w`) ou un coin (`ne`, `nw`, `se`, `sw`).
///
/// # Errors
///
/// [`Refusal`] si le bord est inconnu ou la fenêtre refuse.
pub async fn start_resize_dragging(edge: &str) -> Result<(), Refusal> {
    Current::invoke("start_resize_dragging", &json!({ "edge": edge })).await
}

/// Adresse d'une image de Data Dragon, servie par le protocole `ddragon:` de l'application (cache
/// disque) ; en mode `demo`, celle du CDN.
#[cfg(not(feature = "demo"))]
#[must_use]
pub fn asset_url(kind: ls_domain::ddragon::Kind, name: &str) -> String {
    let origin = web_sys::window()
        .and_then(|window| window.location().origin().ok())
        .unwrap_or_default();
    format!(
        "{}{}",
        ddragon_origin(&origin),
        ls_domain::ddragon::asset_path(kind, name)
    )
}

/// Adresse d'une image de Data Dragon : en mode `demo`, celle du CDN.
#[cfg(feature = "demo")]
#[must_use]
pub fn asset_url(kind: ls_domain::ddragon::Kind, name: &str) -> String {
    format!(
        "{}/cdn/{}",
        ls_domain::config::DDRAGON_BASE_URL,
        kind.cdn_path(ls_domain::config::client::DEMO_DDRAGON_VERSION, name)
    )
}

/// Où Tauri sert le protocole `ddragon` : sous Windows, par `http://ddragon.localhost` (la page est
/// alors à `http://tauri.localhost`) ; ailleurs, par `ddragon://localhost`.
#[cfg_attr(
    feature = "demo",
    allow(dead_code, reason = "l'adresse du CDN remplace le protocole")
)]
fn ddragon_origin(page_origin: &str) -> &'static str {
    if page_origin.starts_with("http") {
        "http://ddragon.localhost"
    } else {
        "ddragon://localhost"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_protocole_suit_l_origine_de_la_page() {
        assert_eq!(
            ddragon_origin("http://tauri.localhost"),
            "http://ddragon.localhost"
        );
        assert_eq!(ddragon_origin("tauri://localhost"), "ddragon://localhost");
        assert_eq!(ddragon_origin(""), "ddragon://localhost");
    }
}
