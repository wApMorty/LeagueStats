//! Dépôt du référentiel : champions, postes, matchups, synergies, scores (`0001_reference.sql`).
//!
//! Les `insert_*` écrivent dans une connexion fournie (typiquement une transaction de
//! [`Db::begin`](crate::Db::begin)) ; les `list_*` relisent la base, triées par clé.

use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;

use crate::{Db, DbError};

/// Ligne de `champions`.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct ChampionRow {
    /// Identifiant Riot du champion.
    pub id: i64,
    /// Slug unique (clé `key` du Python).
    pub slug: String,
    /// Nom affiché.
    pub name: String,
    /// Titre optionnel.
    pub title: Option<String>,
}

/// Ligne de `champion_roles` : part d'un champion dans un poste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
pub struct ChampionRoleRow {
    /// Champion concerné.
    pub champion_id: i64,
    /// Poste (`top`, `jungle`, `middle`, `bottom`, `support`).
    pub role: String,
    /// Part du champion dans ce poste.
    pub share: f64,
}

/// Ligne de `matchups` : mesures d'un champion face à un adversaire dans un poste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
pub struct MatchupRow {
    /// Champion mesuré.
    pub champion_id: i64,
    /// Adversaire de voie.
    pub enemy_id: i64,
    /// Poste (`top`, `jungle`, `middle`, `bottom`, `support`).
    pub role: String,
    /// Taux de victoire.
    pub winrate: f64,
    /// Premier delta de winrate.
    pub delta1: f64,
    /// Second delta de winrate.
    pub delta2: f64,
    /// Taux de sélection.
    pub pickrate: f64,
    /// Nombre de parties.
    pub games: i64,
}

/// Ligne de `synergies` : mesures d'un champion avec un allié dans un poste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
pub struct SynergyRow {
    /// Champion mesuré.
    pub champion_id: i64,
    /// Allié de voie.
    pub ally_id: i64,
    /// Poste (`top`, `jungle`, `middle`, `bottom`, `support`).
    pub role: String,
    /// Taux de victoire.
    pub winrate: f64,
    /// Premier delta de winrate.
    pub delta1: f64,
    /// Second delta de winrate.
    pub delta2: f64,
    /// Taux de sélection.
    pub pickrate: f64,
    /// Nombre de parties.
    pub games: i64,
}

/// Ligne de `champion_scores` : scores d'un champion pour un poste ou `all`.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct ChampionScoreRow {
    /// Champion scoré.
    pub champion_id: i64,
    /// Poste, ou `all`.
    pub scope: String,
    /// Moyenne de `delta2`.
    pub avg_delta2: Option<f64>,
    /// Variance.
    pub variance: Option<f64>,
    /// Couverture.
    pub coverage: Option<f64>,
    /// Impact maximal.
    pub peak_impact: Option<f64>,
    /// Volatilité.
    pub volatility: Option<f64>,
    /// Ratio de cible.
    pub target_ratio: Option<f64>,
}

