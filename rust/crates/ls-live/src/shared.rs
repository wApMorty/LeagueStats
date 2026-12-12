//! Ce que les tâches de la boucle partagent.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ls_db::{CrawlDb, Db};
use ls_domain::config::lcu::LIVE_EVENTS_CAPACITY;
use tokio::sync::{Notify, broadcast, watch};

use crate::clock::Clock;
use crate::event::Event;
use crate::ingame::InGame;
use crate::phase::{PhaseInfo, PhaseKind};
use crate::scout::Player;

/// État partagé entre la draft, l'après-partie, la collecte, l'éclaireur et la partie en cours. Chaque
/// canal a un seul écrivain, nommé dans son commentaire.
#[derive(Debug)]
pub struct Shared {
    /// Base de l'application.
    pub db: Db,
    /// Base de la collecte ; `None` : ni collecte, ni cache de l'éclaireur.
    pub crawl: Option<CrawlDb>,
    /// Horloge de toutes les tâches.
    pub clock: Clock,
    events: broadcast::Sender<Event>,
    /// Phase du client ([`crate::Monitor`]).
    pub phase: watch::Sender<PhaseInfo>,
    /// Les dix joueurs de la partie, `None` entre deux parties ([`crate::Monitor`]).
    pub players: watch::Sender<Option<Vec<Player>>>,
    /// Partie en cours ([`crate::LiveGame`]).
    pub ingame: watch::Sender<Option<InGame>>,
    /// L'éclaireur a des requêtes à faire : la collecte se tait ([`crate::Scout`]).
    pub scout_active: watch::Sender<bool>,
    /// La collecte n'envoie rien avant cet instant, ms ([`crate::Crawler`], et [`crate::Scout`] sur 429).
    pub crawl_hold_until_ms: AtomicI64,
    /// Une partie vient d'être capturée : ses joueurs passent en tête de la collecte
    /// ([`crate::PostGame`]).
    pub seed: Notify,
    alerted: Mutex<BTreeSet<String>>,
}

impl Shared {
    /// État neuf, client supposé fermé.
    #[must_use]
    pub fn new(db: Db, crawl: Option<CrawlDb>, clock: Clock) -> Arc<Self> {
        let phase = PhaseInfo::closed(clock.now_ms());
        Arc::new(Self {
            db,
            crawl,
            clock,
            events: broadcast::Sender::new(LIVE_EVENTS_CAPACITY),
            phase: watch::Sender::new(phase),
            players: watch::Sender::new(None),
            ingame: watch::Sender::new(None),
            scout_active: watch::Sender::new(false),
            crawl_hold_until_ms: AtomicI64::new(0),
            seed: Notify::new(),
            alerted: Mutex::new(BTreeSet::new()),
        })
    }

    /// S'abonne aux événements publiés à partir de maintenant.
    #[must_use]
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// Publie un événement ; sans abonné, il est perdu.
    pub fn publish(&self, event: Event) {
        let _ = self.events.send(event);
    }

    /// Alerte l'utilisateur et le journal.
    pub fn alert(&self, message: String) {
        tracing::warn!("[ALERTE] {message}");
        self.publish(Event::Alert(message));
    }

    /// Comme [`Self::alert`], une seule fois par `key` : une erreur qui se répète à chaque passage ne
    /// s'annonce qu'une fois.
    pub fn alert_once(&self, key: &str, message: String) {
        let mut alerted = self.alerted.lock().unwrap_or_else(PoisonError::into_inner);
        if alerted.insert(key.to_owned()) {
            drop(alerted);
            self.alert(message);
        }
    }

    /// Le client est en champ select : le travail d'arrière-plan cède la main (SPEC-28).
    #[must_use]
    pub fn draft_pending(&self) -> bool {
        self.phase.borrow().kind == PhaseKind::Draft
    }

    /// La collecte doit se taire : draft, acceptation de la file, ou éclaireur en cours
    /// (`Crawler._paused`).
    #[must_use]
    pub fn crawl_paused(&self) -> bool {
        self.draft_pending()
            || self.phase.borrow().phase.as_deref() == Some("ReadyCheck")
            || *self.scout_active.borrow()
    }

    /// Repousse la collecte de `seconds` à partir de maintenant.
    #[allow(clippy::cast_possible_truncation)]
    pub fn hold_crawl(&self, seconds: f64) {
        let until = self.clock.now_ms() + (seconds * 1000.0) as i64;
        self.crawl_hold_until_ms.store(until, Ordering::Relaxed);
    }
}
