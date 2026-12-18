//! Commandes appelées par les écrans : une par route utile du client Python, un refus
//! ([`ls_domain::view::Refusal`]) pour un 409.
#![allow(
    clippy::needless_pass_by_value,
    reason = "Tauri passe l'état et les paramètres par valeur"
)]

pub(crate) mod client;
pub(crate) mod data;
pub(crate) mod draft;
pub(crate) mod found;
pub(crate) mod games;
pub(crate) mod home;
pub(crate) mod ingame;
pub(crate) mod live;
pub(crate) mod loadout;
pub(crate) mod lobby;
pub(crate) mod meta;
pub(crate) mod overlay;
pub(crate) mod plans;
pub(crate) mod pool;
pub(crate) mod prefs;
pub(crate) mod progress;
pub(crate) mod queue;
pub(crate) mod skins;
pub(crate) mod strategies;
pub(crate) mod swaps;
pub(crate) mod window;

use ls_domain::view::ClientStatus;
use tauri::State;

use crate::state::AppState;

/// Phase de jeu et état du client `LoL`.
#[tauri::command]
pub(crate) fn client_status(state: State<'_, AppState>) -> ClientStatus {
    state.client_status()
}

/// Faux client `LoL` des tests des commandes : réponses par chemin, écritures journalisées.
#[cfg(test)]
pub(crate) mod fake {
    use std::sync::Mutex;

    use ls_lcu::{Lcu, Method, Reply};
    use serde_json::{Value, json};

    /// Une écriture reçue : méthode, chemin, corps.
    pub(crate) type Write = (Method, String, Option<Value>);

    /// Réponses aux lectures par chemin (404 sinon) ; `accepts` : le client accepte les écritures.
    pub(crate) struct Fake {
        replies: Vec<(String, Value)>,
        writes: Mutex<Vec<Write>>,
        reads: Mutex<usize>,
        accepts: bool,
    }

    impl Fake {
        pub(crate) fn new(replies: Vec<(&str, Value)>, accepts: bool) -> Self {
            Self {
                replies: replies
                    .into_iter()
                    .map(|(path, value)| (path.to_owned(), value))
                    .collect(),
                writes: Mutex::new(Vec::new()),
                reads: Mutex::new(0),
                accepts,
            }
        }

        /// Les écritures reçues, dans l'ordre.
        #[allow(clippy::unwrap_used)]
        pub(crate) fn writes(&self) -> Vec<Write> {
            self.writes.lock().unwrap().clone()
        }

        /// Le nombre de lectures reçues.
        #[allow(clippy::unwrap_used)]
        pub(crate) fn reads(&self) -> usize {
            *self.reads.lock().unwrap()
        }
    }

    impl Lcu for Fake {
        #[allow(clippy::unwrap_used)]
        async fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Reply {
            if method != Method::Get {
                self.writes
                    .lock()
                    .unwrap()
                    .push((method, path.to_owned(), body.cloned()));
                return if self.accepts {
                    Reply::Ok(json!({}))
                } else {
                    Reply::Status(500)
                };
            }
            *self.reads.lock().unwrap() += 1;
            self.replies
                .iter()
                .find(|(known, _)| known == path)
                .map_or(Reply::Status(404), |(_, value)| Reply::Ok(value.clone()))
        }

        async fn live(&self) -> Option<Value> {
            None
        }
    }
}