/// Écrit les champions dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_champions(
    conn: &mut SqliteConnection,
    rows: &[ChampionRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO champions (id, slug, name, title) VALUES (?, ?, ?, ?)",
            row.id,
            row.slug,
            row.name,
            row.title,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les champions, triés par identifiant.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_champions(db: &Db) -> Result<Vec<ChampionRow>, DbError> {
    Ok(sqlx::query_as!(
        ChampionRow,
        "SELECT id, slug, name, title FROM champions ORDER BY id"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Écrit les parts de postes dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_champion_roles(
    conn: &mut SqliteConnection,
    rows: &[ChampionRoleRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO champion_roles (champion_id, role, share) VALUES (?, ?, ?)",
            row.champion_id,
            row.role,
            row.share,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les parts de postes, triées par champion puis poste.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_champion_roles(db: &Db) -> Result<Vec<ChampionRoleRow>, DbError> {
    Ok(sqlx::query_as!(
        ChampionRoleRow,
        "SELECT champion_id, role, share FROM champion_roles ORDER BY champion_id, role"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Écrit les matchups dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_matchups(
    conn: &mut SqliteConnection,
    rows: &[MatchupRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO matchups \
             (champion_id, enemy_id, role, winrate, delta1, delta2, pickrate, games) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            row.champion_id,
            row.enemy_id,
            row.role,
            row.winrate,
            row.delta1,
            row.delta2,
            row.pickrate,
            row.games,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les matchups, triés par champion, adversaire puis poste.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_matchups(db: &Db) -> Result<Vec<MatchupRow>, DbError> {
    Ok(sqlx::query_as!(
        MatchupRow,
        "SELECT champion_id, enemy_id, role, winrate, delta1, delta2, pickrate, games \
         FROM matchups ORDER BY champion_id, enemy_id, role"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Écrit les synergies dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_synergies(
    conn: &mut SqliteConnection,
    rows: &[SynergyRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO synergies \
             (champion_id, ally_id, role, winrate, delta1, delta2, pickrate, games) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            row.champion_id,
            row.ally_id,
            row.role,
            row.winrate,
            row.delta1,
            row.delta2,
            row.pickrate,
            row.games,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les synergies, triées par champion, allié puis poste.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_synergies(db: &Db) -> Result<Vec<SynergyRow>, DbError> {
    Ok(sqlx::query_as!(
        SynergyRow,
        "SELECT champion_id, ally_id, role, winrate, delta1, delta2, pickrate, games \
         FROM synergies ORDER BY champion_id, ally_id, role"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Nombre de matchups et de synergies en base (écran Données), sans relire les lignes.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn count_matchups_synergies(db: &Db) -> Result<(i64, i64), DbError> {
    let row = sqlx::query!(
        "SELECT (SELECT COUNT(*) FROM matchups) AS \"matchups!: i64\", \
         (SELECT COUNT(*) FROM synergies) AS \"synergies!: i64\""
    )
    .fetch_one(db.pool())
    .await?;
    Ok((row.matchups, row.synergies))
}

/// Écrit les scores dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_champion_scores(
    conn: &mut SqliteConnection,
    rows: &[ChampionScoreRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO champion_scores \
             (champion_id, scope, avg_delta2, variance, coverage, peak_impact, volatility, target_ratio) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            row.champion_id,
            row.scope,
            row.avg_delta2,
            row.variance,
            row.coverage,
            row.peak_impact,
            row.volatility,
            row.target_ratio,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Remplace tous les scores dans `conn` : table vidée, puis `rows` écrites (une ligne qui n'est plus
/// calculable disparaît). À appeler dans la transaction de l'appelant.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn replace_champion_scores(
    conn: &mut SqliteConnection,
    rows: &[ChampionScoreRow],
) -> Result<(), DbError> {
    sqlx::query!("DELETE FROM champion_scores")
        .execute(&mut *conn)
        .await?;
    insert_champion_scores(conn, rows).await
}

/// Relit les scores, triés par champion puis périmètre.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_champion_scores(db: &Db) -> Result<Vec<ChampionScoreRow>, DbError> {
    Ok(sqlx::query_as!(
        ChampionScoreRow,
        "SELECT champion_id, scope, avg_delta2, variance, coverage, peak_impact, volatility, \
         target_ratio FROM champion_scores ORDER BY champion_id, scope"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Remplace le référentiel scrapé dans `conn` (une transaction, SPEC-63 §4.5) : upsert des
/// champions, suppression des champions absents de `champions` (cascade sur leurs lignes, scores
/// compris), puis postes, matchups et synergies vidés et réécrits. Les scores des champions
/// conservés restent.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn replace_scraped(
    conn: &mut SqliteConnection,
    champions: &[ChampionRow],
    roles: &[ChampionRoleRow],
    matchups: &[MatchupRow],
    synergies: &[SynergyRow],
) -> Result<(), DbError> {
    for row in champions {
        sqlx::query!(
            "INSERT INTO champions (id, slug, name, title) VALUES (?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET slug = excluded.slug, name = excluded.name, \
             title = excluded.title",
            row.id,
            row.slug,
            row.name,
            row.title,
        )
        .execute(&mut *conn)
        .await?;
    }
    let ids: Vec<i64> = champions.iter().map(|row| row.id).collect();
    let ids = serde_json::Value::from(ids).to_string();
    sqlx::query!(
        "DELETE FROM champions WHERE id NOT IN (SELECT value FROM json_each(?))",
        ids
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!("DELETE FROM champion_roles")
        .execute(&mut *conn)
        .await?;
    sqlx::query!("DELETE FROM matchups")
        .execute(&mut *conn)
        .await?;
    sqlx::query!("DELETE FROM synergies")
        .execute(&mut *conn)
        .await?;
    insert_champion_roles(conn, roles).await?;
    insert_matchups(conn, matchups).await?;
    insert_synergies(conn, synergies).await
}
