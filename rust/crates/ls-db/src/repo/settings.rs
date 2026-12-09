//! Dépôt des réglages (`0002_personal.sql`) : `settings` (une seule ligne, `id = 1`) et
//! `strategies`.
//!
//! `insert_settings` écrit la ligne unique ; `list_settings` la relit. `insert_strategies` et
//! `list_strategies` suivent le modèle des autres dépôts, triés par nom.

use sqlx::SqliteConnection;

use crate::{Db, DbError};

/// Ligne de `settings` : préférences de l'utilisateur. Tous les champs sauf `id` sont facultatifs.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct SettingsRow {
    /// Toujours 1 (contrainte `CHECK (id = 1)`).
    pub id: i64,
    /// Choix de champion au survol automatique.
    pub auto_hover: Option<bool>,
    /// Acceptation automatique de la file.
    pub auto_accept_queue: Option<bool>,
    /// Ban au survol automatique.
    pub auto_ban_hover: Option<bool>,
    /// Pool actif, si un pool est choisi.
    pub active_pool_id: Option<i64>,
    /// Mode de mouvement de la liste (`complet`…).
    pub motion: Option<String>,
    /// Stratégie active (« Arbre » est intégrée au code).
    pub active_strategy: Option<String>,
    /// Poste de référence du méta.
    pub meta_role: Option<String>,
    /// Palier de scrape choisi.
    pub scrape_tier: Option<String>,
}

/// Ligne de `strategies` : pondérations d'une stratégie de draft.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct StrategyRow {
    /// Nom de la stratégie.
    pub name: String,
    /// Poids de la force.
    pub force: f64,
    /// Poids du duel.
    pub duel: f64,
    /// Poids des autres critères.
    pub other: f64,
    /// Poids de la synergie.
    pub synergy: f64,
    /// Poids de la maîtrise.
    pub mastery: f64,
    /// Recherche combinatoire activée.
    pub search: bool,
}

/// Écrit la ligne de réglages dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_settings(
    conn: &mut SqliteConnection,
    row: &SettingsRow,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO settings (id, auto_hover, auto_accept_queue, auto_ban_hover, active_pool_id, \
         motion, active_strategy, meta_role, scrape_tier) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        row.id,
        row.auto_hover,
        row.auto_accept_queue,
        row.auto_ban_hover,
        row.active_pool_id,
        row.motion,
        row.active_strategy,
        row.meta_role,
        row.scrape_tier,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Relit les réglages ; `None` tant qu'aucune ligne n'a été écrite.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_settings(db: &Db) -> Result<Option<SettingsRow>, DbError> {
    Ok(sqlx::query_as!(
        SettingsRow,
        "SELECT id, auto_hover AS \"auto_hover: bool\", auto_accept_queue AS \"auto_accept_queue: bool\", \
         auto_ban_hover AS \"auto_ban_hover: bool\", active_pool_id, motion, active_strategy, meta_role, \
         scrape_tier FROM settings"
    )
    .fetch_optional(db.pool())
    .await?)
}

/// Écrit les stratégies dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_strategies(
    conn: &mut SqliteConnection,
    rows: &[StrategyRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO strategies (name, force, duel, other, synergy, mastery, search) \
             VALUES (?, ?, ?, ?, ?, ?, ?)",
            row.name,
            row.force,
            row.duel,
            row.other,
            row.synergy,
            row.mastery,
            row.search,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les stratégies, triées par nom.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_strategies(db: &Db) -> Result<Vec<StrategyRow>, DbError> {
    Ok(sqlx::query_as!(
        StrategyRow,
        "SELECT name, force, duel, other, synergy, mastery, search AS \"search: bool\" \
         FROM strategies ORDER BY name"
    )
    .fetch_all(db.pool())
    .await?)
}
