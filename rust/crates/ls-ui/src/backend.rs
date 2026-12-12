//! D'où viennent les données des écrans.

#[cfg(any(feature = "demo", test))]
mod demo;
#[cfg(not(feature = "demo"))]
mod tauri;

use ls_domain::view::Refusal;
use serde::Serialize;
use serde::de::DeserializeOwned;

#[cfg(feature = "demo")]
pub use demo::DemoBackend;
#[cfg(not(feature = "demo"))]
pub use tauri::TauriBackend;

/// La source de cette compilation.
#[cfg(feature = "demo")]
pub type Current = DemoBackend;
/// La source de cette compilation.
#[cfg(not(feature = "demo"))]
pub type Current = TauriBackend;

/// Commandes et événements de l'application. Le front n'a qu'un fil : les futures ne sont pas `Send`.
#[allow(async_fn_in_trait, reason = "un seul fil, et aucun appelant générique")]
pub trait Backend {
    /// Appelle la commande `cmd`. `args` est un objet dont les champs sont ses paramètres, ou `()`.
    ///
    /// # Errors
    ///
    /// [`Refusal`] : l'application refuse, ne répond pas, ou répond sous une forme inattendue.
    async fn invoke<T: DeserializeOwned>(cmd: &str, args: &impl Serialize) -> Result<T, Refusal>;

    /// Appelle `on` à chaque événement `event`, **pour toute la vie de la page** : à n'appeler qu'une
    /// fois, depuis la racine, jamais depuis un écran qui se démonte.
    fn listen<T: DeserializeOwned + 'static>(event: &str, on: impl Fn(T) + 'static);
}

/// Réponse illisible : un type de [`ls_domain::view`] et l'application ne s'accordent pas.
fn unreadable(what: &str, error: &serde_json::Error) -> Refusal {
    Refusal::new(format!("Réponse illisible de « {what} » : {error}"))
}
