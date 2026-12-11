//! Base du crawl (`crawl.db`) : parties tierces lues, joueurs à visiter, historiques classés
//! (SPEC-64 §4.3). Cache recalculable, séparé de la base de l'application et de ses migrations.

use std::path::{Path, PathBuf};
use std::str::FromStr;

use ls_domain::config::winprob::CRAWL_DB_FILENAME;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};
use sqlx::{Sqlite, Transaction};

use crate::DbError;

/// Migrations embarquées (`crates/ls-db/migrations_crawl/`).
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations_crawl");

/// Base du crawl : un pool `SQLite` migré.
#[derive(Debug, Clone)]
pub struct CrawlDb {
    pool: SqlitePool,
}

impl CrawlDb {
    /// Ouvre (et crée au besoin) la base `path`, en WAL, puis applique les migrations.
    ///
    /// # Errors
    ///
    /// [`DbError::PythonCrawl`] si `path` est un `crawl.db` du Python (à importer par
    /// `import-legacy --crawl`), sans y avoir écrit ; échec de création du dossier parent,
    /// d'ouverture ou de migration.
    pub async fn open(path: &Path) -> Result<CrawlDb, DbError> {
        if path.is_file() && crate::legacy::is_python_crawl(path).await? {
            return Err(DbError::PythonCrawl(path.to_path_buf()));
        }
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal);
        let pool = SqlitePoolOptions::new().connect_with(options).await?;
        Self::migrated(pool).await
    }

    /// Ouvre une base en mémoire migrée (tests, import à blanc). Le pool tient une seule
    /// connexion, jamais recyclée : chaque connexion `:memory:` est une base distincte.
    ///
    /// # Errors
    ///
    /// Échec d'ouverture ou de migration.
    pub async fn open_in_memory() -> Result<CrawlDb, DbError> {
        let options = SqliteConnectOptions::from_str("sqlite::memory:")?;
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(options)
            .await?;
        Self::migrated(pool).await
    }

    async fn migrated(pool: SqlitePool) -> Result<CrawlDb, DbError> {
        MIGRATOR.run(&pool).await?;
        Ok(CrawlDb { pool })
    }

    /// Chemin de `crawl.db` : à côté de la base de l'application, dans le dossier de données.
    ///
    /// # Errors
    ///
    /// [`DbError::NoDataDir`] si l'OS ne fournit aucun dossier de données.
    pub fn default_path() -> Result<PathBuf, DbError> {
        Ok(crate::default_path()?.with_file_name(CRAWL_DB_FILENAME))
    }

    /// Pool sous-jacent, pour les dépôts.
    #[must_use]
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Ouvre une transaction : les dépôts y écrivent, rien n'est visible avant `commit`.
    ///
    /// # Errors
    ///
    /// Échec d'acquisition de la connexion.
    pub async fn begin(&self) -> Result<Transaction<'static, Sqlite>, DbError> {
        Ok(self.pool.begin().await?)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn chemin_a_cote_de_la_base_de_l_application() {
        let path = CrawlDb::default_path().unwrap();
        assert!(path.ends_with(Path::new("crawl.db")));
        assert_eq!(
            path.parent(),
            crate::default_path().unwrap().parent(),
            "{}",
            path.display()
        );
    }
}
