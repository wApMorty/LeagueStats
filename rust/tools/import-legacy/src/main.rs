//! Import de la base Python (`db.db`) et de ses JSON personnels vers la base Rust (SPEC-62 §4.5),
//! et de `crawl.db` vers la base du crawl (SPEC-64 §4.3).
//!
//! Sans `--reference` ni `--personal`, les deux périmètres sont importés. `--crawl` importe
//! `crawl.db` (seul, ou avec `--db`). `--dry-run` importe dans un fichier temporaire, imprime le
//! rapport, puis l'efface. `--final` (SPEC-69 §4.1) importe `--db`, `--json-dir` et `--crawl` dans
//! deux destinations vides et note l'origine (date, commit du dépôt Python) ; relancé, il échoue
//! sans rien écrire.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use clap::Parser;
use ls_db::legacy::{LegacySource, Scope, import, import_crawl, import_final};
use ls_db::{CrawlDb, Db};

/// Options de la ligne de commande.
#[derive(Debug, Parser)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "drapeaux de la ligne de commande"
)]
#[command(about = "Importe la base Python et ses JSON personnels dans la base Rust")]
struct Args {
    /// Base Python `db.db`, ouverte en lecture seule.
    #[arg(long, required_unless_present = "crawl")]
    db: Option<PathBuf>,
    /// Dossier des JSON personnels (`champion_pools.json`, `user_prefs.json`, `calibration.json`).
    #[arg(long)]
    json_dir: Option<PathBuf>,
    /// Modèle `winprob_model.json`.
    #[arg(long)]
    model: Option<PathBuf>,
    /// Base de destination ; sans cette option, le dossier de données de l'OS.
    #[arg(long)]
    out: Option<PathBuf>,
    /// `crawl.db` du Python, ouvert en lecture seule.
    #[arg(long)]
    crawl: Option<PathBuf>,
    /// Base du crawl de destination ; sans cette option, `crawl.db` du dossier de données de l'OS.
    #[arg(long)]
    crawl_out: Option<PathBuf>,
    /// Importe dans un fichier temporaire effacé ensuite.
    #[arg(long)]
    dry_run: bool,
    /// Importe le référentiel.
    #[arg(long)]
    reference: bool,
    /// Importe les données personnelles.
    #[arg(long)]
    personal: bool,
    /// Import définitif : tout, dans des destinations vides, origine notée.
    #[arg(
        long = "final",
        requires_all = ["db", "json_dir", "crawl"],
        conflicts_with_all = ["dry_run", "reference", "personal"]
    )]
    is_final: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    if args.is_final {
        return final_import(&args).await;
    }
    // Le dossier temporaire reste en vie jusqu'à la fin de l'import et est effacé ensuite.
    let scratch = if args.dry_run {
        Some(tempfile::tempdir().context("dossier temporaire du --dry-run")?)
    } else {
        None
    };
    let scratch_path = |name: &str| scratch.as_ref().map(|dir| dir.path().join(name));

    if let Some(db) = &args.db {
        let out = match scratch_path("dry-run.db") {
            Some(path) => path,
            None => match &args.out {
                Some(path) => path.clone(),
                None => ls_db::default_path().context("dossier de données de l'OS")?,
            },
        };
        import_main(&args, db, &out).await?;
    }
    if let Some(crawl) = &args.crawl {
        let out = match scratch_path("dry-run-crawl.db") {
            Some(path) => path,
            None => match &args.crawl_out {
                Some(path) => path.clone(),
                None => CrawlDb::default_path().context("dossier de données de l'OS")?,
            },
        };
        import_crawl_file(crawl, &out, args.dry_run).await?;
    }
    if let Some(dir) = scratch {
        dir.close().context("effacement du dossier temporaire")?;
    }
    Ok(())
}

