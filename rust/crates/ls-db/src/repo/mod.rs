//! Dépôts de la base : une struct de ligne par table, `insert_*` dans une transaction fournie,
//! `list_*` trié par clé (SPEC-62 §4.4).

pub mod artifacts;
pub mod coaching;
pub mod crawl;
pub mod derived;
pub mod games;
pub mod plans;
pub mod pool_bans;
pub mod pools;
pub mod predictions;
pub mod ranks;
pub mod reference;
pub mod scrape_archives;
pub mod scrape_runs;
pub mod settings;
