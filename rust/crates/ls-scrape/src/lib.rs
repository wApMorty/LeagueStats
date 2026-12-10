//! Scraping de `Lolalytics` (pages de build, appel réseau `reqwest`), décodage du bloc `qwik/json`,
//! règles pures du scrape et référentiel `DDragon` (SPEC-63). Les équipes arrivent avec la tâche 324.

pub mod ddragon;
pub mod error;
pub mod qwik;
pub mod rules;
pub mod source;

pub use error::ScrapeError;
