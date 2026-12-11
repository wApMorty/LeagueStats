//! Entraînement du modèle de win chance (SPEC-64 §4.5) : `ls-train [--crawl <crawl.db>]
//! [--db <base>] [--save]`, rapport sur la console comme `python -m src.winprob.train`.
//!
//! `--crawl` désigne un `crawl.db` au format Rust (`import-legacy --crawl --crawl-out`) ; sans
//! lui, celui du dossier de données, et l'a priori de draft est lu dans la base de l'application
//! (`--db`, sinon celle du dossier de données). Avec `--crawl`, il reste à 0, comme le Python.
//! `--save` range le modèle dans `model_artifacts`.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use clap::Parser;
use ls_db::repo::artifacts::{ArtifactRow, insert_artifacts};
use ls_db::{CrawlDb, Db};
use ls_domain::config::winprob::WINPROB_MAX_ROWS;
use ls_model::MatchupMatrix;
use ls_model::game_eval::GameEvaluator;
use ls_model::winprob::draft::game_draft;
use ls_model::winprob::model::{Score, WinModel};
use ls_model::winprob::train::{TrainReport, report};

/// Options de la ligne de commande.
#[derive(Debug, Parser)]
#[command(about = "Entraîne et mesure le modèle de win chance depuis crawl.db")]
struct Args {
    /// `crawl.db` au format Rust ; sans cette option, celui du dossier de données.
    #[arg(long)]
    crawl: Option<PathBuf>,
    /// Base de l'application (draft, `--save`) ; sans cette option, celle du dossier de données.
    #[arg(long)]
    db: Option<PathBuf>,
    /// Range le modèle dans `model_artifacts`.
    #[arg(long)]
    save: bool,
}

/// Ligne de mesure d'un modèle, comme `train.report`.
fn score_line(label: &str, score: Option<Score>) -> String {
    match score {
        Some(r) => format!(
            "  {label:10} Brier {:.4}  écart max par décile {:.1} pts  {}",
            r.brier,
            r.max_gap * 100.0,
            verdict(r),
        ),
        None => format!("  {label:10} aucune image après la minute d'évaluation"),
    }
}

fn verdict(score: Score) -> &'static str {
    if score.accepted {
        "ACCEPTÉ"
    } else {
        "REFUSÉ"
    }
}

/// Les lignes du rapport console, mêmes libellés que `train.report`.
fn report_lines(r: &TrainReport) -> Vec<String> {
    let mut lines = vec![
        format!(
            "Entraînement {} images, validation {} images (parties récentes)",
            r.train_images, r.validation_images
        ),
        score_line("sans l'or", r.without_gold),
        score_line("avec l'or", r.with_gold),
    ];
    if let Some(base) = r.base_rate {
        lines.push(format!(
            "  Référence : taux de victoire bleue constant, Brier {:.4}",
            base * (1.0 - base)
        ));
    }
    lines.push(match r.cross_validation {
        Some(cv) => format!(
            "  Validation croisée à 5 blocs (poolée) : Brier {:.4}  écart max par décile {:.1} pts  {}",
            cv.brier,
            cv.max_gap * 100.0,
            verdict(cv),
        ),
        None => "  Validation croisée à 5 blocs (poolée) : aucune image à mesurer".to_owned(),
    });
    lines.push(format!("Version du modèle : {}", r.model.version()));
    lines
}

/// Ouvre un fichier qui doit exister : `CrawlDb::open` créerait une base vide.
fn existing(path: &Path, what: &str) -> anyhow::Result<()> {
    if !path.exists() {
        bail!("{what} introuvable : {}", path.display());
    }
    Ok(())
}

/// Range le modèle sous le nom `winprob`, versionné par l'instant d'entraînement.
async fn save(db: &Db, model: &WinModel) -> anyhow::Result<String> {
    let now = jiff::Timestamp::now();
    let version = jiff::Timestamp::from_second(now.as_second())?.to_string();
    let row = ArtifactRow {
        name: "winprob".to_owned(),
        version: version.clone(),
        content: model.to_json()?,
        created_ms: now.as_millisecond(),
    };
    let mut tx = db.begin().await?;
    insert_artifacts(&mut tx, &[row]).await?;
    tx.commit().await?;
    Ok(version)
}

async fn run(args: Args) -> anyhow::Result<Vec<String>> {
    let crawl_path = match &args.crawl {
        Some(path) => path.clone(),
        None => CrawlDb::default_path()?,
    };
    existing(&crawl_path, "crawl.db")?;
    let crawl = CrawlDb::open(&crawl_path).await?;
    let db_path = match &args.db {
        Some(path) => path.clone(),
        None => ls_db::default_path()?,
    };
    // Sans `--crawl`, l'a priori de draft vient de la base : l'illisible interrompt, entraîner à
    // draft nulle sans le dire donnerait un poids nul.
    let report = if args.crawl.is_some() {
        report(&crawl, WINPROB_MAX_ROWS, None).await?
    } else {
        existing(&db_path, "base de l'application")?;
        let db = Db::open(&db_path).await?;
        let matrix = MatchupMatrix::load(&db).await?;
        let evaluator = GameEvaluator::load(&db, &matrix).await?;
        let draft_of = |game: &_| game_draft(game, &evaluator, None);
        report(&crawl, WINPROB_MAX_ROWS, Some(&draft_of)).await?
    };
    let mut lines = report_lines(&report);
    if args.save {
        let db = Db::open(&db_path)
            .await
            .context("ouverture de la base pour --save")?;
        let version = save(&db, &report.model).await?;
        lines.push(format!(
            "[OK] Modèle écrit : model_artifacts winprob {version}"
        ));
    }
    Ok(lines)
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    match run(Args::parse()).await {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            std::process::ExitCode::SUCCESS
        }
        Err(err) => {
            println!("[ERREUR] {err:#}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_db::legacy::import_crawl;
    use ls_db::repo::artifacts::list_artifacts;

    use super::*;

    fn crawl_parity() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../tests/fixtures/parity/crawl_parity.db")
    }

    #[tokio::test]
    async fn crawl_sans_draft_puis_save_ecrit_une_ligne() {
        let dir = tempfile::tempdir().unwrap();
        let (crawl, app) = (dir.path().join("crawl.db"), dir.path().join("app.db"));
        let db = CrawlDb::open(&crawl).await.unwrap();
        import_crawl(&crawl_parity(), &db).await.unwrap();
        drop(db);
        let args = |save| Args {
            crawl: Some(crawl.clone()),
            db: Some(app.clone()),
            save,
        };

        let lines = run(args(false)).await.unwrap();
        assert!(lines[0].starts_with("Entraînement 11976 images, validation 2883 images"));
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("Version du modèle : wp-"))
        );
        assert!(!app.exists(), "sans --save, la base n'est pas ouverte");

        let lines = run(args(true)).await.unwrap();
        assert!(lines.last().unwrap().starts_with("[OK] Modèle écrit"));
        let rows = list_artifacts(&Db::open(&app).await.unwrap())
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "winprob");
        assert!(rows[0].content.contains("\"weights\""));
    }

    #[tokio::test]
    async fn crawl_absent_est_une_erreur() {
        let args = Args {
            crawl: Some(PathBuf::from("introuvable/crawl.db")),
            db: None,
            save: false,
        };
        assert!(run(args).await.is_err());
    }
}
