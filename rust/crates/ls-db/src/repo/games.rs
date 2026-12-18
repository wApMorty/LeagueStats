//! Dépôt des parties (`0002_personal.sql`) : métadonnées par `GameRow`, bruts compressés en zstd
//! par `RawGame`.
//!
//! `list_games` ne lit jamais les bruts ; les lire passe par [`Db::raw_game`](crate::Db::raw_game).

use std::collections::BTreeSet;

use ls_domain::config::RAW_ZSTD_LEVEL;
use sqlx::SqliteConnection;

use crate::{Db, DbError};

/// Ligne de `games`, sans les bruts.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct GameRow {
    /// Identifiant de partie Riot.
    pub id: i64,
    /// Compte joueur de la partie.
    pub account_id: i64,
    /// File de jeu.
    pub queue_id: i64,
    /// Création de la partie, en ms depuis l'époque Unix (UTC).
    pub created_ms: i64,
    /// Durée en secondes, si connue.
    pub duration_s: Option<i64>,
    /// Participant du joueur dans la partie, si connu.
    pub participant_id: Option<i64>,
    /// Capture de la partie, en ms depuis l'époque Unix (UTC).
    pub captured_ms: i64,
}

/// Bruts d'une partie, tels que le Python les stocke (JSON en texte).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawGame {
    /// Détail de la partie.
    pub game: String,
    /// Timeline, si capturée.
    pub timeline: Option<String>,
    /// Fin de partie, si capturée.
    pub eog: Option<String>,
}

/// Compresse un brut en zstd au niveau du référentiel.
pub(crate) fn compress(text: &str) -> Result<Vec<u8>, DbError> {
    zstd::stream::encode_all(text.as_bytes(), RAW_ZSTD_LEVEL).map_err(DbError::Zstd)
}

/// Décompresse un brut zstd ; un contenu qui n'est pas de l'UTF-8 est une erreur.
pub(crate) fn decompress(blob: &[u8]) -> Result<String, DbError> {
    let bytes = zstd::stream::decode_all(blob).map_err(DbError::Zstd)?;
    String::from_utf8(bytes).map_err(|_| {
        DbError::Zstd(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "brut non UTF-8",
        ))
    })
}

