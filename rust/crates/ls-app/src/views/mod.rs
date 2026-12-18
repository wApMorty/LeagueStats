//! Vues des écrans : le back calcule ce que l'écran affiche (textes formatés, adresses d'images), le
//! front le dessine. Les types sont ceux de [`ls_domain::view`], aux noms de champs des dictionnaires du
//! client Python (`src/client/*.py`), qui est l'oracle des sondes de parité.

pub mod calibration;
pub mod champions;
pub mod charts;
pub mod client;
pub mod data;
pub mod draft;
pub mod game;
pub mod games;
pub mod grimoire;
pub mod home;
pub mod ingame;
pub mod loadout;
pub mod meta;
pub mod meta_aside;
pub mod plan;
pub mod plans;
pub mod pool;
pub mod progression;
pub mod queue;
pub mod rank;
pub mod ranking;
pub mod strategies;
pub mod text;

pub use champions::Champions;
