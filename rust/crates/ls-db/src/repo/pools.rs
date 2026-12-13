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

/// Crée un pool vide dans `conn` ; rend son identifiant.
///
/// # Errors
///
/// Erreur `sqlx` (nom déjà pris, connexion).
pub async fn create_pool(
    conn: &mut SqliteConnection,
    name: &str,
    role: Option<&str>,
    description: Option<&str>,
) -> Result<i64, DbError> {
    let done = sqlx::query!(
        "INSERT INTO pools (name, role, description) VALUES (?, ?, ?)",
        name,
        role,
        description,
    )
    .execute(&mut *conn)
    .await?;
    Ok(done.last_insert_rowid())
}

/// Supprime un pool de `conn` avec ses champions, ses bans en cache et ses désignations de poste ; le
/// pool par défaut des réglages s'efface s'il le désignait.
///
/// # Errors
///
/// Erreur `sqlx` (connexion).
pub async fn delete_pool(conn: &mut SqliteConnection, pool_id: i64) -> Result<(), DbError> {
    sqlx::query!("DELETE FROM pools WHERE id = ?", pool_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Ajoute un champion en dernier du pool, dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (champion déjà dans le pool, connexion).
pub async fn append_pool_champion(
    conn: &mut SqliteConnection,
    pool_id: i64,
    champion_id: i64,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO pool_champions (pool_id, position, champion_id) \
         SELECT ?, COALESCE(MAX(position) + 1, 0), ? FROM pool_champions WHERE pool_id = ?",
        pool_id,
        champion_id,
        pool_id,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Retire un champion du pool, dans `conn` ; l'ordre des autres est conservé.
///
/// # Errors
///
/// Erreur `sqlx` (connexion).
pub async fn remove_pool_champion(
    conn: &mut SqliteConnection,
    pool_id: i64,
    champion_id: i64,
) -> Result<(), DbError> {
    sqlx::query!(
        "DELETE FROM pool_champions WHERE pool_id = ? AND champion_id = ?",
        pool_id,
        champion_id,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Désigne `pool_id` pour le poste `role`, ou retire la désignation (`None`), dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (poste ou pool inconnu, connexion).
pub async fn set_role_pool(
    conn: &mut SqliteConnection,
    role: &str,
    pool_id: Option<i64>,
) -> Result<(), DbError> {
    match pool_id {
        Some(pool_id) => {
            sqlx::query!(
                "INSERT INTO role_pools (role, pool_id) VALUES (?, ?) \
                 ON CONFLICT (role) DO UPDATE SET pool_id = excluded.pool_id",
                role,
                pool_id,
            )
            .execute(&mut *conn)
            .await?;
        }
        None => {
            sqlx::query!("DELETE FROM role_pools WHERE role = ?", role)
                .execute(&mut *conn)
                .await?;
        }
    }
    Ok(())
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::repo::pool_bans::{PoolBanRow, clear_pool_bans, list_pool_bans, replace_pool_bans};
    use crate::repo::settings::{list_settings, set_active_pool};

    #[tokio::test]
    async fn un_pool_se_cree_se_remplit_se_designe_puis_se_supprime_avec_tout_ce_qui_en_depend() {
        let db = Db::open_in_memory().await.unwrap();
        let mut tx = db.begin().await.unwrap();
        let id = create_pool(&mut tx, "Mon pool", Some("top"), None)
            .await
            .unwrap();
        for champion in [30, 10, 20] {
            append_pool_champion(&mut tx, id, champion).await.unwrap();
        }
        // Un doublon est refusé par la base.
        assert!(append_pool_champion(&mut tx, id, 10).await.is_err());
        remove_pool_champion(&mut tx, id, 10).await.unwrap();
        append_pool_champion(&mut tx, id, 40).await.unwrap();
        set_role_pool(&mut tx, "top", Some(id)).await.unwrap();
        set_active_pool(&mut tx, Some(id)).await.unwrap();
        tx.commit().await.unwrap();

        let champions: Vec<i64> = list_pool_champions(&db)
            .await
            .unwrap()
            .iter()
            .map(|row| row.champion_id)
            .collect();
        assert_eq!(champions, [30, 20, 40], "l'ordre du pool est conservé");
        assert_eq!(list_role_pools(&db).await.unwrap().len(), 1);
        let active = list_settings(&db).await.unwrap().unwrap().active_pool_id;
        assert_eq!(active, Some(id));

        let mut tx = db.begin().await.unwrap();
        set_role_pool(&mut tx, "top", None).await.unwrap();
        assert!(
            set_role_pool(&mut tx, "nulle part", Some(id))
                .await
                .is_err()
        );
        tx.commit().await.unwrap();
        assert!(list_role_pools(&db).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn supprimer_un_pool_efface_ses_champions_ses_bans_son_poste_et_le_pool_par_defaut() {
        let db = Db::open_in_memory().await.unwrap();
        let mut tx = db.begin().await.unwrap();
        let id = create_pool(&mut tx, "Mon pool", None, Some("Une description"))
            .await
            .unwrap();
        assert!(create_pool(&mut tx, "Mon pool", None, None).await.is_err());
        append_pool_champion(&mut tx, id, 1).await.unwrap();
        set_role_pool(&mut tx, "middle", Some(id)).await.unwrap();
        set_active_pool(&mut tx, Some(id)).await.unwrap();
        tx.commit().await.unwrap();
        let ban = PoolBanRow {
            rank: 1,
            champion_id: 7,
            score: 1.5,
            best_response_champion: 1,
            best_response_value: 0.5,
            matchups_count: 3,
        };
        replace_pool_bans(&db, id, &[ban], 0).await.unwrap();
        assert_eq!(list_pool_bans(&db, id, 5).await.unwrap().len(), 1);

        let mut tx = db.begin().await.unwrap();
        clear_pool_bans(&mut tx, id).await.unwrap();
        tx.commit().await.unwrap();
        assert!(list_pool_bans(&db, id, 5).await.unwrap().is_empty());

        let mut tx = db.begin().await.unwrap();
        delete_pool(&mut tx, id).await.unwrap();
        tx.commit().await.unwrap();
        assert!(list_pools(&db).await.unwrap().is_empty());
        assert!(list_pool_champions(&db).await.unwrap().is_empty());
        assert!(list_role_pools(&db).await.unwrap().is_empty());
        let active = list_settings(&db).await.unwrap().unwrap().active_pool_id;
        assert_eq!(active, None);
    }
}
