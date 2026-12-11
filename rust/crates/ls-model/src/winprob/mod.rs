//! Win chance (`src/winprob/`) : état de partie, modèle logistique (inférence), impact, forme,
//! a priori de draft, Live Client API, rattrapage des impacts et rapport (SPEC-64 tâche 335).
//! Le crawl (fonctions pures) est ajouté par la tâche 336, l'ajustement et l'entraînement par la 337
//! (`model::fit`, `train`).

pub mod crawl;
pub mod draft;
pub mod form;
pub mod impact;
pub mod live;
pub mod model;
pub mod pending;
pub mod report;
pub mod state;
pub mod train;
