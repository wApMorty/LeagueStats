//! Ce que les commandes partagent : la base, la boucle du Live Coach, le client `LoL`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Context as _;
use clap::Parser;
use ls_db::repo::reference::list_champions;
use ls_db::{CrawlDb, Db};
use ls_domain::config::DDRAGON_BASE_URL;
use ls_domain::config::client::{ASSETS_DIRNAME, PHASE_LABELS};
use ls_domain::config::winprob::CRAWL_DB_FILENAME;
use ls_domain::view::ClientStatus;
use ls_lcu::LcuClient;
use ls_live::{Clock, Journal, Monitor, PhaseKind, Shared, draft_displayed};
use ls_model::shrink::read_shrink_k;
use ls_scrape::source::HttpSource;
use tokio::sync::watch;

use crate::assets::Assets;
use crate::commands::loadout::PageCache;
use crate::commands::skins::SkinBook;
use crate::update::UpdateJob;
use crate::views::meta_aside::GenCache;

/// Options de la ligne de commande.
#[derive(Debug, Default, Parser)]
#[command(about = "Client LeagueStats")]
pub struct Cli {
    /// Base de l'application ; sans cette option, celle du dossier de données de l'OS.
    #[arg(long)]
    pub db: Option<PathBuf>,
    /// Base de la collecte ; sans cette option, `crawl.db` à côté de la base.
    #[arg(long)]
    pub crawl: Option<PathBuf>,
    /// Ouvre la base, applique et vérifie ses migrations, puis sort sans fenêtre (0 si tout va).
    #[arg(long)]
    pub check: bool,
}

/// Base `db`, ou celle du dossier de données de l'OS.
fn db_path(db: Option<PathBuf>) -> anyhow::Result<PathBuf> {
    match db {
        Some(path) => Ok(path),
        None => ls_db::default_path().context("dossier de données de l'OS"),
    }
}

/// `--check` (SPEC-69 §4.2) : ouvre la base `db` (celle du dossier de l'OS sans chemin), applique et
/// vérifie ses migrations, puis la referme. Rend son chemin.
///
/// # Errors
///
/// Dossier de données introuvable, fichier illisible ou qui n'est pas une base, ou migration en échec
/// (y compris une base migrée par une version plus récente).
pub async fn check(db: Option<PathBuf>) -> anyhow::Result<PathBuf> {
    let path = db_path(db)?;
    let opened = Db::open(&path)
        .await
        .with_context(|| format!("ouverture de {}", path.display()))?;
    opened.pool().close().await;
    Ok(path)
}

/// État de l'application, commun à toutes les commandes.
#[derive(Debug)]
pub struct AppState {
    /// Base, horloge et canaux de la boucle.
    pub shared: Arc<Shared>,
    /// Le client `LoL`.
    pub lcu: Arc<LcuClient>,
    /// Pages `OneTricks`.
    pub source: Arc<HttpSource>,
    /// Journal des tours de la boucle.
    pub journal: Journal,
    /// Cache des images de Data Dragon, servies par le protocole `ddragon`.
    pub(crate) assets: Arc<Assets>,
    /// Pages `OneTricks` lues pendant la session, pour la colonne loadout.
    pub(crate) pages: PageCache,
    /// Skins du champion verrouillé, gardés quelques secondes.
    pub(crate) skins: Arc<SkinBook>,
    /// La mise à jour des données de l'écran Données.
    pub(crate) update: Arc<UpdateJob>,
    /// Pools du générateur de la Méta du poste déjà calculés.
    pub(crate) generated: Arc<GenCache>,
    /// Entrée en champ select de la dernière draft dont l'affichage est au journal.
    displayed: Mutex<Option<i64>>,
    /// Arrêt de la boucle ; vide tant qu'elle n'est pas lancée.
    stop: Mutex<Option<watch::Sender<bool>>>,
}

/// Famille de phase, sous le nom que connaissent les écrans.
fn kind_name(kind: PhaseKind) -> &'static str {
    match kind {
        PhaseKind::Closed => "closed",
        PhaseKind::Idle => "idle",
        PhaseKind::Queue => "queue",
        PhaseKind::Draft => "draft",
        PhaseKind::Game => "game",
        PhaseKind::Post => "post",
        PhaseKind::Error => "error",
        PhaseKind::Unknown => "unknown",
    }
}

/// Pastilles de la barre de titre pour une famille de phase.
pub(crate) fn status_of(kind: PhaseKind) -> ClientStatus {
    let name = kind_name(kind);
    let label = PHASE_LABELS.iter().find(|(known, _)| *known == name);
    ClientStatus {
        kind: name.to_owned(),
        label: label.map_or(name, |(_, label)| label).to_owned(),
        open: kind != PhaseKind::Closed,
    }
}

/// Base de la collecte ; illisible, la boucle tourne sans collecte.
async fn open_crawl(path: &Path) -> Option<CrawlDb> {
    CrawlDb::open(path)
        .await
        .inspect_err(|error| {
            tracing::warn!("[ALERTE] Collecte coupée, crawl.db illisible : {error}");
        })
        .ok()
}

/// Ce qui empêche le coach de bien conseiller, au lancement.
async fn warn_about_data(db: &Db) {
    match list_champions(db).await {
        Ok(champions) if champions.is_empty() => {
            tracing::warn!("[ALERTE] Base vide : lancer import-legacy ou ls-update");
        }
        Ok(_) => match read_shrink_k(db).await {
            Ok(k) if k.is_measured() => {}
            _ => tracing::warn!("[ALERTE] K du shrink jamais mesuré : lancer ls-update"),
        },
        Err(error) => tracing::warn!("[ALERTE] Champions non lus ({error})"),
    }
}

