//! Scraping de `Lolalytics` (pages de build, appel réseau `reqwest`), décodage du bloc `qwik/json`,
//! règles pures du scrape, référentiel `DDragon` et décodage des équipes `build-team` (SPEC-63).

pub mod ddragon;
pub mod error;
pub mod qwik;
pub mod rules;
pub mod source;
pub mod team;

pub use error::ScrapeError;
