//! Faux client et aides communes aux tests de la boucle. Jamais le vrai client, ni `data/`.

#![allow(dead_code, clippy::unwrap_used)]

pub mod recorded;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};
use ls_domain::Role;
use ls_lcu::{Lcu, Method, Reply};
use ls_live::{Clock, Event, Shared};
use ls_scrape::ScrapeError;
use ls_scrape::source::Source;
use serde_json::{Value, json};
use tokio::sync::broadcast;

/// Heure de départ des horloges manuelles (2026-12-01 00:00:00 UTC).
pub const START_MS: i64 = 1_796_083_200_000;

pub const PHASE: &str = "/lol-gameflow/v1/gameflow-phase";
pub const GAMEFLOW: &str = "/lol-gameflow/v1/session";
pub const CHAMP_SELECT: &str = "/lol-champ-select/v1/session";

/// Client de test : réponses par chemin, modifiables en cours de route ; écritures journalisées.
/// Un chemin sans réponse rend un 404.
#[derive(Default)]
pub struct FakeLcu {
    replies: Mutex<BTreeMap<String, Reply>>,
    writes: Mutex<Vec<(Method, String, Option<Value>)>>,
    reads: Mutex<Vec<String>>,
    live: Mutex<Option<Value>>,
}

impl FakeLcu {
    pub fn set(&self, path: &str, value: Value) {
        self.reply(path, Reply::Ok(value));
    }

    pub fn reply(&self, path: &str, reply: Reply) {
        self.replies.lock().unwrap().insert(path.to_owned(), reply);
    }

    /// Pose la phase, dans les deux points qui la donnent.
    pub fn phase(&self, phase: &str) {
        self.set(PHASE, json!(phase));
        self.set(GAMEFLOW, json!({"phase": phase}));
    }

    /// Le client ne répond plus.
    pub fn close(&self) {
        for reply in self.replies.lock().unwrap().values_mut() {
            *reply = Reply::Unreachable;
        }
    }

    pub fn set_live(&self, data: Option<Value>) {
        *self.live.lock().unwrap() = data;
    }

    /// Écritures reçues depuis le dernier appel.
    pub fn take_writes(&self) -> Vec<(Method, String, Option<Value>)> {
        std::mem::take(&mut self.writes.lock().unwrap())
    }

    /// Chemins lus depuis le dernier appel.
    pub fn take_reads(&self) -> Vec<String> {
        std::mem::take(&mut self.reads.lock().unwrap())
    }
}

impl Lcu for FakeLcu {
    async fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Reply {
        if method == Method::Get {
            self.reads.lock().unwrap().push(path.to_owned());
        } else {
            let write = (method, path.to_owned(), body.cloned());
            self.writes.lock().unwrap().push(write);
        }
        let known = self.replies.lock().unwrap().get(path).cloned();
        match known {
            Some(reply) => reply,
            None if method == Method::Get => Reply::Status(404),
            None => Reply::Ok(json!({})),
        }
    }

    async fn live(&self) -> Option<Value> {
        self.live.lock().unwrap().clone()
    }
}

/// Source de pages `OneTricks` et `LoLalytics` : corps par (champion, adversaire) ; tout le reste est une
/// erreur.
#[derive(Default)]
pub struct FakePages {
    pages: Mutex<BTreeMap<(String, Option<String>), String>>,
    asked: Mutex<Vec<(String, Option<String>)>>,
    stats: Mutex<BTreeMap<(String, Option<String>), String>>,
    stats_asked: Mutex<Vec<(String, Option<String>)>>,
    /// Palier de la dernière page `LoLalytics` demandée.
    pub tier: Mutex<String>,
    /// Les sources ne répondent jamais.
    pub hanging: AtomicBool,
    /// Panique à la prochaine page demandée.
    pub trapped: AtomicBool,
}

impl FakePages {
    pub fn set(&self, champion: &str, matchup: Option<&str>, body: String) {
        let key = (champion.to_owned(), matchup.map(str::to_owned));
        self.pages.lock().unwrap().insert(key, body);
    }

    pub fn remove(&self, champion: &str, matchup: Option<&str>) {
        let key = (champion.to_owned(), matchup.map(str::to_owned));
        self.pages.lock().unwrap().remove(&key);
    }

    /// Pose une page de build `LoLalytics`, les champions par leur segment d'URL.
    pub fn set_stats(&self, champion: &str, opponent: Option<&str>, body: &str) {
        let key = (champion.to_owned(), opponent.map(str::to_owned));
        self.stats.lock().unwrap().insert(key, body.to_owned());
    }

