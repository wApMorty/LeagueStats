//! Import des tables SQL de la base Python (`data/db.db`, Alembic head `c4e9a1f7b2d3`) vers la
//! base Rust (SPEC-62 §4.5). Lecture contrôlée dans `source`, conversion pure dans `convert`,
//! écriture dans une transaction unique, rapport dans `report`.
//!
//! Seul module de `ls-db` autorisé à exécuter du SQL à l'exécution (`sqlx::query_as`).

mod convert;
mod crawl;
mod games;
mod json;
mod report;
mod source;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub use convert::{Picks, parse_timestamp_ms, split_picks};
pub use crawl::import_crawl;
pub(crate) use crawl::is_python_crawl;
pub use games::{PersonalGame, read_personal_games};
pub use report::{ImportReport, TableReport};

use sqlx::{Sqlite, SqliteConnection};

use crate::DbError;
use crate::repo::artifacts::insert_artifacts;
use crate::repo::coaching::{insert_coaching_goals, insert_game_findings, insert_goal_verdicts};
use crate::repo::games::{insert_accounts, insert_game_impacts, insert_game_metrics, insert_games};
use crate::repo::plans::insert_game_plans;
use crate::repo::pools::{
    insert_pool_champions, insert_pool_exclusions, insert_pool_swipes, insert_pools,
    insert_role_pools,
};
use crate::repo::predictions::{insert_prediction_picks, insert_predictions};
use crate::repo::ranks::insert_rank_snapshots;
use crate::repo::reference::{
    insert_champion_roles, insert_champion_scores, insert_champions, insert_matchups,
    insert_synergies, list_champions,
};
use crate::repo::settings::{insert_settings, insert_strategies, set_imported_from_in};
use crate::{CrawlDb, Db};
use convert::Converted;
use json::JsonRows;
use source::SourceRows;

/// Erreur d'import : source refusée, valeur illisible, ou destination non vide.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    /// Erreur `sqlx` sur la source ou la destination.
    #[error("sqlx : {0}")]
    Sqlx(#[from] sqlx::Error),
    /// Erreur de la base de destination.
    #[error("base : {0}")]
    Db(#[from] DbError),
    /// `alembic_version` de la source ne vaut pas l'Alembic head attendu.
    #[error("alembic_version « {found} » : attendu c4e9a1f7b2d3")]
    AlembicMismatch {
        /// Versions trouvées dans la source.
        found: String,
    },
    /// Colonne attendue absente d'une table de la source.
    #[error("colonne {column} absente de la table {table}")]
    MissingColumn {
        /// Table de la source.
        table: &'static str,
        /// Colonne manquante.
        column: &'static str,
    },
    /// La destination n'est pas vide pour le périmètre importé.
    #[error("destination non vide : la table {table} contient déjà des lignes")]
    DestinationNotEmpty {
        /// Table non vide.
        table: &'static str,
    },
    /// Périmètre personnel sans référentiel, ni dans la source ni dans la destination.
    #[error(
        "référentiel absent : importer le référentiel avec les données personnelles, ou le \
         importer d'abord"
    )]
    ReferenceMissing,
    /// Horodatage illisible.
    #[error("{table} {key} : horodatage illisible « {value} »")]
    BadTimestamp {
        /// Table de la source.
        table: &'static str,
        /// Clé de la ligne.
        key: String,
        /// Valeur refusée.
        value: String,
    },
    /// Liste CSV qui ne fait pas exactement cinq éléments valides.
    #[error("{table} {key} : liste CSV invalide « {value} »")]
    BadCsv {
        /// Table de la source.
        table: &'static str,
        /// Clé de la ligne.
        key: String,
        /// Valeur refusée.
        value: String,
    },
    /// Valeur hors du domaine attendu (poste inconnu, NULL là où une valeur est requise).
    #[error("{table} {key} : valeur invalide « {value} »")]
    BadValue {
        /// Table de la source.
        table: &'static str,
        /// Clé de la ligne.
        key: String,
        /// Valeur refusée.
        value: String,
    },
    /// Lecture d'un fichier impossible (ou `--model` absent).
    #[error("entrée-sortie sur {path} : {source}")]
    Io {
        /// Fichier concerné.
        path: PathBuf,
        /// Erreur d'entrée-sortie.
        #[source]
        source: std::io::Error,
    },
    /// JSON invalide, ou champ requis absent.
    #[error("JSON {path} : {source}")]
    Json {
        /// Fichier concerné.
        path: PathBuf,
        /// Erreur de désérialisation.
        #[source]
        source: serde_json::Error,
    },
}