impl AppState {
    /// Ouvre les bases et le client. Une base absente est créée vide : l'application s'ouvre, et
    /// `import-legacy` accepte une base sans lignes.
    ///
    /// # Errors
    ///
    /// Dossier de données introuvable, base illisible, ou client `HTTP` non construit.
    pub async fn open(cli: Cli) -> anyhow::Result<Self> {
        let path = db_path(cli.db)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("création de {}", dir.display()))?;
        }
        let logs = path.with_file_name("logs");
        crate::log::start(&logs);
        let db = Db::open(&path)
            .await
            .with_context(|| format!("ouverture de {}", path.display()))?;
        tracing::info!("[INFO] Base : {}", path.display());
        warn_about_data(&db).await;
        let crawl = cli
            .crawl
            .unwrap_or_else(|| path.with_file_name(CRAWL_DB_FILENAME));
        let crawl = open_crawl(&crawl).await;
        Ok(Self {
            shared: Shared::new(db, crawl, Clock::System),
            lcu: Arc::new(LcuClient::new()?),
            source: Arc::new(HttpSource::new()?),
            journal: Journal::new(&logs),
            assets: Arc::new(Assets::new(
                path.with_file_name(ASSETS_DIRNAME),
                DDRAGON_BASE_URL,
            )?),
            pages: PageCache::default(),
            skins: Arc::new(SkinBook::default()),
            update: Arc::new(UpdateJob::default()),
            generated: Arc::new(GenCache::default()),
            displayed: Mutex::new(None),
            stop: Mutex::new(None),
        })
    }

    /// Phase de jeu et état du client `LoL`, lus de la boucle : aucune requête de plus.
    #[must_use]
    pub fn client_status(&self) -> ClientStatus {
        status_of(self.shared.phase.borrow().kind)
    }

    /// La draft en cours vient d'être dessinée : une ligne au journal des tours, une fois par draft.
    pub fn draft_rendered(&self) {
        let phase = self.shared.phase.borrow().clone();
        if phase.kind != PhaseKind::Draft {
            return;
        }
        let mut displayed = self
            .displayed
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if displayed.replace(phase.since_ms) == Some(phase.since_ms) {
            return;
        }
        let clock = &self.shared.clock;
        let waited = clock.elapsed_s(phase.since_ms);
        self.journal.write(clock.now_ms(), &draft_displayed(waited));
    }

    /// Lance la boucle du Live Coach, une seule fois.
    pub fn start_live_coach(&self) {
        let mut slot = self.stop.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_some() {
            return;
        }
        let (stop, stopped) = watch::channel(false);
        *slot = Some(stop);
        let monitor = Monitor::new(
            Arc::clone(&self.shared),
            Arc::clone(&self.lcu),
            Arc::clone(&self.source),
            Some(self.journal.clone()),
        );
        let scout_lcu = Arc::new(self.lcu.for_scout());
        tauri::async_runtime::spawn(monitor.run(scout_lcu, stopped));
        tracing::info!("[INFO] Live Coach lancé");
        if !self.client_status().open {
            tracing::info!("[INFO] Client LoL absent, en attente");
        }
    }

    /// Demande l'arrêt de la boucle.
    pub fn stop_live_coach(&self) {
        let stop = self.stop.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(stop) = stop.as_ref() {
            let _ = stop.send(true);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn une_base_absente_est_creee_vide_et_le_client_est_annonce_ferme() {
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli {
            db: Some(dir.path().join("neuf").join("db.db")),
            crawl: None,
            check: false,
        };
        let state = AppState::open(cli).await.unwrap();
        assert!(list_champions(&state.shared.db).await.unwrap().is_empty());
        let status = state.client_status();
        assert_eq!((status.kind.as_str(), status.open), ("closed", false));
        assert_eq!(status.label, "Client LoL fermé");
    }

    #[tokio::test]
    async fn l_affichage_de_la_draft_est_note_une_fois_par_draft() {
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli {
            db: Some(dir.path().join("db.db")),
            crawl: None,
            check: false,
        };
        let state = AppState::open(cli).await.unwrap();
        let enter = |kind, since_ms| {
            state.shared.phase.send_replace(ls_live::PhaseInfo {
                phase: None,
                kind,
                since_ms,
            });
        };
        state.draft_rendered();
        let now = state.shared.clock.now_ms();
        enter(PhaseKind::Draft, now - 700);
        state.draft_rendered();
        state.draft_rendered();
        enter(PhaseKind::Draft, now);
        state.draft_rendered();
        let log = dir.path().join("logs").join("draft_monitor_ticks.log");
        let log = std::fs::read_to_string(log).unwrap();
        assert_eq!(log.lines().count(), 2, "{log}");
        assert!(log.lines().all(|line| line.contains("draft affichée ")));
    }

    #[test]
    fn chaque_famille_de_phase_a_son_libelle() {
        for kind in [
            PhaseKind::Closed,
            PhaseKind::Idle,
            PhaseKind::Queue,
            PhaseKind::Draft,
            PhaseKind::Game,
            PhaseKind::Post,
            PhaseKind::Error,
            PhaseKind::Unknown,
        ] {
            let status = status_of(kind);
            assert_ne!(status.label, status.kind, "{kind:?}");
            assert_eq!(status.open, kind != PhaseKind::Closed);
        }
    }
}
