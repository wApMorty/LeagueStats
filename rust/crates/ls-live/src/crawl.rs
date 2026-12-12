//! Collecte de parties tierces (tâche 356).

use std::sync::Arc;
use std::time::Duration;

use ls_domain::config::winprob::CRAWL_REQUEST_INTERVAL_S;
use ls_lcu::Lcu;

use crate::shared::Shared;
use crate::supervise::Step;

/// Collecte (`Crawler`, SPEC-20 §3.1).
pub struct Crawler<L> {
    shared: Arc<Shared>,
    lcu: Arc<L>,
}

impl<L: Lcu> Crawler<L> {
    /// Collecte neuve ; `lcu` se tait tant que [`Shared::crawl_paused`].
    #[must_use]
    pub fn new(shared: Arc<Shared>, lcu: Arc<L>) -> Self {
        Self { shared, lcu }
    }
}

impl<L: Lcu + 'static> Step for Crawler<L> {
    fn name(&self) -> &'static str {
        "collecte"
    }

    async fn step(&mut self) -> Duration {
        let _ = (&self.shared, &self.lcu);
        Duration::from_secs_f64(CRAWL_REQUEST_INTERVAL_S)
    }
}