/// Source de l'import : la base Python à lire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacySource {
    /// Chemin de `db.db`, ouvert en lecture seule.
    pub db: PathBuf,
    /// Dossier des JSON personnels (`champion_pools.json`, `user_prefs.json`, `calibration.json`).
    pub json_dir: Option<PathBuf>,
    /// Modèle `winprob_model.json`, artefact `winprob`.
    pub model: Option<PathBuf>,
}

/// Périmètre d'un import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scope {
    /// Référentiel : `champions`, `champion_roles`, `matchups`, `synergies`, `champion_scores`.
    pub reference: bool,
    /// Données personnelles : comptes, parties, prédictions, rangs, coaching, plans.
    pub personal: bool,
}

/// Tables du référentiel vides exigées dans la destination, avec leur compte.
const REFERENCE_COUNTS: &[(&str, &str)] = &[
    ("champions", "SELECT count(*) FROM champions"),
    ("champion_roles", "SELECT count(*) FROM champion_roles"),
    ("matchups", "SELECT count(*) FROM matchups"),
    ("synergies", "SELECT count(*) FROM synergies"),
    ("champion_scores", "SELECT count(*) FROM champion_scores"),
];

/// Tables personnelles vides exigées dans la destination, avec leur compte.
const PERSONAL_COUNTS: &[(&str, &str)] = &[
    ("accounts", "SELECT count(*) FROM accounts"),
    ("games", "SELECT count(*) FROM games"),
    ("predictions", "SELECT count(*) FROM predictions"),
    ("prediction_picks", "SELECT count(*) FROM prediction_picks"),
    ("rank_snapshots", "SELECT count(*) FROM rank_snapshots"),
    ("coaching_goals", "SELECT count(*) FROM coaching_goals"),
    ("goal_verdicts", "SELECT count(*) FROM goal_verdicts"),
    ("game_findings", "SELECT count(*) FROM game_findings"),
    ("game_metrics", "SELECT count(*) FROM game_metrics"),
    ("game_impacts", "SELECT count(*) FROM game_impacts"),
    ("game_plans", "SELECT count(*) FROM game_plans"),
    ("pools", "SELECT count(*) FROM pools"),
    ("pool_champions", "SELECT count(*) FROM pool_champions"),
    ("settings", "SELECT count(*) FROM settings"),
    ("role_pools", "SELECT count(*) FROM role_pools"),
    ("strategies", "SELECT count(*) FROM strategies"),
    ("pool_exclusions", "SELECT count(*) FROM pool_exclusions"),
    ("pool_swipes", "SELECT count(*) FROM pool_swipes"),
    ("model_artifacts", "SELECT count(*) FROM model_artifacts"),
];

/// Importe le périmètre `scope` de `src` dans `dst`, en une seule transaction : une erreur
/// n'écrit rien.
///
/// # Errors
///
/// [`ImportError::AlembicMismatch`], [`ImportError::MissingColumn`] (source),
/// [`ImportError::BadTimestamp`], [`ImportError::BadCsv`], [`ImportError::BadValue`] (valeurs),
/// [`ImportError::DestinationNotEmpty`], [`ImportError::ReferenceMissing`], ou erreur `sqlx` ou de
/// la base de destination.
pub async fn import(
    src: &LegacySource,
    dst: &Db,
    scope: Scope,
) -> Result<ImportReport, ImportError> {
    import_noting(src, dst, scope, None).await
}

/// Import définitif (SPEC-69 §4.1) : `db.db` et ses JSON en entier dans `dst`, origine
/// `imported_from` (« date commit ») notée dans la même transaction, puis `crawl` dans `crawl_dst`.
///
/// Les deux destinations doivent être vides : la base du crawl est vérifiée avant toute écriture,
/// la base principale dans sa transaction. Relancer échoue donc sans rien écrire.
///
/// # Errors
///
/// Celles de [`import`] et de [`import_crawl`]. Une erreur de la source du crawl, après l'écriture
/// de la base principale, laisse celle-ci importée : relancer avec `--crawl` seul.
// ponytail: deux fichiers, pas de transaction commune ; ATTACH si l'échec du crawl devient courant.
pub async fn import_final(
    src: &LegacySource,
    crawl: &Path,
    dst: &Db,
    crawl_dst: &CrawlDb,
    imported_from: &str,
) -> Result<(ImportReport, ImportReport), ImportError> {
    {
        let mut conn = crawl_dst.pool().acquire().await?;
        crawl::check_empty(&mut conn).await?;
    }
    let scope = Scope {
        reference: true,
        personal: true,
    };
    let main = import_noting(src, dst, scope, Some(imported_from)).await?;
    let crawled = import_crawl(crawl, crawl_dst).await?;
    Ok((main, crawled))
}

