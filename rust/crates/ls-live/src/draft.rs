//! Draft dans la boucle (tâche 354).

use ls_lcu::Lcu;
use ls_scrape::source::Source;
use serde_json::Value;

use crate::monitor::Monitor;

/// État de la draft en cours ; remis à neuf à chaque draft.
#[derive(Debug, Default)]
pub(crate) struct Draft {
    /// L'analyse de fin de draft est faite.
    pub(crate) complete: bool,
}

impl<L: Lcu + 'static, S: Source + Send + 'static> Monitor<L, S> {
    /// Traite une session de champ select.
    #[allow(clippy::unused_async)] // corps en tâche 354
    pub(crate) async fn on_champ_select(&mut self, session: &Value) {
        let _ = session;
    }
}
