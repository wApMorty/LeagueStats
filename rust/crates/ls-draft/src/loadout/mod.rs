//! Build `OneTricks` importée dans le client au lock-in (`draft/loadout.py`, `loadout_import.py`) :
//! la sélection de la build ([`build`]), son repli sur `LoLalytics` ([`lolalytics`]) et la décision de la cible ([`target`]). Le chargement des
//! pages et l'écriture dans le client restent hors de ce crate (phase 5).

pub mod build;
pub mod lolalytics;
pub mod target;
