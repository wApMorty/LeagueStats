//! Une fonction typée par commande de l'application : les écrans n'appellent que ce module.

use ls_domain::ddragon::parse_asset_path;
use ls_domain::view::{AxesView, ClientStatus, HomeView, Refusal};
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

/// L'accueil du coaching.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible.
pub async fn home() -> Result<HomeView, Refusal> {
    Current::invoke("home", &()).await
}

/// Fixe un axe de travail (`origin` : `player` par défaut ; `reference` : `norm` par défaut) ; rend les
/// places d'axe à jour.
///
/// # Errors
///
/// [`Refusal`] si l'axe est invalide ou n'a pas pu être écrit.
pub async fn goal_set(
    metric: &str,
    role: &str,
    origin: Option<&str>,
    reference: Option<&str>,
) -> Result<AxesView, Refusal> {
    let args = json!({ "metric": metric, "role": role, "origin": origin, "reference": reference });
    Current::invoke("goal_set", &args).await
}

/// Clôt un axe actif ; rend les places d'axe à jour.
///
/// # Errors
///
/// [`Refusal`] si l'axe est inconnu ou déjà clos.
pub async fn goal_drop(goal_id: i64) -> Result<AxesView, Refusal> {
    Current::invoke("goal_drop", &json!({ "goalId": goal_id })).await
}

/// Adresse d'une image désignée par une vue (`/assets/champion/Ahri.png`, comme le client Python) ;
/// une adresse que l'application ne sert pas reste telle quelle.
#[must_use]
pub fn image_url(path: &str) -> String {
    path.strip_prefix("/assets")
        .and_then(parse_asset_path)
        .map_or_else(|| path.to_owned(), |(kind, name)| asset_url(kind, name))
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
    fn une_adresse_que_l_application_ne_sert_pas_reste_telle_quelle() {
        // Le cas servi appelle `window`, absent de l'hôte : il est vu aux captures.
        for path in [
            "/assets/champion/../x.png",
            "/assets/inconnue/x.png",
            "https://ailleurs/x.png",
        ] {
            assert_eq!(image_url(path), path);
        }
    }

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
