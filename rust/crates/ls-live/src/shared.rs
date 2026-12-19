//! Ce que les tâches de la boucle partagent.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ls_db::{CrawlDb, Db};
use ls_domain::config::lcu::LIVE_EVENTS_CAPACITY;
use ls_draft::final_analysis::FinalAnalysis;
use ls_draft::snapshot::DraftSnapshot;
use tokio::sync::{Notify, broadcast, watch};

use crate::builds::Builds;
use crate::clock::Clock;
use crate::command::Command;
use crate::event::Event;
use crate::ingame::InGame;
use crate::phase::{PhaseInfo, PhaseKind};
use crate::scout::{Player, ScoutReport};

/// Le dernier état publié de chaque sujet sans canal propre (`EventBus.latest`), pour un écran ouvert en
/// cours de route. La phase et la partie en cours se lisent dans [`Shared::phase`] et
/// [`Shared::ingame`].
#[derive(Debug, Clone, Default)]
pub struct Latest {
    /// Draft affichée.
    pub draft: Option<Box<DraftSnapshot>>,
    /// Analyse de fin de draft.
    pub analysis: Option<Box<FinalAnalysis>>,
    /// Forme des dix joueurs.
    pub scout: Option<ScoutReport>,
}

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
    /// Pages de build, communes à la boucle et à l'écran.
    pub builds: Builds,
    events: broadcast::Sender<Event>,
    latest: Mutex<Latest>,
    /// Ordres de l'interface, vidés par [`crate::Monitor`] à chaque tour de draft.
    commands: Mutex<Vec<Command>>,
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
            builds: Builds::default(),
            events: broadcast::Sender::new(LIVE_EVENTS_CAPACITY),
            latest: Mutex::default(),
            commands: Mutex::default(),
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

    /// Publie un événement et retient l'état qu'il porte ; sans abonné, seul cet état reste.
    pub fn publish(&self, event: Event) {
        {
            let mut latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
            match &event {
                Event::Draft(draft) => latest.draft.clone_from(draft),
                Event::Final(analysis) => latest.analysis.clone_from(analysis),
                Event::Scout(scout) => latest.scout.clone_from(scout),
                _ => {}
            }
        }
        let _ = self.events.send(event);
    }

    /// Le dernier état publié.
    #[must_use]
    pub fn latest(&self) -> Latest {
        let latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        latest.clone()
    }

    /// Dépose un ordre, appliqué au prochain tour de draft.
    pub fn command(&self, command: Command) {
        let mut commands = self.commands.lock().unwrap_or_else(PoisonError::into_inner);
        commands.push(command);
    }

    /// Prend les ordres en attente, dans l'ordre de dépôt.
    pub(crate) fn take_commands(&self) -> Vec<Command> {
        std::mem::take(&mut self.commands.lock().unwrap_or_else(PoisonError::into_inner))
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
