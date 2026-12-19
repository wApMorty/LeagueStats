//! Pages de build lues pendant la draft, partagées par la boucle et l'écran : une page se lit une fois,
//! et les deux calculent la même build.

use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use ls_domain::Role;
use ls_domain::config::draft::LOADOUT_TIMEOUT_S;
use ls_draft::loadout::build::trim;
use ls_scrape::onetricks::fetch_page_value;
use ls_scrape::source::Source;
use serde_json::Value;
use tokio::sync::Mutex;

/// (champion, poste, vis-à-vis), les champions par leur nom.
type Key = (String, Option<Role>, Option<String>);
/// La page d'une clé ; son verrou est tenu pendant la lecture.
type Slot = Arc<Mutex<Option<Arc<Value>>>>;

/// Pages `OneTricks` réduites, gardées pour la session. Seuls les succès le sont : un échec passager est
/// retenté à la demande suivante.
#[derive(Debug, Default)]
pub struct Builds(std::sync::Mutex<BTreeMap<Key, Slot>>);

impl Builds {
    /// Page `OneTricks` de `champion` à `lane`, face à `opponent` si donné ; `None` au bout de
    /// [`LOADOUT_TIMEOUT_S`], ou si elle est absente ou illisible. Deux demandes simultanées de la même
    /// page ne font qu'une lecture.
    pub async fn page<S: Source>(
        &self,
        source: &S,
        champion: &str,
        lane: Option<Role>,
        opponent: Option<&str>,
    ) -> Option<Arc<Value>> {
        let key = (champion.to_owned(), lane, opponent.map(str::to_owned));
        let slot = {
            let mut slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(slots.entry(key).or_default())
        };
        let mut page = slot.lock().await;
        if page.is_none() {
            let read = fetch_page_value(source, champion, lane, opponent);
            let raw = tokio::time::timeout(Duration::from_secs_f64(LOADOUT_TIMEOUT_S), read).await;
            *page = Some(Arc::new(trim(&raw.ok()??)?));
        }
        page.clone()
    }
}
