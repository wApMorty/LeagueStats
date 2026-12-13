//! Dépôt du cache des bans par pool (`0005_pool_bans.sql`) : `pool_bans`.

use sqlx::SqliteConnection;

use crate::{Db, DbError};

/// Ligne de `pool_bans` : une menace contre un pool.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolBanRow {
    /// Rang de la menace dans le pool, à partir de 1 (la pire).
    pub rank: i64,
    /// Champion à bannir.
    pub champion_id: i64,
    /// Menace : points de winrate gagnés sur 100 parties en le bannissant.
    pub score: f64,
    /// Meilleure réponse du pool face à lui.
    pub best_response_champion: i64,
    /// Valeur de cette réponse, en points au-dessus de la moyenne du poste.
    pub best_response_value: f64,
    /// Champions du pool qui ont des données face à lui.
    pub matchups_count: i64,
}

/// Remplace les bans de `pool_id` par `rows`, dans une transaction : `DELETE` du pool puis
/// insertions. `computed_ms` : date du calcul, en ms depuis l'époque Unix (UTC).
///
/// # Errors
///
/// Erreur `sqlx` (pool inconnu, rang en double, connexion) ; rien n'est écrit dans ce cas.
pub async fn replace_pool_bans(
    db: &Db,
    pool_id: i64,
    rows: &[PoolBanRow],
    computed_ms: i64,
) -> Result<(), DbError> {
    let mut tx = db.begin().await?;
    sqlx::query!("DELETE FROM pool_bans WHERE pool_id = ?", pool_id)
        .execute(&mut *tx)
        .await?;
    for row in rows {
        sqlx::query!(
            "INSERT INTO pool_bans (pool_id, rank, champion_id, score, best_response_champion, \
             best_response_value, matchups_count, computed_ms) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            pool_id,
            row.rank,
            row.champion_id,
            row.score,
            row.best_response_champion,
            row.best_response_value,
            row.matchups_count,
            computed_ms,
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Efface les bans en cache de `pool_id`, dans `conn` : la draft les recalcule à la volée.
///
/// # Errors
///
/// Erreur `sqlx` (connexion).
pub async fn clear_pool_bans(conn: &mut SqliteConnection, pool_id: i64) -> Result<(), DbError> {
    sqlx::query!("DELETE FROM pool_bans WHERE pool_id = ?", pool_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Les `limit` premières menaces de `pool_id`, la pire d'abord.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_pool_bans(db: &Db, pool_id: i64, limit: i64) -> Result<Vec<PoolBanRow>, DbError> {
    Ok(sqlx::query_as!(
        PoolBanRow,
        "SELECT rank, champion_id, score, best_response_champion, best_response_value, \
         matchups_count FROM pool_bans WHERE pool_id = ? ORDER BY rank LIMIT ?",
        pool_id,
        limit,
    )
    .fetch_all(db.pool())
    .await?)
}
