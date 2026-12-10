//! Scrape `Lolalytics` vers la base Rust (SPEC-63 §4.7) : `ls-update [--out <fichier.db>] [--tier <tier>]`.
//!
//! Sans `--out`, la base est celle du dossier de données de l'OS. Le tier vient de l'option, sinon
//! de `settings.scrape_tier`, sinon `DEFAULT_SCRAPE_TIER`. `Ctrl+C` demande l'arrêt : rien n'est
//! alors écrit au référentiel.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::Context;
use clap::Parser;
use ls_db::Db;
use ls_db::repo::settings::list_settings;
use ls_domain::config::DEFAULT_SCRAPE_TIER;
use ls_scrape::rules::Thresholds;
use ls_scrape::source::HttpSource;
use ls_scrape::{ScrapeError, ScrapeEvent, run};

/// Options de la ligne de commande.
#[derive(Debug, Parser)]
#[command(about = "Scrape Lolalytics dans la base Rust (référentiel, matchups, synergies)")]
struct Cli {
    /// Base de destination ; sans cette option, le dossier de données de l'OS.
    #[arg(long)]
    out: Option<PathBuf>,
    /// Tier scrapé (`master_plus`, `diamond_plus`…) ; sans cette option, celui des réglages.
    #[arg(long)]
    tier: Option<String>,
}

/// Tier du scrape : l'option, sinon le réglage, sinon `DEFAULT_SCRAPE_TIER`.
fn resolve_tier(cli: Option<String>, settings: Option<String>) -> String {
    cli.or(settings)
        .unwrap_or_else(|| DEFAULT_SCRAPE_TIER.to_owned())
}

/// Code de sortie selon le statut du run : 0 pour `ok` et `partial`, 1 sinon.
fn exit_code(status: &str) -> ExitCode {
    match status {
        "ok" | "partial" => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

/// Compteur de progression : affiche `i/N pages` tous les 10 couples et à la fin.
struct Progress {
    done: AtomicUsize,
    total: AtomicUsize,
}

impl Progress {
    fn report(&self, event: ScrapeEvent) {
        match event {
            ScrapeEvent::Step(name) => println!("[INFO] étape : {name}"),
            ScrapeEvent::Plan { pages } => {
                self.total.store(pages, Ordering::Relaxed);
                println!("[INFO] Plan : {pages} pages");
            }
            ScrapeEvent::Page { .. } => {
                let done = self.done.fetch_add(1, Ordering::Relaxed) + 1;
                let total = self.total.load(Ordering::Relaxed);
                if done.is_multiple_of(10) || done == total {
                    println!("[INFO] {done}/{total} pages");
                }
            }
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match scrape(Cli::parse()).await {
        Ok(code) => code,
        Err(err) => {
            println!("[ERREUR] {err:#}");
            ExitCode::FAILURE
        }
    }
}

/// Corps du binaire : ouvre la base, lit le tier, lance le run et affiche le bilan.
async fn scrape(cli: Cli) -> anyhow::Result<ExitCode> {
    let out = match cli.out {
        Some(path) => path,
        None => ls_db::default_path().context("dossier de données de l'OS")?,
    };
    let db = Db::open(&out)
        .await
        .with_context(|| format!("ouverture de {}", out.display()))?;
    let settings_tier = list_settings(&db)
        .await
        .context("lecture des réglages")?
        .and_then(|settings| settings.scrape_tier);
    let tier = resolve_tier(cli.tier, settings_tier);

    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            println!("[INFO] Ctrl+C : arrêt demandé");
            flag.store(true, Ordering::Relaxed);
        }
    });

    let source = HttpSource::new()?;
    let progress = Progress {
        done: AtomicUsize::new(0),
        total: AtomicUsize::new(0),
    };
    let report = |event| progress.report(event);
    println!("[INFO] tier : {tier}, base : {}", out.display());
    let row = match run(&db, &source, &tier, &Thresholds::default(), &report, &stop).await {
        Ok(row) => row,
        Err(ScrapeError::Stopped) => {
            println!("[ALERTE] arrêt demandé : référentiel inchangé");
            return Ok(ExitCode::FAILURE);
        }
        Err(err) => {
            println!("[ERREUR] {err}");
            return Ok(ExitCode::FAILURE);
        }
    };

    let warnings: Vec<String> = serde_json::from_str(&row.warnings).unwrap_or_default();
    let prefix = match row.status.as_str() {
        "ok" => "[OK]",
        "partial" => "[ALERTE]",
        _ => "[ERREUR]",
    };
    let elapsed =
        Duration::from_millis(u64::try_from(row.finished_ms - row.started_ms).unwrap_or(0));
    println!("{prefix} scrape {}", row.status);
    println!(
        "[INFO] pages : {} ok, {} en échec",
        row.pages_ok, row.pages_failed
    );
    println!(
        "[INFO] matchups : {}, synergies : {}",
        row.matchups, row.synergies
    );
    println!("[INFO] avertissements : {}", warnings.len());
    for warning in &warnings {
        println!("[INFO]   {warning}");
    }
    println!("[INFO] durée : {:.1} s", elapsed.as_secs_f64());
    if let Some(error) = &row.error {
        println!("[ERREUR] {error}");
    }
    Ok(exit_code(&row.status))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn resolve_tier_prend_l_option_d_abord() {
        assert_eq!(
            resolve_tier(Some("diamond_plus".into()), Some("emerald_plus".into())),
            "diamond_plus"
        );
    }

    #[test]
    fn resolve_tier_retombe_sur_les_reglages() {
        assert_eq!(
            resolve_tier(None, Some("emerald_plus".into())),
            "emerald_plus"
        );
    }

    #[test]
    fn resolve_tier_retombe_sur_le_defaut() {
        assert_eq!(resolve_tier(None, None), DEFAULT_SCRAPE_TIER);
    }

    #[test]
    fn exit_code_zero_pour_ok_et_partial() {
        assert_eq!(exit_code("ok"), ExitCode::SUCCESS);
        assert_eq!(exit_code("partial"), ExitCode::SUCCESS);
    }

    #[test]
    fn exit_code_un_pour_failed_et_inconnu() {
        assert_eq!(exit_code("failed"), ExitCode::FAILURE);
        assert_eq!(exit_code(""), ExitCode::FAILURE);
    }

    #[test]
    fn options_vides() {
        let cli = Cli::try_parse_from(["ls-update"]).unwrap();
        assert!(cli.out.is_none());
        assert!(cli.tier.is_none());
    }

    #[test]
    fn options_out_et_tier() {
        let cli = Cli::try_parse_from(["ls-update", "--out", "essai.db", "--tier", "diamond_plus"])
            .unwrap();
        assert_eq!(cli.out, Some(PathBuf::from("essai.db")));
        assert_eq!(cli.tier.as_deref(), Some("diamond_plus"));
    }

    #[test]
    fn option_inconnue_refusee() {
        assert!(Cli::try_parse_from(["ls-update", "--inconnue"]).is_err());
    }
}
