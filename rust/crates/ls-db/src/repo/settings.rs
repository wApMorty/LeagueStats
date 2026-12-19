//! Dépôt des réglages (`0002_personal.sql`) : `settings` (une seule ligne, `id = 1`) et
//! `strategies`.
//!
//! `insert_settings` écrit la ligne unique ; `list_settings` la relit. `insert_strategies` et
//! `list_strategies` suivent le modèle des autres dépôts, triés par nom.

use ls_domain::config::DEFAULT_SCRAPE_TIER;
use ls_domain::config::client::SCRAPE_TIERS;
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

/// L'ELO du prochain scrape : le réglage s'il est proposé, sinon celui par défaut (`load_scrape_tier`).
///
/// # Errors
///
/// Erreur de la base.
pub async fn read_tier(db: &Db) -> Result<String, DbError> {
    let stored = list_settings(db).await?.and_then(|row| row.scrape_tier);
    Ok(stored
        .filter(|tier| SCRAPE_TIERS.iter().any(|(known, _)| known == tier))
        .unwrap_or_else(|| DEFAULT_SCRAPE_TIER.to_owned()))
}

/// Origine de l'import définitif (« date commit »), si la base en vient (SPEC-69 §4.1).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn imported_from(db: &Db) -> Result<Option<String>, DbError> {
    Ok(
        sqlx::query_scalar!("SELECT imported_from FROM settings WHERE id = 1")
            .fetch_optional(db.pool())
            .await?
            .flatten(),
    )
}

/// Note l'origine de l'import définitif dans `conn`, en créant la ligne de réglages si besoin.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, écriture).
pub async fn set_imported_from_in(conn: &mut SqliteConnection, value: &str) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO settings (id, imported_from) VALUES (1, ?) \
         ON CONFLICT (id) DO UPDATE SET imported_from = excluded.imported_from",
        value
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Mémorise le mode Motion, en créant la ligne de réglages si besoin : les autres colonnes restent
/// vides, ce qui vaut « pas de ligne » pour la boucle (rien d'automatique, stratégie par défaut).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, écriture).
pub async fn set_motion(db: &Db, mode: &str) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO settings (id, motion) VALUES (1, ?) \
         ON CONFLICT (id) DO UPDATE SET motion = excluded.motion",
        mode
    )
    .execute(db.pool())
    .await?;
    Ok(())
}

/// Mémorise la stratégie active, en créant la ligne de réglages si besoin. `name` n'est pas vérifié :
/// une stratégie inconnue vaut celle par défaut à la lecture.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, écriture).
pub async fn set_active_strategy(db: &Db, name: &str) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO settings (id, active_strategy) VALUES (1, ?) \
         ON CONFLICT (id) DO UPDATE SET active_strategy = excluded.active_strategy",
        name
    )
    .execute(db.pool())
    .await?;
    Ok(())
}

/// Mémorise la stratégie active dans `conn` (écran Stratégies : une écriture, une transaction), en créant
/// la ligne de réglages si besoin. `name` n'est pas vérifié.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, écriture).
pub async fn set_active_strategy_in(
    conn: &mut SqliteConnection,
    name: &str,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO settings (id, active_strategy) VALUES (1, ?) \
         ON CONFLICT (id) DO UPDATE SET active_strategy = excluded.active_strategy",
        name
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Mémorise l'ELO du prochain scrape, en créant la ligne de réglages si besoin. `tier` n'est pas vérifié :
/// l'appelant l'a pris dans la liste des ELO proposés.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, écriture).
pub async fn set_scrape_tier(db: &Db, tier: &str) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO settings (id, scrape_tier) VALUES (1, ?) \
         ON CONFLICT (id) DO UPDATE SET scrape_tier = excluded.scrape_tier",
        tier
    )
    .execute(db.pool())
    .await?;
    Ok(())
}

/// Mémorise le poste de l'écran Méta du poste, en créant la ligne de réglages si besoin. `role` est l'un
/// des cinq postes : la base refuse tout autre (`CHECK`).
///
/// # Errors
///
/// Erreur `sqlx` (poste inconnu, connexion, écriture).
pub async fn set_meta_role(db: &Db, role: &str) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO settings (id, meta_role) VALUES (1, ?) \
         ON CONFLICT (id) DO UPDATE SET meta_role = excluded.meta_role",
        role
    )
    .execute(db.pool())
    .await?;
    Ok(())
}

