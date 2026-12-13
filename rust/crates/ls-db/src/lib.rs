//! Base `SQLite` : schéma, migrations `sqlx`, dépôts.
//!
//! Requêtes par les macros `sqlx::query!` vérifiées contre le cache hors ligne `rust/.sqlx/`
//! (SPEC-62 §4.2).

mod crawl;
mod error;
pub mod legacy;
pub mod repo;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use directories::ProjectDirs;
use ls_domain::config::{APP_NAME, DATA_DIR_ENV, DB_FILENAME};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};
use sqlx::{Sqlite, Transaction};

pub use crawl::CrawlDb;
pub use error::DbError;

/// Migrations embarquées (`crates/ls-db/migrations/`).
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Base de l'application : un pool `SQLite` migré, clés étrangères actives.
#[derive(Debug, Clone)]
pub struct Db {
    pool: SqlitePool,
}

impl Db {
    /// Ouvre (et crée au besoin) la base `path`, en WAL, clés étrangères actives, puis applique
    /// les migrations.
    ///
    /// # Errors
    ///
    /// Échec de création du dossier parent, d'ouverture ou de migration.
    pub async fn open(path: &Path) -> Result<Db, DbError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal);
        let pool = SqlitePoolOptions::new().connect_with(options).await?;
        Self::migrated(pool).await
    }

    /// Ouvre une base en mémoire migrée (tests, import à blanc).
    ///
    /// Le pool tient une seule connexion, jamais recyclée : chaque connexion `:memory:` est une
    /// base distincte.
    ///
    /// # Errors
    ///
    /// Échec d'ouverture ou de migration.
    pub async fn open_in_memory() -> Result<Db, DbError> {
        let options = SqliteConnectOptions::from_str("sqlite::memory:")?.foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(options)
            .await?;
        Self::migrated(pool).await
    }

    async fn migrated(pool: SqlitePool) -> Result<Db, DbError> {
        MIGRATOR.run(&pool).await?;
        Ok(Db { pool })
    }

    /// Pool sous-jacent, pour les dépôts.
    #[must_use]
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Ouvre une transaction : les dépôts y écrivent, rien n'est visible avant `commit`.
    ///
    /// `IMMEDIATE` : le verrou d'écriture est pris tout de suite, en attendant son tour. Une
    /// transaction différée qui lit avant d'écrire échouerait sans attendre si une autre connexion a
    /// validé entre-temps (`SQLITE_BUSY_SNAPSHOT`).
    ///
    /// # Errors
    ///
    /// Échec d'acquisition de la connexion.
    pub async fn begin(&self) -> Result<Transaction<'static, Sqlite>, DbError> {
        Ok(self.pool.begin_with("BEGIN IMMEDIATE").await?)
    }

    /// Bruts d'une partie, décompressés ; `None` si la partie n'est pas enregistrée.
    ///
    /// # Errors
    ///
    /// Erreur `sqlx` (lecture), zstd ou UTF-8 invalide à la décompression.
    pub async fn raw_game(&self, id: i64) -> Result<Option<repo::games::RawGame>, DbError> {
        let Some(row) = sqlx::query!(
            "SELECT raw_game, raw_timeline, raw_eog FROM games WHERE id = ?",
            id
        )
        .fetch_optional(&self.pool)
        .await?
        else {
            return Ok(None);
        };
        Ok(Some(repo::games::RawGame {
            game: repo::games::decompress(&row.raw_game)?,
            timeline: row
                .raw_timeline
                .as_deref()
                .map(repo::games::decompress)
                .transpose()?,
            eog: row
                .raw_eog
                .as_deref()
                .map(repo::games::decompress)
                .transpose()?,
        }))
    }
}

/// Chemin de la base : `$LSC_DATA_DIR/leaguestats.db` si la variable est posée, sinon le dossier
/// de données de l'OS (Windows : `%APPDATA%\LeagueStatsCoach\data\`, Linux :
/// `~/.local/share/leaguestatscoach/`).
///
/// # Errors
///
/// [`DbError::NoDataDir`] si l'OS ne fournit aucun dossier de données.
pub fn default_path() -> Result<PathBuf, DbError> {
    default_path_from(std::env::var_os(DATA_DIR_ENV))
}

fn default_path_from(env_dir: Option<OsString>) -> Result<PathBuf, DbError> {
    let dir = match env_dir.filter(|d| !d.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => ProjectDirs::from("", "", APP_NAME)
            .ok_or(DbError::NoDataDir)?
            .data_dir()
            .to_path_buf(),
    };
    Ok(dir.join(DB_FILENAME))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn variable_d_environnement_prioritaire() {
        let dir = std::env::temp_dir().join("lsc");
        let path = default_path_from(Some(dir.clone().into_os_string())).unwrap();
        assert_eq!(path, dir.join("leaguestats.db"));
    }

    #[test]
    fn dossier_de_l_os_sans_variable() {
        let path = default_path_from(None).unwrap();
        assert!(path.ends_with(Path::new("leaguestats.db")));
        assert!(
            path.components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case(APP_NAME)),
            "{}",
            path.display()
        );
        let vide = default_path_from(Some(OsString::new())).unwrap();
        assert_eq!(vide, path);
    }
}
