//! Horloge de la boucle : celle du système, ou une horloge que le rejeu avance lui-même.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Horloge, en millisecondes depuis l'époque Unix.
///
/// Le temps suspendu de `tokio` ne sert pas au rejeu : il avance tout seul pendant une requête
/// `sqlx`, dont le travail se fait dans un autre fil.
#[derive(Debug, Clone, Default)]
pub enum Clock {
    /// L'heure du système.
    #[default]
    System,
    /// Une heure posée par l'appelant (tests, rejeu).
    Manual(Arc<AtomicI64>),
}

impl Clock {
    /// Horloge manuelle, posée à `now_ms`.
    #[must_use]
    pub fn manual(now_ms: i64) -> Self {
        Self::Manual(Arc::new(AtomicI64::new(now_ms)))
    }

    /// Maintenant, en ms depuis l'époque Unix.
    #[must_use]
    pub fn now_ms(&self) -> i64 {
        match self {
            Self::System => SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX)),
            Self::Manual(now) => now.load(Ordering::Relaxed),
        }
    }

    /// Avance une horloge manuelle ; sans effet sur celle du système.
    pub fn advance(&self, ms: i64) {
        if let Self::Manual(now) = self {
            now.fetch_add(ms, Ordering::Relaxed);
        }
    }

    /// Secondes écoulées depuis `since_ms`.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn elapsed_s(&self, since_ms: i64) -> f64 {
        (self.now_ms() - since_ms) as f64 / 1000.0
    }
}