/// Mémorise le pool par défaut (`None` : aucun), dans `conn`, en créant la ligne de réglages si besoin.
///
/// # Errors
///
/// Erreur `sqlx` (pool inconnu, connexion).
pub async fn set_active_pool(
    conn: &mut SqliteConnection,
    pool_id: Option<i64>,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO settings (id, active_pool_id) VALUES (1, ?) \
         ON CONFLICT (id) DO UPDATE SET active_pool_id = excluded.active_pool_id",
        pool_id
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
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

/// Remplace les poids et le mode de la stratégie `row.name`, dans `conn` ; rien si elle n'existe pas.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, écriture).
pub async fn update_strategy(
    conn: &mut SqliteConnection,
    row: &StrategyRow,
) -> Result<(), DbError> {
    sqlx::query!(
        "UPDATE strategies SET force = ?, duel = ?, other = ?, synergy = ?, mastery = ?, search = ? \
         WHERE name = ?",
        row.force,
        row.duel,
        row.other,
        row.synergy,
        row.mastery,
        row.search,
        row.name,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Supprime la stratégie `name`, dans `conn` ; rien si elle n'existe pas.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, écriture).
pub async fn delete_strategy(conn: &mut SqliteConnection, name: &str) -> Result<(), DbError> {
    sqlx::query!("DELETE FROM strategies WHERE name = ?", name)
        .execute(&mut *conn)
        .await?;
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn set_motion_cree_la_ligne_puis_la_met_a_jour_sans_toucher_au_reste() {
        let db = Db::open_in_memory().await.unwrap();
        assert_eq!(list_settings(&db).await.unwrap(), None);
        set_motion(&db, "reduit").await.unwrap();
        let row = list_settings(&db).await.unwrap().unwrap();
        assert_eq!(row.motion.as_deref(), Some("reduit"));
        assert_eq!((row.auto_hover, row.active_strategy), (None, None));

        let mut tx = db.begin().await.unwrap();
        sqlx::query!("UPDATE settings SET auto_hover = 1")
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        set_motion(&db, "complet").await.unwrap();
        set_active_strategy(&db, "Simple").await.unwrap();
        let row = list_settings(&db).await.unwrap().unwrap();
        assert_eq!(row.motion.as_deref(), Some("complet"));
        assert_eq!(row.active_strategy.as_deref(), Some("Simple"));
        assert_eq!(row.auto_hover, Some(true));
    }

    #[tokio::test]
    async fn set_scrape_tier_cree_la_ligne_puis_la_met_a_jour_sans_toucher_au_reste() {
        let db = Db::open_in_memory().await.unwrap();
        set_scrape_tier(&db, "diamond_plus").await.unwrap();
        let row = list_settings(&db).await.unwrap().unwrap();
        assert_eq!(row.scrape_tier.as_deref(), Some("diamond_plus"));
        assert_eq!((row.motion, row.active_strategy), (None, None));

        set_motion(&db, "reduit").await.unwrap();
        set_scrape_tier(&db, "all").await.unwrap();
        let row = list_settings(&db).await.unwrap().unwrap();
        assert_eq!(row.scrape_tier.as_deref(), Some("all"));
        assert_eq!(row.motion.as_deref(), Some("reduit"));
    }

    #[tokio::test]
    async fn set_meta_role_cree_la_ligne_puis_la_met_a_jour_sans_toucher_au_reste() {
        let db = Db::open_in_memory().await.unwrap();
        set_meta_role(&db, "support").await.unwrap();
        let row = list_settings(&db).await.unwrap().unwrap();
        assert_eq!(row.meta_role.as_deref(), Some("support"));
        set_motion(&db, "reduit").await.unwrap();
        set_meta_role(&db, "top").await.unwrap();
        let row = list_settings(&db).await.unwrap().unwrap();
        assert_eq!(row.meta_role.as_deref(), Some("top"));
        assert_eq!(row.motion.as_deref(), Some("reduit"));
        assert!(set_meta_role(&db, "mid").await.is_err());
    }

    #[tokio::test]
    async fn une_strategie_se_cree_se_regle_et_se_supprime_avec_le_reglage_actif() {
        let db = Db::open_in_memory().await.unwrap();
        let row = |name: &str, force: f64, search: bool| StrategyRow {
            name: name.to_owned(),
            force,
            duel: 1.0,
            other: 1.0,
            synergy: 0.5,
            mastery: 1.0,
            search,
        };
        let mut tx = db.begin().await.unwrap();
        insert_strategies(
            &mut tx,
            &[row("Mienne", 1.0, false), row("Autre", 2.0, true)],
        )
        .await
        .unwrap();
        update_strategy(&mut tx, &row("Mienne", 2.5, true))
            .await
            .unwrap();
        update_strategy(&mut tx, &row("Absente", 3.0, true))
            .await
            .unwrap();
        set_active_strategy_in(&mut tx, "Mienne").await.unwrap();
        tx.commit().await.unwrap();
        let rows = list_strategies(&db).await.unwrap();
        assert_eq!(rows, [row("Autre", 2.0, true), row("Mienne", 2.5, true)]);
        let active = list_settings(&db).await.unwrap().unwrap().active_strategy;
        assert_eq!(active.as_deref(), Some("Mienne"));

        let mut tx = db.begin().await.unwrap();
        delete_strategy(&mut tx, "Mienne").await.unwrap();
        delete_strategy(&mut tx, "Mienne").await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            list_strategies(&db).await.unwrap(),
            [row("Autre", 2.0, true)]
        );
    }
}
