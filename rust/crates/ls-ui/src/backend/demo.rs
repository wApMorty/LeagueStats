//! Données figées de `demo/`, une par scène : `{"commands": {nom: réponse}, "events": {nom: charge}}`,
//! écrites par `python -m scripts.parity.demo_views --dump` (les vues du client Python).
//!
//! `demo/variantes.json` ajoute des scènes qui ne changent que quelques valeurs d'une autre (SPEC-70).
//!
//! La scène vient de l'adresse (`?scene=draft-pick`). Une commande sans réponse dans la scène est
//! refusée, comme dans l'application.

use ls_domain::view::Refusal;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::unreadable;

/// Scènes disponibles ; la première est celle d'une adresse sans scène.
pub(crate) const SCENES: &[(&str, &str)] = &[
    ("accueil", include_str!("../../demo/accueil.json")),
    ("file", include_str!("../../demo/file.json")),
    ("trouvee", include_str!("../../demo/trouvee.json")),
    ("draft-bans", include_str!("../../demo/draft-bans.json")),
    ("draft-pick", include_str!("../../demo/draft-pick.json")),
    ("draft-lock", include_str!("../../demo/draft-lock.json")),
    ("chargement", include_str!("../../demo/chargement.json")),
    ("en-partie", include_str!("../../demo/en-partie.json")),
    ("fin", include_str!("../../demo/fin.json")),
    ("overlay", include_str!("../../demo/overlay.json")),
    ("donnees", include_str!("../../demo/donnees.json")),
    (
        "donnees-en-cours",
        include_str!("../../demo/donnees-en-cours.json"),
    ),
    ("pool", include_str!("../../demo/pool.json")),
    ("meta", include_str!("../../demo/meta.json")),
    ("plans", include_str!("../../demo/plans.json")),
    ("strategies", include_str!("../../demo/strategies.json")),
    ("parties", include_str!("../../demo/parties.json")),
    ("partie", include_str!("../../demo/partie.json")),
    ("postgame", include_str!("../../demo/postgame.json")),
    ("rang", include_str!("../../demo/rang.json")),
    ("progression", include_str!("../../demo/progression.json")),
    ("calibrage", include_str!("../../demo/calibrage.json")),
    ("profil", include_str!("../../demo/profil.json")),
    ("historique", include_str!("../../demo/historique.json")),
    (
        "historique-partie",
        include_str!("../../demo/historique-partie.json"),
    ),
    ("collection", include_str!("../../demo/collection.json")),
    ("social", include_str!("../../demo/social.json")),
    ("lobby", include_str!("../../demo/lobby.json")),
    ("lobby-choix", include_str!("../../demo/lobby-choix.json")),
    ("banc-motion", include_str!("../../demo/banc-motion.json")),
];

/// Variantes : `{nom: {"base": scène, "set": {pointeur JSON: valeur}}}`.
const VARIANTS: &str = include_str!("../../demo/variantes.json");

/// La scène d'un fichier de [`SCENES`].
fn file(scene: &str) -> Result<Value, Refusal> {
    let (_, json) = SCENES
        .iter()
        .find(|(known, _)| *known == scene)
        .ok_or_else(|| Refusal::new(format!("Scène inconnue : {scene}")))?;
    serde_json::from_str(json).map_err(|error| unreadable(scene, &error))
}

/// Pose chaque valeur de `set` à son pointeur, qui doit exister dans la scène.
fn patch(scene: &mut Value, set: &Value) -> Result<(), Refusal> {
    for (pointer, value) in set.as_object().into_iter().flatten() {
        let target = scene
            .pointer_mut(pointer)
            .ok_or_else(|| Refusal::new(format!("Pointeur absent de la base : {pointer}")))?;
        target.clone_from(value);
    }
    Ok(())
}

/// La scène demandée : un fichier, sinon une variante.
fn load(scene: &str) -> Result<Value, Refusal> {
    let variants: Value =
        serde_json::from_str(VARIANTS).map_err(|error| unreadable("variantes", &error))?;
    let Some(variant) = variants.get(scene) else {
        return file(scene);
    };
    let mut value = file(variant["base"].as_str().unwrap_or_default())?;
    patch(&mut value, &variant["set"])?;
    Ok(value)
}

