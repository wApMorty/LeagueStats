//! Live Coach en console (SPEC-66 §4.4) : `ls-coach [--db <fichier.db>] [--crawl <fichier.db>]`.
//!
//! Sert la vérification réelle de la boucle avant l'interface : lance [`Monitor`] sur le client `LoL` et
//! imprime ses événements et son journal (`tracing`). Sans option, les bases sont celles du dossier de données de l'OS. Le journal
//! des tours va dans `logs/`, à côté de la base. `Ctrl+C` arrête.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, ensure};
use clap::Parser;
use ls_db::{CrawlDb, Db};
use ls_domain::config::winprob::CRAWL_DB_FILENAME;
use ls_draft::final_analysis::FinalAnalysis;
use ls_draft::snapshot::DraftSnapshot;
use ls_lcu::LcuClient;
use ls_live::{
    Clock, Event, InGame, Journal, LiveState, Monitor, PostGameEvent, ScoutReport, Shared,
};
use ls_model::shrink::read_shrink_k;
use ls_scrape::source::HttpSource;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, watch};
use tracing::level_filters::LevelFilter;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::prelude::*;

/// Champions montrés en tête du classement et des bans.
const SHOWN: usize = 3;

/// Options de la ligne de commande.
#[derive(Debug, Parser)]
#[command(about = "Live Coach en console, sur le client LoL de ce poste")]
struct Cli {
    /// Base de l'application ; sans cette option, celle du dossier de données de l'OS.
    #[arg(long)]
    db: Option<PathBuf>,
    /// Base de la collecte ; sans cette option, `crawl.db` à côté de la base.
    #[arg(long)]
    crawl: Option<PathBuf>,
}

fn percent(p: f64) -> String {
    format!("{:.1} %", 100.0 * p)
}

/// Les premiers conseils de la draft ; vide tant qu'il n'y en a pas.
fn draft_line(snapshot: &DraftSnapshot) -> Option<String> {
    let names: Vec<String> = if snapshot.kind.as_deref() == Some("ban") {
        let bans = snapshot.ban_advice.iter().take(SHOWN);
        bans.map(|b| format!("{} (+{:.1} pts)", b.champion, b.gain))
            .collect()
    } else {
        let picks = snapshot.recommendations.iter().take(SHOWN);
        picks
            .map(|r| format!("{} {}", r.champion, percent(r.win_probability)))
            .collect()
    };
    let what = if snapshot.kind.as_deref() == Some("ban") {
        "Bans"
    } else {
        "Picks"
    };
    (!names.is_empty()).then(|| format!("[DATA] {what} conseillés : {}", names.join(", ")))
}

fn final_lines(analysis: &FinalAnalysis) -> Vec<String> {
    let mut lines = vec![format!(
        "[DATA] Draft terminée : victoire {}, {}",
        percent(analysis.win_probability),
        analysis.evaluation
    )];
    let state = analysis.reality.as_ref().and_then(|r| r["state"].as_str());
    lines.extend(state.map(|state| format!("[INFO] Postes vérifiés en partie : {state}")));
    lines
}

fn post_game_lines(event: &PostGameEvent) -> Vec<String> {
    match event {
        PostGameEvent::Outcome {
            game_id,
            win,
            probability,
            ..
        } => {
            let result = if *win { "victoire" } else { "défaite" };
            vec![format!(
                "[OK] Partie {game_id} : {result}, {} prédits",
                percent(*probability)
            )]
        }
        PostGameEvent::Captured { game_id } => vec![format!("[OK] Partie {game_id} capturée")],
        PostGameEvent::Rank { .. } => Vec::new(), // déjà au journal, avec les LP
        PostGameEvent::Report(lines) => lines.clone(),
    }
}

/// Une ligne par minute de jeu : le temps affiché est tronqué à la minute, une ligne répétée n'est pas
/// réimprimée.
fn in_game_line(game: &InGame) -> Option<String> {
    let p = game.p.filter(|_| game.state == LiveState::Live)?;
    let minute = (game.game_time / 60.0).floor();
    Some(format!("[DATA] Partie à {minute:.0} min : {}", percent(p)))
}

fn scout_line(report: &ScoutReport) -> String {
    let ready = report.values().filter(|form| form.ready).count();
    format!("[INFO] Éclaireur : {ready}/{} joueurs lus", report.len())
}

/// Lignes de console d'un événement.
fn lines_of(event: &Event) -> Vec<String> {
    match event {
        Event::Phase(info) => {
            let phase = info.phase.as_deref().unwrap_or("client fermé");
            vec![format!("[INFO] Phase : {phase}")]
        }
        Event::Draft(Some(snapshot)) => draft_line(snapshot).into_iter().collect(),
        Event::Final(Some(analysis)) => final_lines(analysis),
        // Écran vidé, ou ligne déjà au journal.
        Event::Draft(None)
        | Event::Final(None)
        | Event::Scout(None)
        | Event::Recommendation { .. }
        | Event::Alert(_) => Vec::new(),
        Event::PostGame(event) => post_game_lines(event),
        Event::Scout(Some(report)) => vec![scout_line(report)],
        Event::InGame(game) => in_game_line(game).into_iter().collect(),
    }
}