/// Importe `db.db` (et ses JSON) dans la base Rust `out`.
async fn import_main(args: &Args, db: &Path, out: &Path) -> anyhow::Result<()> {
    let scope = if args.reference || args.personal {
        Scope {
            reference: args.reference,
            personal: args.personal,
        }
    } else {
        Scope {
            reference: true,
            personal: true,
        }
    };
    let src = LegacySource {
        db: db.to_path_buf(),
        json_dir: args.json_dir.clone(),
        model: args.model.clone(),
    };
    let dst = Db::open(out)
        .await
        .with_context(|| format!("ouverture de {}", out.display()))?;
    let result = import(&src, &dst, scope).await;
    // Le pool ferme ses connexions : le fichier peut alors être effacé (Windows).
    dst.pool().close().await;
    match result {
        Ok(report) => {
            print!("{report}");
            println!();
            done(args.dry_run, out);
            Ok(())
        }
        Err(err) => {
            eprintln!("[ERREUR] {err}");
            bail!("import interrompu, rien n'a été écrit");
        }
    }
}

/// Importe `crawl.db` du Python dans la base du crawl `out`.
async fn import_crawl_file(crawl: &Path, out: &Path, dry_run: bool) -> anyhow::Result<()> {
    let dst = CrawlDb::open(out)
        .await
        .with_context(|| format!("ouverture de {}", out.display()))?;
    let result = import_crawl(crawl, &dst).await;
    dst.pool().close().await;
    match result {
        Ok(report) => {
            println!("[INFO] crawl.db : {}", crawl.display());
            print!("{report}");
            println!();
            done(dry_run, out);
            Ok(())
        }
        Err(err) => {
            eprintln!("[ERREUR] {err}");
            bail!("import du crawl interrompu, rien n'a été écrit");
        }
    }
}

/// Import définitif : `--db`, `--json-dir` et `--crawl` (exigés par `clap`) vers deux destinations
/// vides.
async fn final_import(args: &Args) -> anyhow::Result<()> {
    let (Some(db), Some(crawl)) = (&args.db, &args.crawl) else {
        bail!("--final exige --db et --crawl");
    };
    let out = match &args.out {
        Some(path) => path.clone(),
        None => ls_db::default_path().context("dossier de données de l'OS")?,
    };
    let crawl_out = match &args.crawl_out {
        Some(path) => path.clone(),
        None => CrawlDb::default_path().context("dossier de données de l'OS")?,
    };
    let origin = format!(
        "{} {}",
        jiff::Timestamp::now().strftime("%Y-%m-%d"),
        python_commit(db)
    );
    let src = LegacySource {
        db: db.clone(),
        json_dir: args.json_dir.clone(),
        model: args.model.clone(),
    };
    let dst = Db::open(&out)
        .await
        .with_context(|| format!("ouverture de {}", out.display()))?;
    let crawl_dst = CrawlDb::open(&crawl_out)
        .await
        .with_context(|| format!("ouverture de {}", crawl_out.display()))?;
    let result = import_final(&src, crawl, &dst, &crawl_dst, &origin).await;
    dst.pool().close().await;
    crawl_dst.pool().close().await;
    match result {
        Ok((main, crawled)) => {
            print!("{main}");
            println!();
            println!("[INFO] crawl.db : {}", crawl.display());
            print!("{crawled}");
            println!();
            println!(
                "[OK] import définitif terminé ({origin}) : {}",
                out.display()
            );
            println!("[OK] crawl : {}", crawl_out.display());
            Ok(())
        }
        Err(err) => {
            eprintln!("[ERREUR] {err}");
            bail!("import définitif interrompu");
        }
    }
}

/// Commit court du dépôt Python qui contient `db` (`git rev-parse`), « commit inconnu » sinon.
fn python_commit(db: &Path) -> String {
    let dir = db
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|commit| commit.trim().to_owned())
        .filter(|commit| !commit.is_empty())
        .unwrap_or_else(|| {
            println!("[ALERTE] commit du dépôt Python introuvable");
            "commit inconnu".to_owned()
        })
}

fn done(dry_run: bool, out: &Path) {
    if dry_run {
        println!("[OK] import à blanc terminé, fichier effacé");
    } else {
        println!("[OK] import terminé : {}", out.display());
    }
}
