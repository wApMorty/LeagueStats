//! Dépôt des pools de champions (`0002_personal.sql`) : `pools`, `pool_champions`, `role_pools`,
//! `pool_exclusions`, `pool_swipes`.
//!
//! Les `insert_*` écrivent dans une connexion fournie ; les `list_*` relisent la base, triées par
//! clé.

use sqlx::SqliteConnection;

use crate::{Db, DbError};

/// Ligne de `pools` : un pool nommé.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct PoolRow {
    /// Identifiant du pool.
    pub id: i64,
    /// Nom unique.
    pub name: String,
    /// Poste du pool, si le pool en a un.
    pub role: Option<String>,
    /// Description libre.
    pub description: Option<String>,
}

/// Ligne de `pool_champions` : un champion d'un pool, à une position.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct PoolChampionRow {
    /// Pool concerné.
    pub pool_id: i64,
    /// Position du champion dans la liste du pool.
    pub position: i64,
    /// Champion du pool.
    pub champion_id: i64,
}

/// Ligne de `role_pools` : pool actif pour un poste.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct RolePoolRow {
    /// Poste.
    pub role: String,
    /// Pool utilisé pour ce poste.
    pub pool_id: i64,
}

/// Ligne de `pool_exclusions` : champion exclu d'un poste.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct PoolExclusionRow {
    /// Poste.
    pub role: String,
    /// Champion exclu.
    pub champion_id: i64,
}

/// Ligne de `pool_swipes` : champion écarté au swipe d'un poste.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct PoolSwipeRow {
    /// Poste.
    pub role: String,
    /// Champion écarté.
    pub champion_id: i64,
    /// Version des données au moment du swipe, en ms depuis l'époque Unix (UTC).
    pub data_version_ms: i64,
}

/// Écrit les pools dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_pools(conn: &mut SqliteConnection, rows: &[PoolRow]) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO pools (id, name, role, description) VALUES (?, ?, ?, ?)",
            row.id,
            row.name,
            row.role,
            row.description,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les pools, triés par identifiant.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_pools(db: &Db) -> Result<Vec<PoolRow>, DbError> {
    Ok(sqlx::query_as!(
        PoolRow,
        "SELECT id, name, role, description FROM pools ORDER BY id"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Écrit les champions de pools dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_pool_champions(
    conn: &mut SqliteConnection,
    rows: &[PoolChampionRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO pool_champions (pool_id, position, champion_id) VALUES (?, ?, ?)",
            row.pool_id,
            row.position,
            row.champion_id,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les champions de pools, triés par pool puis position.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_pool_champions(db: &Db) -> Result<Vec<PoolChampionRow>, DbError> {
    Ok(sqlx::query_as!(
        PoolChampionRow,
        "SELECT pool_id, position, champion_id FROM pool_champions ORDER BY pool_id, position"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Écrit les pools actifs par poste dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_role_pools(
    conn: &mut SqliteConnection,
    rows: &[RolePoolRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO role_pools (role, pool_id) VALUES (?, ?)",
            row.role,
            row.pool_id,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les pools actifs par poste, triés par poste.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_role_pools(db: &Db) -> Result<Vec<RolePoolRow>, DbError> {
    Ok(sqlx::query_as!(
        RolePoolRow,
        "SELECT role, pool_id FROM role_pools ORDER BY role"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Écrit les exclusions dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_pool_exclusions(
    conn: &mut SqliteConnection,
    rows: &[PoolExclusionRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO pool_exclusions (role, champion_id) VALUES (?, ?)",
            row.role,
            row.champion_id,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les exclusions, triées par poste puis champion.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_pool_exclusions(db: &Db) -> Result<Vec<PoolExclusionRow>, DbError> {
    Ok(sqlx::query_as!(
        PoolExclusionRow,
        "SELECT role, champion_id FROM pool_exclusions ORDER BY role, champion_id"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Écrit les swipes dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_pool_swipes(
    conn: &mut SqliteConnection,
    rows: &[PoolSwipeRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO pool_swipes (role, champion_id, data_version_ms) VALUES (?, ?, ?)",
            row.role,
            row.champion_id,
            row.data_version_ms,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les swipes, triés par poste puis champion.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_pool_swipes(db: &Db) -> Result<Vec<PoolSwipeRow>, DbError> {
    Ok(sqlx::query_as!(
        PoolSwipeRow,
        "SELECT role, champion_id, data_version_ms FROM pool_swipes ORDER BY role, champion_id"
    )
    .fetch_all(db.pool())
    .await?)
}