/// Garde les lignes nouvelles : un écran republié à l'identique ne remplit pas la console.
#[derive(Default)]
struct Printer {
    last: Vec<String>,
}

impl Printer {
    fn fresh(&mut self, event: &Event) -> Vec<String> {
        let lines = lines_of(event);
        if lines.is_empty() || lines == self.last {
            return Vec::new();
        }
        self.last.clone_from(&lines);
        lines
    }
}

/// Journal de la boucle en console : ses lignes portent déjà leur préfixe. Celles des dépendances sont
/// écartées.
fn print_log() {
    let ours = [
        "ls_live",
        "ls_lcu",
        "ls_draft",
        "ls_model",
        "ls_scrape",
        "ls_db",
    ];
    let console = tracing_subscriber::fmt::layer()
        .without_time()
        .with_level(false)
        .with_target(false)
        .with_ansi(false);
    let ours = Targets::new().with_targets(ours.map(|name| (name, LevelFilter::INFO)));
    tracing_subscriber::registry()
        .with(console.with_filter(ours))
        .init();
}

async fn print_events(mut events: broadcast::Receiver<Event>) {
    let mut printer = Printer::default();
    loop {
        match events.recv().await {
            Ok(event) => {
                for line in printer.fresh(&event) {
                    println!("{line}");
                }
            }
            Err(RecvError::Lagged(missed)) => println!("[ALERTE] {missed} événements non affichés"),
            Err(RecvError::Closed) => return,
        }
    }
}

/// Base de la collecte ; illisible, la boucle tourne sans collecte.
async fn open_crawl(path: &std::path::Path) -> Option<CrawlDb> {
    match CrawlDb::open(path).await {
        Ok(crawl) => Some(crawl),
        Err(error) => {
            println!("[ALERTE] Collecte coupée, crawl.db illisible : {error}");
            None
        }
    }
}

async fn coach(cli: Cli) -> anyhow::Result<()> {
    let path = match cli.db {
        Some(path) => path,
        None => ls_db::default_path().context("dossier de données de l'OS")?,
    };
    // `Db::open` créerait une base vide, sur laquelle le coach ne conseillerait rien.
    ensure!(
        path.is_file(),
        "base absente : {} (la créer avec import-legacy ou ls-update)",
        path.display()
    );
    let db = Db::open(&path)
        .await
        .with_context(|| format!("ouverture de {}", path.display()))?;
    if !read_shrink_k(&db).await?.is_measured() {
        println!("[ALERTE] Modèle mal pondéré : K du shrink jamais mesuré, lancer ls-update");
    }
    let crawl_path = cli
        .crawl
        .unwrap_or_else(|| path.with_file_name(CRAWL_DB_FILENAME));
    let crawl = open_crawl(&crawl_path).await;

    let shared = Shared::new(db, crawl, Clock::System);
    let printing = tokio::spawn(print_events(shared.events()));
    let lcu = LcuClient::new()?;
    let scout_lcu = Arc::new(lcu.for_scout());
    let source = Arc::new(HttpSource::new()?);
    let journal = Journal::new(&path.with_file_name("logs"));
    let monitor = Monitor::new(shared, Arc::new(lcu), source, Some(journal));

    let (stop, stopped) = watch::channel(false);
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            println!("[INFO] Ctrl+C : arrêt demandé");
            let _ = stop.send(true);
        } else {
            std::future::pending::<()>().await; // sans Ctrl+C, la boucle tourne jusqu'à sa fermeture
        }
    });
    println!("[INFO] Live Coach lancé, base : {}", path.display());
    Box::pin(monitor.run(scout_lcu, stopped)).await;
    printing.abort();
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    print_log();
    match Box::pin(coach(Cli::parse())).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            println!("[ERREUR] {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn game(game_time: f64, p: f64) -> Event {
        Event::InGame(Box::new(InGame {
            state: LiveState::Live,
            game_time,
            p: Some(p),
            delta: None,
            series: Vec::new(),
            objectives: Vec::new(),
            me: None,
            roster: Vec::new(),
        }))
    }

    #[test]
    fn chaque_ligne_porte_un_prefixe_et_rien_ne_se_repete() {
        let mut printer = Printer::default();
        let alert = Event::Alert("page absente".to_owned());
        assert!(printer.fresh(&alert).is_empty(), "le journal la porte");
        let outcome = Event::PostGame(PostGameEvent::Outcome {
            prediction_id: 1,
            game_id: 42,
            win: true,
            probability: 0.5421,
        });
        assert_eq!(
            printer.fresh(&outcome),
            ["[OK] Partie 42 : victoire, 54.2 % prédits"]
        );
        assert_eq!(
            printer.fresh(&game(130.0, 0.5)),
            ["[DATA] Partie à 2 min : 50.0 %"]
        );
        assert!(printer.fresh(&game(135.0, 0.5)).is_empty());
        assert!(printer.fresh(&Event::Draft(None)).is_empty());
    }

    #[tokio::test]
    async fn base_absente_refusee_sans_etre_creee() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db.db");
        let cli = Cli::try_parse_from(["ls-coach", "--db", path.to_str().unwrap()]).unwrap();
        let error = Box::pin(coach(cli)).await.unwrap_err().to_string();
        assert!(error.starts_with("base absente"), "{error}");
        assert!(!path.exists());
    }
}
