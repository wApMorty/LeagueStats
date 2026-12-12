//! Journal de l'application : l'exécutable Windows n'a pas de console.

use std::fs::{self, File};
use std::path::Path;
use std::sync::Mutex;

use ls_domain::config::client::APP_LOG_FILENAME;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::prelude::*;

/// Nos crates ; les lignes des dépendances sont écartées.
const OURS: [&str; 7] = [
    "ls_app",
    "ls_live",
    "ls_lcu",
    "ls_draft",
    "ls_model",
    "ls_scrape",
    "ls_db",
];

/// Écrit le journal en console et dans `dir`, dont le fichier est recommencé à chaque lancement.
/// Best-effort : un dossier illisible ne laisse que la console.
pub(crate) fn start(dir: &Path) {
    let ours = || Targets::new().with_targets(OURS.map(|name| (name, LevelFilter::INFO)));
    let file = fs::create_dir_all(dir).and_then(|()| File::create(dir.join(APP_LOG_FILENAME)));
    let file = file.ok().map(|file| {
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(Mutex::new(file))
            .with_filter(ours())
    });
    let console = tracing_subscriber::fmt::layer()
        .without_time()
        .with_level(false)
        .with_target(false)
        .with_ansi(false)
        .with_filter(ours());
    let registry = tracing_subscriber::registry().with(console).with(file);
    // Un second appel (tests) garde le premier journal.
    let _ = registry.try_init();
}
