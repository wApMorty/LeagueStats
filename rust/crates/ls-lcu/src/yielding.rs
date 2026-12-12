//! [`Yielding`] : un client qui rend la main dès que la draft commence (SPEC-28).

use serde_json::Value;

use crate::lcu::Lcu;
use crate::reply::{Method, Reply};

/// Enveloppe d'un client pour le travail d'arrière-plan (crawl, éclaireur, après-partie) : tant que
/// `yield_if()` est vrai, chaque requête est abandonnée sans être envoyée ([`Reply::Yielded`]), pour
/// rendre la main à la draft. La Live Client API n'est pas concernée.
#[derive(Debug, Clone)]
pub struct Yielding<L, F> {
    inner: L,
    yield_if: F,
}

impl<L, F> Yielding<L, F> {
    /// Enveloppe `inner` ; `yield_if` dit si la draft a commencé.
    #[must_use]
    pub fn new(inner: L, yield_if: F) -> Self {
        Self { inner, yield_if }
    }
}

impl<L: Lcu, F: Fn() -> bool + Send + Sync> Lcu for Yielding<L, F> {
    async fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Reply {
        if (self.yield_if)() {
            return Reply::Yielded;
        }
        self.inner.request(method, path, body).await
    }

    async fn live(&self) -> Option<Value> {
        self.inner.live().await
    }
}