/// [`import`], avec l'origine de l'import définitif notée dans la même transaction.
async fn import_noting(
    src: &LegacySource,
    dst: &Db,
    scope: Scope,
    imported_from: Option<&str>,
) -> Result<ImportReport, ImportError> {
    let started = Instant::now();
    let pool = source::open(&src.db).await?;
    source::check_alembic(&pool).await?;
    let mut rows = source::read(&pool, scope).await?;
    let converted = convert::convert(&mut rows, scope)?;
    let slugs = champion_slugs(dst, scope, &converted).await?;
    let mut report = ImportReport::default();
    let json = json::read(src, &slugs, scope, &mut report)?;

    let mut tx = dst.begin().await?;
    let conn: &mut SqliteConnection = &mut tx;
    check_destination(conn, scope, &converted).await?;
    write_reference(conn, &rows, &converted, scope, &mut report).await?;
    write_personal(conn, &rows, &converted, scope, &mut report).await?;
    write_json(conn, &json, scope, &mut report).await?;
    if let Some(origin) = imported_from {
        set_imported_from_in(conn, origin).await?;
    }
    if scope.personal {
        report.raw_bytes_before = converted.raw_bytes_before;
        report.raw_bytes_after = raw_bytes_stored(conn).await?;
    }
    tx.commit().await?;
    report.duration = started.elapsed();
    Ok(report)
}

/// `champions.slug` → `ChampionId` pour les noms des JSON : table issue du référentiel importé
/// (même passe), sinon lue dans la destination avant la transaction. Vide hors périmètre personnel.
async fn champion_slugs(
    dst: &Db,
    scope: Scope,
    converted: &Converted,
) -> Result<BTreeMap<String, i64>, ImportError> {
    if !scope.personal {
        return Ok(BTreeMap::new());
    }
    if scope.reference {
        return Ok(converted
            .champions
            .iter()
            .map(|c| (c.slug.clone(), c.id))
            .collect());
    }
    Ok(list_champions(dst)
        .await?
        .into_iter()
        .map(|c| (c.slug, c.id))
        .collect())
}

/// Écrit les tables issues des JSON, après les tables SQL (clés étrangères vers `pools`).
async fn write_json(
    conn: &mut SqliteConnection,
    json: &JsonRows,
    scope: Scope,
    report: &mut ImportReport,
) -> Result<(), ImportError> {
    if !scope.personal {
        return Ok(());
    }
    let read = |table: &str| json.read.get(table).copied().unwrap_or(0);
    insert_pools(conn, &json.pools).await?;
    report.table("pools", read("pools"), json.pools.len());
    insert_pool_champions(conn, &json.pool_champions).await?;
    report.table(
        "pool_champions",
        read("pool_champions"),
        json.pool_champions.len(),
    );
    insert_role_pools(conn, &json.role_pools).await?;
    report.table("role_pools", read("role_pools"), json.role_pools.len());
    insert_pool_exclusions(conn, &json.pool_exclusions).await?;
    report.table(
        "pool_exclusions",
        read("pool_exclusions"),
        json.pool_exclusions.len(),
    );
    insert_pool_swipes(conn, &json.pool_swipes).await?;
    report.table("pool_swipes", read("pool_swipes"), json.pool_swipes.len());
    if let Some(settings) = &json.settings {
        insert_settings(conn, settings).await?;
    }
    report.table(
        "settings",
        read("settings"),
        usize::from(json.settings.is_some()),
    );
    insert_strategies(conn, &json.strategies).await?;
    report.table("strategies", read("strategies"), json.strategies.len());
    insert_artifacts(conn, &json.artifacts).await?;
    report.table(
        "model_artifacts",
        read("model_artifacts"),
        json.artifacts.len(),
    );
    Ok(())
}

async fn count(conn: &mut SqliteConnection, sql: &'static str) -> Result<i64, ImportError> {
    Ok(sqlx::query_scalar::<Sqlite, i64>(sql)
        .fetch_one(&mut *conn)
        .await?)
}