    /// Pages `LoLalytics` demandées depuis le dernier appel.
    pub fn take_stats_asked(&self) -> Vec<(String, Option<String>)> {
        std::mem::take(&mut self.stats_asked.lock().unwrap())
    }

    /// Pages demandées depuis le dernier appel.
    pub fn take_asked(&self) -> Vec<(String, Option<String>)> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }
}

fn absent() -> ScrapeError {
    ScrapeError::Decode("page absente du test".to_owned())
}

impl Source for FakePages {
    async fn ddragon(&self) -> Result<String, ScrapeError> {
        Err(absent())
    }

    async fn build_page(&self, _: &str, _: Option<Role>, _: &str) -> Result<String, ScrapeError> {
        Err(absent())
    }

    async fn team(&self, _: &str, _: Role, _: &str) -> Result<String, ScrapeError> {
        Err(absent())
    }

    async fn onetricks_page(
        &self,
        champion: &str,
        _: Option<&str>,
        matchup: Option<&str>,
    ) -> Result<String, ScrapeError> {
        assert!(!self.trapped.swap(false, Ordering::SeqCst), "page piégée");
        let key = (champion.to_owned(), matchup.map(str::to_owned));
        self.asked.lock().unwrap().push(key.clone());
        if self.hanging.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        let page = self.pages.lock().unwrap().get(&key).cloned();
        // Le contrôle anti-bot d'OneTricks (2026-12-18).
        page.ok_or_else(|| ScrapeError::Status {
            url: format!("https://www.onetricks.gg/champions/builds/{champion}"),
            status: 429,
        })
    }

    async fn stats_page(
        &self,
        slug: &str,
        _: Role,
        opponent: Option<&str>,
        tier: &str,
    ) -> Result<String, ScrapeError> {
        tier.clone_into(&mut self.tier.lock().unwrap());
        let key = (slug.to_owned(), opponent.map(str::to_owned));
        self.stats_asked.lock().unwrap().push(key.clone());
        if self.hanging.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        self.stats
            .lock()
            .unwrap()
            .get(&key)
            .cloned()
            .ok_or_else(absent)
    }
}

/// Une page `LoLalytics` relevée (fixtures de `ls-scrape`).
pub fn lolalytics_page(name: &str) -> String {
    let scrape = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ls-scrape/tests/fixtures");
    std::fs::read_to_string(scrape.join(format!("lolalytics_{name}.html"))).unwrap()
}

/// Les arbres de runes tels que le client les sert (`/lol-perks/v1/styles`).
pub fn rune_styles() -> Value {
    let text = std::fs::read_to_string(fixtures().join("lcu_forms/styles.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Dossier des données de test du dépôt.
pub fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures")
}

/// Base en mémoire remplie du référentiel de `tests/fixtures/parity/parity.db`.
pub async fn reference_db() -> Db {
    let db = Db::open_in_memory().await.unwrap();
    let src = LegacySource {
        db: fixtures().join("parity/parity.db"),
        json_dir: None,
        model: None,
    };
    let scope = Scope {
        reference: true,
        personal: false,
    };
    import(&src, &db, scope).await.unwrap();
    db
}

/// Corps d'une page `OneTricks` à partir d'une page réduite (`draft/loadout._trim`) : les noms, en clair
/// dans la page réduite, sont `{"name": ...}` dans la vraie.
pub fn page_html(mut page: Value) -> String {
    for table in ["itemData", "summonerSpells"] {
        if let Some(names) = page.get_mut(table).and_then(Value::as_object_mut) {
            for name in names.values_mut() {
                *name = json!({"name": name.take()});
            }
        }
    }
    let data = json!({"props": {"pageProps": page}});
    format!("<script id=\"__NEXT_DATA__\" type=\"application/json\">{data}</script>")
}

/// État partagé sur une base vide en mémoire et une horloge manuelle posée à [`START_MS`].
pub async fn shared() -> Arc<Shared> {
    let db = Db::open_in_memory().await.unwrap();
    Shared::new(db, None, Clock::manual(START_MS))
}

/// Événements reçus depuis le dernier appel.
pub fn drain(events: &mut broadcast::Receiver<Event>) -> Vec<Event> {
    std::iter::from_fn(|| events.try_recv().ok()).collect()
}

/// Alertes parmi des événements.
pub fn alerts(events: &[Event]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Alert(message) => Some(message.as_str()),
            _ => None,
        })
        .collect()
}
