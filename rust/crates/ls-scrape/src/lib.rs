//! Scraping de `Lolalytics` (pages de build, appel réseau `reqwest`), décodage du bloc `qwik/json`,
//! règles pures du scrape, référentiel `DDragon`, équipes `build-team` et orchestrateur [`run`]
//! (SPEC-63).

pub mod ddragon;
pub mod error;
pub mod qwik;
pub mod rules;
pub mod run;
pub mod source;
pub mod team;

pub use error::ScrapeError;
pub use run::{ScrapeEvent, run};
