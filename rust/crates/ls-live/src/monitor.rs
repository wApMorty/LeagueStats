//! Le moniteur : un tour par seconde (phase, file, draft, partie), et les tâches à côté.

use std::sync::Arc;
use std::time::Duration;

use ls_domain::config::lcu::POLL_INTERVAL_S;
use ls_lcu::{Lcu, Yielding};
use ls_scrape::source::Source;
use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::crawl::Crawler;
use crate::draft::Draft;
use crate::ingame::LiveGame;
use crate::loadout::Pages;
use crate::phase::PhaseTracker;
use crate::post_game::PostGame;
use crate::scout::Scout;
use crate::shared::Shared;
use crate::supervise::{Step, serve};
use crate::ticks::{Journal, TickTimer};

/// Boucle de draft du Live Coach (`DraftMonitor` et `MonitorLifecycle`).
pub struct Monitor<L, S> {
    pub(crate) shared: Arc<Shared>,
    pub(crate) lcu: Arc<L>,
    pub(crate) source: Arc<S>,
    pub(crate) timer: Arc<TickTimer>,
    pub(crate) tracker: PhaseTracker,
    /// Épisode de draft dont la boucle détient l'état.
    pub(crate) episode: u64,
    /// Tours de suite hors champ select.
    pub(crate) exit_ticks: u32,
    /// Dernière acceptation de la file trouvée, ms.
    pub(crate) accepted_ms: Option<i64>,
    pub(crate) draft: Draft,
    /// Pages `OneTricks` déjà lues, gardées pour la session.
    pub(crate) pages: Pages,
}

impl<L: Lcu + 'static, S: Source + Send + 'static> Monitor<L, S> {
    /// Moniteur neuf. `source` sert les pages `OneTricks` ; sans `journal`, les tours lents ne sont pas
    /// écrits.
    #[must_use]
    pub fn new(shared: Arc<Shared>, lcu: Arc<L>, source: Arc<S>, journal: Option<Journal>) -> Self {
        Self {
            timer: Arc::new(TickTimer::new(Arc::clone(&shared), journal)),
            tracker: PhaseTracker::new(shared.clock.clone()),
            episode: 0,
            exit_ticks: 0,
            accepted_ms: None,
            draft: Draft::default(),
            pages: Pages::default(),
            shared,
            lcu,
            source,
        }
    }

    /// Lance la boucle et ses tâches (après-partie, collecte, éclaireur, partie en cours) jusqu'à ce que
    /// `stop` passe à vrai. Les tâches de fond cèdent le client à la draft. `scout_lcu` : le client de
    /// l'éclaireur, aux délais plus longs.
    pub async fn run(self, scout_lcu: Arc<L>, stop: watch::Receiver<bool>) {
        let shared = Arc::clone(&self.shared);
        let mut tasks = JoinSet::new();
        let yield_to = |lcu: &Arc<L>, busy: fn(&Shared) -> bool| {
            let shared = Arc::clone(&shared);
            Arc::new(Yielding::new(Arc::clone(lcu), move || busy(&shared)))
        };
        let post_game = PostGame::new(
            Arc::clone(&shared),
            yield_to(&self.lcu, Shared::draft_pending),
            Arc::clone(&self.source),
        );
        tasks.spawn(serve(post_game, Arc::clone(&shared), stop.clone()));
        let crawler = Crawler::new(
            Arc::clone(&shared),
            yield_to(&self.lcu, Shared::crawl_paused),
        );
        tasks.spawn(serve(crawler, Arc::clone(&shared), stop.clone()));
        let scout = Scout::new(
            Arc::clone(&shared),
            yield_to(&scout_lcu, Shared::draft_pending),
        );
        tasks.spawn(serve(scout, Arc::clone(&shared), stop.clone()));
        let live = LiveGame::new(Arc::clone(&shared), Arc::clone(&self.lcu));
        tasks.spawn(serve(live, Arc::clone(&shared), stop.clone()));
        serve(self, shared, stop).await;
        tasks.join_all().await;
    }
}

impl<L: Lcu + 'static, S: Source + Send + 'static> Step for Monitor<L, S> {
    fn name(&self) -> &'static str {
        "draft"
    }

    async fn step(&mut self) -> Duration {
        self.tick().await;
        Duration::from_secs_f64(POLL_INTERVAL_S)
    }
}
