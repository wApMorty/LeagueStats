//! Import de la base Python (`db.db`) et de ses JSON personnels vers la base Rust (SPEC-62 §4.5).
//!
//! Sans `--reference` ni `--personal`, les deux périmètres sont importés. `--dry-run` importe
//! dans un fichier temporaire, imprime le rapport, puis l'efface.

use std::path::PathBuf;

use anyhow::{Context, bail};
use clap::Parser;
use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};

/// Options de la ligne de commande.
#[derive(Debug, Parser)]
#[command(about = "Importe la base Python et ses JSON personnels dans la base Rust")]
struct Args {
    /// Base Python `db.db`, ouverte en lecture seule.
    #[arg(long)]
    db: PathBuf,
    /// Dossier des JSON personnels (`champion_pools.json`, `user_prefs.json`, `calibration.json`).
    #[arg(long)]
    json_dir: Option<PathBuf>,
    /// Modèle `winprob_model.json`.
    #[arg(long)]
    model: Option<PathBuf>,
    /// Base de destination ; sans cette option, le dossier de données de l'OS.
    #[arg(long)]
    out: Option<PathBuf>,
    /// Importe dans un fichier temporaire effacé ensuite.
    #[arg(long)]
    dry_run: bool,
    /// Importe le référentiel.
    #[arg(long)]
    reference: bool,
    /// Importe les données personnelles.
    #[arg(long)]
    personal: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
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
        db: args.db,
        json_dir: args.json_dir,
        model: args.model,
    };

    // Le dossier temporaire reste en vie jusqu'à la fin de l'import et est effacé ensuite.
    let scratch = if args.dry_run {
        Some(tempfile::tempdir().context("dossier temporaire du --dry-run")?)
    } else {
        None
    };
    let out = match &scratch {
        Some(dir) => dir.path().join("dry-run.db"),
        None => match args.out {
            Some(path) => path,
            None => ls_db::default_path().context("dossier de données de l'OS")?,
        },
    };

    let db = Db::open(&out)
        .await
        .with_context(|| format!("ouverture de {}", out.display()))?;
    let result = import(&src, &db, scope).await;
    // Le pool ferme ses connexions : le fichier peut alors être effacé (Windows).
    db.pool().close().await;
    if let Some(dir) = scratch {
        dir.close().context("effacement du dossier temporaire")?;
    }

    match result {
        Ok(report) => {
            print!("{report}");
            println!();
            if args.dry_run {
                println!("[OK] import à blanc terminé, fichier effacé");
            } else {
                println!("[OK] import terminé : {}", out.display());
            }
            Ok(())
        }
        Err(err) => {
            eprintln!("[ERREUR] {err}");
            bail!("import interrompu, rien n'a été écrit");
        }
    }
}
