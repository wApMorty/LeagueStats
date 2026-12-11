//! Dépôt des valeurs dérivées (`0004_derived_values.sql`) : une valeur JSON par clé de
//! [`DerivedKey`], réécrite après chaque scrape (SPEC-64 §4.3).

use sqlx::SqliteConnection;

use crate::{Db, DbError};

/// Clé d'une valeur dérivée (liste fermée, miroir du `CHECK` de la table).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DerivedKey {
    /// Demi-poids du shrink des paires, par table (`db_meta.shrink_k_*` du Python).
    ShrinkK,
    /// Ligne principale de l'ordre de pick (`db_meta.pick_order`).
    PickOrder,
    /// Indices par poste calculés sur le crawl (`db_meta` de `lane_indices`).
    LaneIndices,
}

impl DerivedKey {
    /// Chaîne stockée en base.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            DerivedKey::ShrinkK => "shrink_k",
            DerivedKey::PickOrder => "pick_order",
            DerivedKey::LaneIndices => "lane_indices",
        }
    }
}

/// Valeur dérivée relue : JSON et date de calcul.
#[derive(Debug, Clone, PartialEq)]
pub struct DerivedValue {
    /// Valeur JSON.
    pub value: serde_json::Value,
    /// Date de calcul, en ms depuis l'époque Unix (UTC).
    pub computed_ms: i64,
}

/// Écrit (ou remplace) la valeur de `key` dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, contrainte violée).
pub async fn put_derived(
    conn: &mut SqliteConnection,
    key: DerivedKey,
    value: &serde_json::Value,
    computed_ms: i64,
) -> Result<(), DbError> {
    let key = key.as_str();
    let value = value.to_string();
    sqlx::query!(
        "INSERT INTO derived_values (key, value, computed_ms) VALUES (?, ?, ?) \
         ON CONFLICT (key) DO UPDATE SET value = excluded.value, computed_ms = excluded.computed_ms",
        key,
        value,
        computed_ms,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Relit la valeur de `key` ; `None` si elle n'a jamais été calculée.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture) ou JSON illisible.
pub async fn get_derived(db: &Db, key: DerivedKey) -> Result<Option<DerivedValue>, DbError> {
    let key = key.as_str();
    let Some(row) = sqlx::query!(
        "SELECT value, computed_ms FROM derived_values WHERE key = ?",
        key
    )
    .fetch_optional(db.pool())
    .await?
    else {
        return Ok(None);
    };
    Ok(Some(DerivedValue {
        value: serde_json::from_str(&row.value)?,
        computed_ms: row.computed_ms,
    }))
}