/// La charge `name` de la section `section` (`commands` ou `events`) de la scène.
pub(crate) fn read<T: DeserializeOwned>(
    scene: &str,
    section: &str,
    name: &str,
) -> Result<T, Refusal> {
    let scene = load(scene)?;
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
    use ls_domain::view::{
        AxesView, ClientStatus, FoundState, HomeView, IngameView, QueueState, StageView,
    };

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
    fn chaque_scene_se_lit_dans_les_types_de_ls_domain() {
        for (scene, _) in SCENES {
            let status: ClientStatus = read(scene, "events", "phase").unwrap();
            assert_eq!(
                status,
                read(scene, "commands", "client_status").unwrap(),
                "{scene}"
            );
            assert_eq!(
                read::<String>(scene, "commands", "get_motion").unwrap(),
                "reduit"
            );
        }
        let home: HomeView = read("accueil", "commands", "home").unwrap();
        assert!(home.axes.is_some() && !home.last.games.is_empty());
        for command in ["goal_set", "goal_drop"] {
            read::<AxesView>("accueil", "commands", command).unwrap();
        }
    }

    #[test]
    fn la_file_et_la_partie_trouvee_se_lisent_dans_les_types_de_ls_domain() {
        let queue: QueueState = read("file", "commands", "queue").unwrap();
        assert!(queue.searching && queue.in_lobby && queue.elapsed > 0.0);
        let found: FoundState = read("trouvee", "commands", "found").unwrap();
        assert_eq!(found.phase.as_deref(), Some("ReadyCheck"));
        assert!(found.ready_check.is_some() && found.remaining > 0.0);
        // Lancer, annuler et répondre sont refusés en démo : absents de la scène.
        for (scene, command) in [
            ("file", "queue_start"),
            ("file", "queue_cancel"),
            ("trouvee", "found_answer"),
        ] {
            let refused = read::<()>(scene, "commands", command).unwrap_err();
            assert!(refused.message.contains(command), "{command}");
        }
    }

    #[test]
    fn les_scenes_de_partie_se_lisent_dans_les_types_de_ls_domain() {
        for scene in ["chargement", "en-partie", "fin", "overlay"] {
            let view: IngameView = read(scene, "commands", "ingame").unwrap();
            assert!(matches!(view, IngameView::Live(_)), "{scene}");
        }
    }

    #[test]
    fn une_variante_remplace_ses_valeurs_et_garde_le_reste() {
        let base = load("draft-pick").unwrap();
        let jungle = load("draft-jungle").unwrap();
        let me = "/commands/draft_view/seals/me";
        assert_eq!(jungle.pointer(&format!("{me}/role")).unwrap(), "Jungle");
        assert_eq!(base.pointer(&format!("{me}/role")).unwrap(), "Top");
        assert_eq!(
            jungle.pointer(&format!("{me}/name")),
            base.pointer(&format!("{me}/name"))
        );
        assert_eq!(jungle["events"], base["events"]);
    }

    #[test]
    fn chaque_variante_se_lit_dans_les_types_de_ls_domain() {
        let variants: Value = serde_json::from_str(VARIANTS).unwrap();
        for name in variants.as_object().unwrap().keys() {
            assert!(file(name).is_err(), "{name} : nom déjà pris par un fichier");
            read::<ClientStatus>(name, "commands", "client_status").unwrap();
            read::<ClientStatus>(name, "events", "phase").unwrap();
            read::<StageView>(name, "commands", "draft_view").unwrap();
        }
    }

    #[test]
    fn un_pointeur_absent_de_la_base_est_un_refus() {
        let mut scene = load("draft-pick").unwrap();
        let set = serde_json::json!({"/commands/draft_view/seals/me/rôle": "Mid"});
        let refused = patch(&mut scene, &set).unwrap_err();
        assert!(refused.message.contains("rôle"), "{}", refused.message);
    }

    #[test]
    fn une_forme_inattendue_est_un_refus() {
        let refused = read::<Vec<i64>>("accueil", "commands", "client_status").unwrap_err();
        assert!(refused.message.starts_with("Réponse illisible"));
    }
}