/// Refuse une destination non vide, et un périmètre personnel sans référentiel.
async fn check_destination(
    conn: &mut SqliteConnection,
    scope: Scope,
    converted: &Converted,
) -> Result<(), ImportError> {
    let mut checks: Vec<&[(&str, &str)]> = Vec::new();
    if scope.reference {
        checks.push(REFERENCE_COUNTS);
    }
    if scope.personal {
        checks.push(PERSONAL_COUNTS);
    }
    for list in checks {
        for &(table, sql) in list {
            if count(conn, sql).await? > 0 {
                return Err(ImportError::DestinationNotEmpty { table });
            }
        }
    }
    if scope.personal {
        let in_source = scope.reference && !converted.champions.is_empty();
        if !in_source && count(conn, "SELECT count(*) FROM champions").await? == 0 {
            return Err(ImportError::ReferenceMissing);
        }
    }
    Ok(())
}

async fn write_reference(
    conn: &mut SqliteConnection,
    src: &SourceRows,
    out: &Converted,
    scope: Scope,
    report: &mut ImportReport,
) -> Result<(), ImportError> {
    if !scope.reference {
        return Ok(());
    }
    insert_champions(conn, &out.champions).await?;
    report.table("champions", src.champions.len(), out.champions.len());
    insert_champion_roles(conn, &out.champion_roles).await?;
    report.table(
        "champion_roles",
        src.champion_lanes.len(),
        out.champion_roles.len(),
    );
    insert_matchups(conn, &out.matchups).await?;
    report.table("matchups", src.matchups.len(), out.matchups.len());
    insert_synergies(conn, &out.synergies).await?;
    report.table("synergies", src.synergies.len(), out.synergies.len());
    insert_champion_scores(conn, &out.champion_scores).await?;
    report.table(
        "champion_scores",
        src.champion_scores.len(),
        out.champion_scores.len(),
    );
    Ok(())
}

async fn write_personal(
    conn: &mut SqliteConnection,
    src: &SourceRows,
    out: &Converted,
    scope: Scope,
    report: &mut ImportReport,
) -> Result<(), ImportError> {
    if !scope.personal {
        return Ok(());
    }
    insert_accounts(conn, &out.accounts).await?;
    report.table("accounts", out.accounts.len(), out.accounts.len());
    insert_games(conn, &out.games).await?;
    report.table("games", src.game_records.len(), out.games.len());
    insert_predictions(conn, &out.predictions).await?;
    report.table("predictions", src.predictions.len(), out.predictions.len());
    insert_prediction_picks(conn, &out.prediction_picks).await?;
    report.table(
        "prediction_picks",
        out.prediction_picks.len(),
        out.prediction_picks.len(),
    );
    insert_rank_snapshots(conn, &out.rank_snapshots).await?;
    report.table(
        "rank_snapshots",
        src.rank_snapshots.len(),
        out.rank_snapshots.len(),
    );
    insert_coaching_goals(conn, &out.coaching_goals).await?;
    report.table(
        "coaching_goals",
        src.coaching_goals.len(),
        out.coaching_goals.len(),
    );
    insert_goal_verdicts(conn, &out.goal_verdicts).await?;
    report.table(
        "goal_verdicts",
        src.goal_verdicts.len(),
        out.goal_verdicts.len(),
    );
    insert_game_findings(conn, &out.game_findings).await?;
    report.table(
        "game_findings",
        src.game_findings.len(),
        out.game_findings.len(),
    );
    insert_game_metrics(conn, &out.game_metrics).await?;
    report.table(
        "game_metrics",
        src.game_metrics.len(),
        out.game_metrics.len(),
    );
    insert_game_impacts(conn, &out.game_impacts).await?;
    report.table(
        "game_impacts",
        src.game_impact.len(),
        out.game_impacts.len(),
    );
    insert_game_plans(conn, &out.game_plans).await?;
    report.table("game_plans", src.game_plans.len(), out.game_plans.len());
    Ok(())
}

/// Octets des bruts stockés, après compression (lus dans la transaction, avant commit).
async fn raw_bytes_stored(conn: &mut SqliteConnection) -> Result<u64, ImportError> {
    let total = sqlx::query_scalar::<Sqlite, i64>(
        "SELECT COALESCE(SUM(length(raw_game)), 0) + COALESCE(SUM(length(raw_timeline)), 0) \
         + COALESCE(SUM(length(raw_eog)), 0) FROM games",
    )
    .fetch_one(&mut *conn)
    .await?;
    Ok(u64::try_from(total).unwrap_or(0))
}
