//! Lecteur des parties enregistrées (`game_records`) d'une base Python, en lecture seule
//! (SPEC-64 tâche 335).
//!
//! Contrairement à [`import`](super::import), il ne lit que cette table et ne demande ni
//! `captured_utc` ni les autres tables personnelles : l'extrait de parité (`parity.db`) n'en porte
//! pas. Réutilisé par les tests de parité de `ls-model`.

use std::path::Path;

use sqlx::{FromRow, Sqlite};

use super::ImportError;
use super::source::{check_alembic, open};

/// Colonnes de `game_records` lues, dans l'ordre de [`SQL_PERSONAL_GAMES`].
const COLUMNS: [&str; 9] = [
    "game_id",
    "queue_id",
    "game_creation_utc",
    "duration_s",
    "player_participant_id",
    "raw_game",
    "raw_timeline",
    "raw_eog",
    "puuid",
];

const SQL_PERSONAL_GAMES: &str = "SELECT game_id, queue_id, game_creation_utc, duration_s, \
     player_participant_id, raw_game, raw_timeline, raw_eog, puuid \
     FROM game_records ORDER BY game_creation_utc, game_id";

/// Partie enregistrée de la base Python, bruts en texte JSON.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct PersonalGame {
    /// Identifiant de partie Riot.
    pub game_id: i64,
    /// File de jeu.
    pub queue_id: i64,
    /// Création de la partie (texte UTC).
    pub game_creation_utc: String,
    /// Durée en secondes, si connue.
    pub duration_s: Option<i64>,
    /// Participant du joueur, si connu.
    pub player_participant_id: Option<i64>,
    /// Détail de la partie (JSON).
    pub raw_game: String,
    /// Timeline (JSON), si capturée.
    pub raw_timeline: Option<String>,
    /// Écran de fin (JSON), si capturé.
    pub raw_eog: Option<String>,
    /// `puuid` du joueur, si connu.
    pub puuid: Option<String>,
}

/// Lit les parties de `game_records` dans la base Python `path`, ouverte en lecture seule, de la
/// plus ancienne à la plus récente. `captured_utc` et les autres tables ne sont pas lues.
///
/// # Errors
///
/// [`ImportError::AlembicMismatch`] pour un `alembic_version` inattendu,
/// [`ImportError::MissingColumn`] si `game_records` (ou l'une de ses colonnes lues) est absente,
/// erreur `sqlx` sinon.
pub async fn read_personal_games(path: &Path) -> Result<Vec<PersonalGame>, ImportError> {
    let pool = open(path).await?;
    check_alembic(&pool).await?;
    let present =
        sqlx::query_scalar::<Sqlite, String>("SELECT name FROM pragma_table_info('game_records')")
            .fetch_all(&pool)
            .await?;
    if let Some(column) = COLUMNS.iter().find(|c| !present.iter().any(|p| p == *c)) {
        return Err(ImportError::MissingColumn {
            table: "game_records",
            column,
        });
    }
    let games = sqlx::query_as::<Sqlite, PersonalGame>(SQL_PERSONAL_GAMES)
        .fetch_all(&pool)
        .await?;
    pool.close().await;
    Ok(games)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    use super::*;

    /// Base Python minimale : `game_records` créée par `create` (sans `captured_utc`).
    async fn source(dir: &Path, create: &'static str) -> std::path::PathBuf {
        let path = dir.join("python.db");
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true);
        let pool = SqlitePoolOptions::new()
            .connect_with(options)
            .await
            .unwrap();
        sqlx::query::<Sqlite>(create).execute(&pool).await.unwrap();
        pool.close().await;
        path
    }

    const FULL: &str = "CREATE TABLE game_records (game_id INTEGER, queue_id INTEGER, game_creation_utc TEXT, \
        duration_s INTEGER, player_participant_id INTEGER, raw_game TEXT, raw_timeline TEXT, \
        raw_eog TEXT, puuid TEXT)";

    async fn insert(path: &Path, rows: &[(i64, &str)]) {
        let options = SqliteConnectOptions::new().filename(path);
        let pool = SqlitePoolOptions::new()
            .connect_with(options)
            .await
            .unwrap();
        for (id, created) in rows {
            sqlx::query::<Sqlite>(
                "INSERT INTO game_records VALUES (?, 420, ?, 1800, 3, '{\"a\":1}', NULL, NULL, 'p1')",
            )
            .bind(id)
            .bind(created)
            .execute(&pool)
            .await
            .unwrap();
        }
        pool.close().await;
    }

    #[tokio::test]
    async fn reads_games_without_captured_utc_oldest_first() {
        let dir = tempfile::tempdir().unwrap();
        let path = source(dir.path(), FULL).await;
        insert(
            &path,
            &[(2, "2026-02-01 00:00:00"), (1, "2026-03-01 00:00:00")],
        )
        .await;
        let games = read_personal_games(&path).await.unwrap();
        let ids: Vec<i64> = games.iter().map(|g| g.game_id).collect();
        assert_eq!(ids, [2, 1]);
        assert_eq!(games[0].raw_game, "{\"a\":1}");
        assert_eq!(games[0].raw_timeline, None);
        assert_eq!(games[0].puuid.as_deref(), Some("p1"));
    }

    #[tokio::test]
    async fn missing_read_column_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = source(
            dir.path(),
            "CREATE TABLE game_records (game_id INTEGER, queue_id INTEGER)",
        )
        .await;
        let error = read_personal_games(&path).await.unwrap_err();
        assert!(
            matches!(
                error,
                ImportError::MissingColumn {
                    column: "game_creation_utc",
                    ..
                }
            ),
            "{error:?}"
        );
    }
}
