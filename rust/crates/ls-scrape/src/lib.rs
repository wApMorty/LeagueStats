//! Scraping de `Lolalytics` (pages de build, appel réseau `reqwest`) et référentiel `DDragon`
//! (SPEC-63). Le décodage HTML et les équipes arrivent avec les tâches suivantes.

pub mod ddragon;
pub mod error;
pub mod source;

pub use error::ScrapeError;
