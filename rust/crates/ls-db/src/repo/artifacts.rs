//! Dépôt des artefacts du modèle (`0002_personal.sql`) : `model_artifacts`.
//!
//! `insert_artifacts` écrit dans une connexion fournie ; `list_artifacts` relit par clé.

use sqlx::SqliteConnection;

use crate::{Db, DbError};

/// Ligne de `model_artifacts` : un fichier de modèle ou de calibration, en JSON.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct ArtifactRow {
    /// Nom de l'artefact (`winprob` ou `calibration`).
    pub name: String,
    /// Version de l'artefact.
    pub version: String,
    /// Contenu JSON, validé par `json_valid`.
    pub content: String,
    /// Création, en ms depuis l'époque Unix (UTC).
    pub created_ms: i64,
}

/// Écrit les artefacts dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_artifacts(
    conn: &mut SqliteConnection,
    rows: &[ArtifactRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO model_artifacts (name, version, content, created_ms) VALUES (?, ?, ?, ?)",
            row.name,
            row.version,
            row.content,
            row.created_ms,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les artefacts, triés par nom puis version.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_artifacts(db: &Db) -> Result<Vec<ArtifactRow>, DbError> {
    Ok(sqlx::query_as!(
        ArtifactRow,
        "SELECT name, version, content, created_ms FROM model_artifacts ORDER BY name, version"
    )
    .fetch_all(db.pool())
    .await?)
}

/// Le dernier artefact `name` écrit, s'il y en a un.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn latest_artifact(db: &Db, name: &str) -> Result<Option<ArtifactRow>, DbError> {
    Ok(sqlx::query_as!(
        ArtifactRow,
        "SELECT name, version, content, created_ms FROM model_artifacts WHERE name = ? \
         ORDER BY created_ms DESC, version DESC LIMIT 1",
        name
    )
    .fetch_optional(db.pool())
    .await?)
}
