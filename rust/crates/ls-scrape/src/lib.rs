//! Scraping de `Lolalytics` (pages de build, appel réseau `reqwest`), décodage du bloc `qwik/json`,
//! règles pures du scrape, référentiel `DDragon`, équipes `build-team`, pages `OneTricks` et
//! orchestrateur [`run`] (SPEC-63, SPEC-64).

pub mod ddragon;
pub mod error;
pub mod lolalytics;
pub mod onetricks;
pub mod qwik;
pub mod rules;
pub mod run;
pub mod source;
pub mod team;

pub use error::ScrapeError;
pub use run::{ScrapeEvent, run};