/// Écrit les parties et leurs bruts compressés dans `conn`.
///
/// # Errors
///
/// Erreur de compression, ou erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_games(
    conn: &mut SqliteConnection,
    rows: &[(GameRow, RawGame)],
) -> Result<(), DbError> {
    for (row, raw) in rows {
        let game = compress(&raw.game)?;
        let timeline = raw.timeline.as_deref().map(compress).transpose()?;
        let eog = raw.eog.as_deref().map(compress).transpose()?;
        sqlx::query!(
            "INSERT INTO games \
             (id, account_id, queue_id, created_ms, duration_s, participant_id, captured_ms, \
              raw_game, raw_timeline, raw_eog) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            row.id,
            row.account_id,
            row.queue_id,
            row.created_ms,
            row.duration_s,
            row.participant_id,
            row.captured_ms,
            game,
            timeline,
            eog,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les parties, sans les bruts, triées par identifiant.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_games(db: &Db) -> Result<Vec<GameRow>, DbError> {
    Ok(sqlx::query_as!(
        GameRow,
        "SELECT id, account_id, queue_id, created_ms, duration_s, participant_id, captured_ms \
         FROM games ORDER BY id"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Ligne de `accounts` : un compte joueur, identifié par son `puuid`.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct AccountRow {
    /// Identifiant local du compte.
    pub id: i64,
    /// `puuid` Riot, unique.
    pub puuid: String,
}

/// Écrit les comptes dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_accounts(
    conn: &mut SqliteConnection,
    rows: &[AccountRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO accounts (id, puuid) VALUES (?, ?)",
            row.id,
            row.puuid,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les comptes, triés par identifiant.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_accounts(db: &Db) -> Result<Vec<AccountRow>, DbError> {
    Ok(
        sqlx::query_as!(AccountRow, "SELECT id, puuid FROM accounts ORDER BY id")
            .fetch_all(db.pool())
            .await?,
    )
}

/// Ligne de `game_metrics` : métriques d'un participant dans une partie.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct GameMetricRow {
    /// Partie.
    pub game_id: i64,
    /// Participant dans la partie.
    pub participant_id: i64,
    /// Nom de la métrique.
    pub metric: String,
    /// Vrai pour le joueur suivi.
    pub is_player: bool,
    /// Poste, si connu.
    pub role: Option<String>,
    /// Champion joué, si connu.
    pub champion_id: Option<i64>,
    /// Valeur mesurée.
    pub value: f64,
    /// Moyenne de la norme.
    pub norm_mean: Option<f64>,
    /// Écart-type de la norme.
    pub norm_sd: Option<f64>,
    /// Effectif de la norme.
    pub norm_n: Option<i64>,
    /// Z-score face à la norme.
    pub z_norm: Option<f64>,
    /// Valeur objectif.
    pub objective_value: Option<f64>,
    /// Écart-type de l'objectif.
    pub objective_sd: Option<f64>,
    /// Source de l'objectif.
    pub objective_source: Option<String>,
    /// Z-score face à l'objectif.
    pub z_objective: Option<f64>,
    /// Version de la grille de normes.
    pub grid_version: Option<i64>,
}

/// Écrit les métriques de parties dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_game_metrics(
    conn: &mut SqliteConnection,
    rows: &[GameMetricRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO game_metrics \
             (game_id, participant_id, metric, is_player, role, champion_id, value, norm_mean, \
              norm_sd, norm_n, z_norm, objective_value, objective_sd, objective_source, z_objective, \
              grid_version) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            row.game_id,
            row.participant_id,
            row.metric,
            row.is_player,
            row.role,
            row.champion_id,
            row.value,
            row.norm_mean,
            row.norm_sd,
            row.norm_n,
            row.z_norm,
            row.objective_value,
            row.objective_sd,
            row.objective_source,
            row.z_objective,
            row.grid_version,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les métriques, triées par partie, participant puis métrique.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_game_metrics(db: &Db) -> Result<Vec<GameMetricRow>, DbError> {
    Ok(sqlx::query_as!(
        GameMetricRow,
        "SELECT game_id, participant_id, metric, is_player AS \"is_player: bool\", role, champion_id, value, norm_mean, \
         norm_sd, norm_n, z_norm, objective_value, objective_sd, objective_source, z_objective, \
         grid_version FROM game_metrics ORDER BY game_id, participant_id, metric"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Ligne de `game_impacts` : variation de probabilité à un événement d'une partie.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct GameImpactRow {
    /// Partie.
    pub game_id: i64,
    /// Participant concerné.
    pub participant_id: i64,
    /// Instant de l'événement, en ms de partie.
    pub event_ms: i64,
    /// Type d'événement.
    pub event_type: String,
    /// Variation de probabilité de victoire.
    pub delta_p: f64,
    /// Version du modèle.
    pub model_version: String,
}

/// Écrit les impacts dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_game_impacts(
    conn: &mut SqliteConnection,
    rows: &[GameImpactRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO game_impacts \
             (game_id, participant_id, event_ms, event_type, delta_p, model_version) \
             VALUES (?, ?, ?, ?, ?, ?)",
            row.game_id,
            row.participant_id,
            row.event_ms,
            row.event_type,
            row.delta_p,
            row.model_version,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les impacts, triés par partie puis instant.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_game_impacts(db: &Db) -> Result<Vec<GameImpactRow>, DbError> {
    Ok(sqlx::query_as!(
        GameImpactRow,
        "SELECT game_id, participant_id, event_ms, event_type, delta_p, model_version \
         FROM game_impacts ORDER BY game_id, event_ms, participant_id"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Compte local du joueur `puuid`, créé au besoin.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, écriture).
pub async fn upsert_account(db: &Db, puuid: &str) -> Result<i64, DbError> {
    if let Some(row) = sqlx::query!("SELECT id FROM accounts WHERE puuid = ?", puuid)
        .fetch_optional(db.pool())
        .await?
    {
        return Ok(row.id);
    }
    // Deux tâches peuvent créer le même compte : le conflit garde la ligne et rend son identifiant.
    let row = sqlx::query!(
        "INSERT INTO accounts (puuid) VALUES (?) \
         ON CONFLICT(puuid) DO UPDATE SET puuid = excluded.puuid RETURNING id",
        puuid
    )
    .fetch_one(db.pool())
    .await?;
    Ok(row.id)
}

/// Identifiants des parties déjà capturées (`get_captured_game_ids`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn captured_ids(db: &Db) -> Result<BTreeSet<i64>, DbError> {
    Ok(sqlx::query_scalar!("SELECT id FROM games")
        .fetch_all(db.pool())
        .await?
        .into_iter()
        .collect())
}

/// Écrit une partie capturée ; `false` si elle l'était déjà (`insert_game_record`,
/// `INSERT OR IGNORE`).
///
/// # Errors
///
/// Erreur de compression, ou erreur `sqlx` (compte inconnu, connexion).
pub async fn insert_game_if_absent(db: &Db, row: &GameRow, raw: &RawGame) -> Result<bool, DbError> {
    let mut tx = db.begin().await?;
    let known = sqlx::query_scalar!("SELECT id FROM games WHERE id = ?", row.id)
        .fetch_optional(&mut *tx)
        .await?
        .is_some();
    if known {
        return Ok(false);
    }
    insert_games(&mut tx, &[(row.clone(), raw.clone())]).await?;
    tx.commit().await?;
    Ok(true)
}

/// Une partie récente : son identifiant et le participant du joueur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentGame {
    /// Identifiant de partie Riot.
    pub id: i64,
    /// Participant du joueur dans la partie, si connu.
    pub participant_id: Option<i64>,
}

/// Les `limit` dernières parties capturées, la plus récente d'abord (`get_recent_games`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn recent_games(db: &Db, limit: i64) -> Result<Vec<RecentGame>, DbError> {
    Ok(sqlx::query_as!(
        RecentGame,
        "SELECT id, participant_id FROM games ORDER BY created_ms DESC, id DESC LIMIT ?",
        limit
    )
    .fetch_all(db.pool())
    .await?)
}

/// Une partie capturée telle que les écrans Parties et Post-game la lisent : ses métadonnées et ses
/// bruts décompressés.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedGame {
    /// Identifiant de partie Riot.
    pub id: i64,
    /// File de jeu.
    pub queue_id: i64,
    /// Création de la partie, en ms depuis l'époque Unix (UTC).
    pub created_ms: i64,
    /// Durée en secondes, si connue.
    pub duration_s: Option<i64>,
    /// Participant du joueur dans la partie, si connu.
    pub participant_id: Option<i64>,
    /// Détail de la partie (JSON).
    pub game: String,
    /// Timeline (JSON) ; `None` si elle n'a pas été capturée, ou si la lecture ne la demandait pas.
    pub timeline: Option<String>,
}

/// Les `limit` dernières parties du compte `account_id` (`None` : tous les comptes), la plus récente
/// d'abord, avec le brut de la partie mais sans sa timeline (`CoachingRepository.recent_games`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture), zstd ou UTF-8 invalide à la décompression.
pub async fn captured_games(
    db: &Db,
    account_id: Option<i64>,
    limit: i64,
) -> Result<Vec<CapturedGame>, DbError> {
    let rows = sqlx::query!(
        "SELECT id, queue_id, created_ms, duration_s, participant_id, raw_game FROM games \
         WHERE (? IS NULL OR account_id = ?) ORDER BY created_ms DESC, id DESC LIMIT ?",
        account_id,
        account_id,
        limit
    )
    .fetch_all(db.pool())
    .await?;
    rows.into_iter()
        .map(|r| {
            Ok(CapturedGame {
                id: r.id,
                queue_id: r.queue_id,
                created_ms: r.created_ms,
                duration_s: r.duration_s,
                participant_id: r.participant_id,
                game: decompress(&r.raw_game)?,
                timeline: None,
            })
        })
        .collect()
}

/// Une partie capturée avec son brut et sa timeline ; `None` si elle est inconnue
/// (`CoachingRepository.game_record`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture), zstd ou UTF-8 invalide à la décompression.
pub async fn captured_game(db: &Db, id: i64) -> Result<Option<CapturedGame>, DbError> {
    let Some(r) = sqlx::query!(
        "SELECT id, queue_id, created_ms, duration_s, participant_id, raw_game, raw_timeline \
         FROM games WHERE id = ?",
        id
    )
    .fetch_optional(db.pool())
    .await?
    else {
        return Ok(None);
    };
    Ok(Some(CapturedGame {
        id: r.id,
        queue_id: r.queue_id,
        created_ms: r.created_ms,
        duration_s: r.duration_s,
        participant_id: r.participant_id,
        game: decompress(&r.raw_game)?,
        timeline: r.raw_timeline.as_deref().map(decompress).transpose()?,
    }))
}

/// L'identifiant de la dernière partie du compte `account_id` (`None` : tous les comptes)
/// (`CoachingRepository.latest_game_id`).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn latest_game_id(db: &Db, account_id: Option<i64>) -> Result<Option<i64>, DbError> {
    Ok(sqlx::query_scalar!(
        "SELECT id FROM games WHERE (? IS NULL OR account_id = ?) \
         ORDER BY created_ms DESC, id DESC LIMIT 1",
        account_id,
        account_id
    )
    .fetch_optional(db.pool())
    .await?)
}
