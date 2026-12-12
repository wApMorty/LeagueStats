//! Données figées de `demo/`, une par scène : `{"commands": {nom: réponse}, "events": {nom: charge}}`.
//!
//! La scène vient de l'adresse (`?scene=draft-pick`). Une commande sans réponse dans la scène est
//! refusée, comme dans l'application.

use ls_domain::view::Refusal;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::unreadable;

/// Scènes disponibles ; la première est celle d'une adresse sans scène.
pub(crate) const SCENES: &[(&str, &str)] = &[("accueil", include_str!("../../demo/accueil.json"))];

/// La charge `name` de la section `section` (`commands` ou `events`) de la scène.
pub(crate) fn read<T: DeserializeOwned>(
    scene: &str,
    section: &str,
    name: &str,
) -> Result<T, Refusal> {
    let (_, json) = SCENES
        .iter()
        .find(|(known, _)| *known == scene)
        .ok_or_else(|| Refusal::new(format!("Scène inconnue : {scene}")))?;
    let scene: Value = serde_json::from_str(json).map_err(|error| unreadable(scene, &error))?;
    let value = scene[section]
        .get(name)
        .ok_or_else(|| Refusal::new(format!("« {name} » absent de la démo")))?;
    serde_json::from_value(value.clone()).map_err(|error| unreadable(name, &error))
}

#[cfg(feature = "demo")]
mod source {
    use ls_domain::view::Refusal;
    use serde::Serialize;
    use serde::de::DeserializeOwned;

    use super::{SCENES, read};
    use crate::backend::Backend;

    /// Les données de `demo/`.
    pub struct DemoBackend;

    /// La scène demandée par l'adresse de la page.
    fn scene() -> String {
        let search = web_sys::window().and_then(|window| window.location().search().ok());
        search
            .as_deref()
            .and_then(|query| {
                query
                    .split(['?', '&'])
                    .find_map(|p| p.strip_prefix("scene="))
            })
            .unwrap_or(SCENES[0].0)
            .to_owned()
    }

    impl Backend for DemoBackend {
        async fn invoke<T: DeserializeOwned>(
            cmd: &str,
            _args: &impl Serialize,
        ) -> Result<T, Refusal> {
            read(&scene(), "commands", cmd)
        }

        fn listen<T: DeserializeOwned + 'static>(event: &str, on: impl Fn(T) + 'static) {
            if let Ok(payload) = read(&scene(), "events", event) {
                on(payload);
            }
        }
    }
}

#[cfg(feature = "demo")]
pub use source::DemoBackend;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_domain::view::ClientStatus;

    use super::*;

    #[test]
    fn une_commande_connue_repond_une_inconnue_est_refusee() {
        for (scene, _) in SCENES {
            let status: ClientStatus = read(scene, "commands", "client_status").unwrap();
            assert!(!status.label.is_empty(), "{scene}");
        }
        let refused = read::<ClientStatus>("accueil", "commands", "absente").unwrap_err();
        assert!(refused.message.contains("absente"));
        let refused = read::<ClientStatus>("ailleurs", "commands", "client_status").unwrap_err();
        assert!(refused.message.contains("ailleurs"));
    }

    #[test]
    fn la_coquille_trouve_toutes_ses_commandes_et_son_evenement_dans_chaque_scene() {
        // Les commandes de `api.rs` que la coquille appelle, et l'événement qu'elle écoute.
        const SHELL: [&str; 8] = [
            "client_status",
            "get_motion",
            "set_motion",
            "minimize",
            "toggle_maximize",
            "close",
            "start_dragging",
            "start_resize_dragging",
        ];
        for (scene, _) in SCENES {
            for command in SHELL {
                read::<Value>(scene, "commands", command).unwrap();
            }
            read::<ClientStatus>(scene, "events", "phase").unwrap();
        }
    }

    #[test]
    fn une_forme_inattendue_est_un_refus() {
        let refused = read::<Vec<i64>>("accueil", "commands", "client_status").unwrap_err();
        assert!(refused.message.starts_with("Réponse illisible"));
    }
}
