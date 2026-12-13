//! Dépôt des plans de partie (`0002_personal.sql`) : `game_plans`.
//!
//! `insert_game_plans` écrit dans une connexion fournie ; `list_game_plans` relit par clé.
//! `get_game_plan`, `upsert_game_plan` et `delete_game_plan` sont ceux de l'écran Plans de jeu.

use sqlx::SqliteConnection;

use crate::{Db, DbError};

/// Ligne de `game_plans` : plan de matchup (`opponent_id` 0 = plan général).
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct GamePlanRow {
    /// Identifiant du plan.
    pub id: i64,
    /// Champion joué.
    pub champion_id: i64,
    /// Poste.
    pub role: String,
    /// Adversaire de voie, 0 pour un plan général.
    pub opponent_id: i64,
    /// Identité du champion.
    pub identity: Option<String>,
    /// Pics de puissance.
    pub power_spikes: Option<String>,
    /// Première priorité (`moi`, `lui` ou `egal`).
    pub prio_1: Option<String>,
    /// Deuxième priorité.
    pub prio_2: Option<String>,
    /// Troisième priorité.
    pub prio_3: Option<String>,
    /// Note sur les priorités.
    pub prio_note: Option<String>,
    /// Gestion des vagues.
    pub wave_plan: Option<String>,
    /// Note sur les vagues.
    pub wave_note: Option<String>,
    /// Menaces.
    pub threats: Option<String>,
    /// Milieu de partie.
    pub mid_game: Option<String>,
    /// Source du plan.
    pub source: Option<String>,
    /// Dernière mise à jour, en ms depuis l'époque Unix (UTC).
    pub updated_ms: i64,
}

/// Écrit les plans dans `conn`.
///
/// # Errors
///
/// Erreur `sqlx` (contrainte violée, connexion).
pub async fn insert_game_plans(
    conn: &mut SqliteConnection,
    rows: &[GamePlanRow],
) -> Result<(), DbError> {
    for row in rows {
        sqlx::query!(
            "INSERT INTO game_plans \
             (id, champion_id, role, opponent_id, identity, power_spikes, prio_1, prio_2, prio_3, \
              prio_note, wave_plan, wave_note, threats, mid_game, source, updated_ms) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            row.id,
            row.champion_id,
            row.role,
            row.opponent_id,
            row.identity,
            row.power_spikes,
            row.prio_1,
            row.prio_2,
            row.prio_3,
            row.prio_note,
            row.wave_plan,
            row.wave_note,
            row.threats,
            row.mid_game,
            row.source,
            row.updated_ms,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Relit les plans, triés par champion, poste puis adversaire.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_game_plans(db: &Db) -> Result<Vec<GamePlanRow>, DbError> {
    Ok(sqlx::query_as!(
        GamePlanRow,
        "SELECT id, champion_id, role, opponent_id, identity, power_spikes, prio_1, prio_2, prio_3, \
         prio_note, wave_plan, wave_note, threats, mid_game, source, updated_ms \
         FROM game_plans ORDER BY champion_id, role, opponent_id"
    )
    .fetch_all(db.pool())
    .await?)
}

/// La fiche (champion, poste, adversaire), lue dans `conn` ; `None` si elle n'existe pas.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn get_game_plan(
    conn: &mut SqliteConnection,
    champion_id: i64,
    role: &str,
    opponent_id: i64,
) -> Result<Option<GamePlanRow>, DbError> {
    Ok(sqlx::query_as!(
        GamePlanRow,
        "SELECT id, champion_id, role, opponent_id, identity, power_spikes, prio_1, prio_2, prio_3, \
         prio_note, wave_plan, wave_note, threats, mid_game, source, updated_ms \
         FROM game_plans WHERE champion_id = ? AND role = ? AND opponent_id = ?",
        champion_id,
        role,
        opponent_id
    )
    .fetch_optional(&mut *conn)
    .await?)
}

/// Crée la fiche, ou remplace la fiche de même (champion, poste, adversaire) : `id` est ignoré, la base
/// le donne. Une prio, une vague ou un poste hors de la liste est refusé par la base.
///
/// # Errors
///
/// Erreur `sqlx` (valeur refusée par un `CHECK`, connexion).
pub async fn upsert_game_plan(
    conn: &mut SqliteConnection,
    row: &GamePlanRow,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO game_plans \
         (champion_id, role, opponent_id, identity, power_spikes, prio_1, prio_2, prio_3, \
          prio_note, wave_plan, wave_note, threats, mid_game, source, updated_ms) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT (champion_id, role, opponent_id) DO UPDATE SET identity = excluded.identity, \
          power_spikes = excluded.power_spikes, prio_1 = excluded.prio_1, prio_2 = excluded.prio_2, \
          prio_3 = excluded.prio_3, prio_note = excluded.prio_note, wave_plan = excluded.wave_plan, \
          wave_note = excluded.wave_note, threats = excluded.threats, mid_game = excluded.mid_game, \
          source = excluded.source, updated_ms = excluded.updated_ms",
        row.champion_id,
        row.role,
        row.opponent_id,
        row.identity,
        row.power_spikes,
        row.prio_1,
        row.prio_2,
        row.prio_3,
        row.prio_note,
        row.wave_plan,
        row.wave_note,
        row.threats,
        row.mid_game,
        row.source,
        row.updated_ms,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Supprime la fiche (champion, poste, adversaire) ; rien si elle n'existe pas.
///
/// # Errors
///
/// Erreur `sqlx` (connexion, écriture).
pub async fn delete_game_plan(
    conn: &mut SqliteConnection,
    champion_id: i64,
    role: &str,
    opponent_id: i64,
) -> Result<(), DbError> {
    sqlx::query!(
        "DELETE FROM game_plans WHERE champion_id = ? AND role = ? AND opponent_id = ?",
        champion_id,
        role,
        opponent_id
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Les adversaires de `champion_id` à ce poste, du plus joué au moins joué (`pickrate` décroissant, puis
/// identifiant : l'ordre des ex æquo est fixé).
///
/// # Errors
///
/// Erreur `sqlx` (connexion, lecture).
pub async fn list_enemies_by_pickrate(
    db: &Db,
    champion_id: i64,
    role: &str,
) -> Result<Vec<i64>, DbError> {
    Ok(sqlx::query_scalar!(
        "SELECT enemy_id FROM matchups WHERE champion_id = ? AND role = ? \
         ORDER BY pickrate DESC, enemy_id",
        champion_id,
        role
    )
    .fetch_all(db.pool())
    .await?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::repo::reference::{ChampionRow, MatchupRow, insert_champions, insert_matchups};

    fn plan(champion_id: i64, role: &str, opponent_id: i64) -> GamePlanRow {
        GamePlanRow {
            id: 0,
            champion_id,
            role: role.to_owned(),
            opponent_id,
            identity: Some("Combattant".to_owned()),
            power_spikes: None,
            prio_1: Some("moi".to_owned()),
            prio_2: None,
            prio_3: None,
            prio_note: None,
            wave_plan: Some("freeze".to_owned()),
            wave_note: None,
            threats: None,
            mid_game: None,
            source: None,
            updated_ms: 10,
        }
    }

    #[tokio::test]
    async fn la_fiche_se_cree_se_remplace_et_se_supprime() {
        let db = Db::open_in_memory().await.unwrap();
        let mut tx = db.begin().await.unwrap();
        assert_eq!(get_game_plan(&mut tx, 5, "top", 7).await.unwrap(), None);
        upsert_game_plan(&mut tx, &plan(5, "top", 7)).await.unwrap();
        let mut again = plan(5, "top", 7);
        again.identity = None;
        again.wave_plan = Some("crash_3".to_owned());
        again.updated_ms = 20;
        upsert_game_plan(&mut tx, &again).await.unwrap();
        upsert_game_plan(&mut tx, &plan(5, "top", 0)).await.unwrap();
        let read = get_game_plan(&mut tx, 5, "top", 7).await.unwrap().unwrap();
        assert_eq!(
            (read.identity, read.wave_plan.as_deref(), read.updated_ms),
            (None, Some("crash_3"), 20)
        );
        delete_game_plan(&mut tx, 5, "top", 7).await.unwrap();
        delete_game_plan(&mut tx, 5, "top", 7).await.unwrap();
        assert_eq!(get_game_plan(&mut tx, 5, "top", 7).await.unwrap(), None);
        assert!(get_game_plan(&mut tx, 5, "top", 0).await.unwrap().is_some());
        // La base refuse un poste, une prio ou une vague inconnus.
        let mut bad = plan(5, "mid", 0);
        assert!(upsert_game_plan(&mut tx, &bad).await.is_err());
        bad = plan(5, "top", 0);
        bad.prio_1 = Some("nous".to_owned());
        assert!(upsert_game_plan(&mut tx, &bad).await.is_err());
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn les_adversaires_viennent_du_plus_joue_au_moins_joue() {
        let db = Db::open_in_memory().await.unwrap();
        let champion = |id| ChampionRow {
            id,
            slug: format!("c{id}"),
            name: format!("C{id}"),
            title: None,
        };
        let matchup = |champion_id, enemy_id, role: &str, pickrate| MatchupRow {
            champion_id,
            enemy_id,
            role: role.to_owned(),
            winrate: 50.0,
            delta1: 0.0,
            delta2: 0.0,
            pickrate,
            games: 100,
        };
        let mut tx = db.begin().await.unwrap();
        insert_champions(&mut tx, &(1..=5).map(champion).collect::<Vec<_>>())
            .await
            .unwrap();
        insert_matchups(
            &mut tx,
            &[
                matchup(1, 2, "top", 1.0),
                matchup(1, 3, "top", 9.0),
                matchup(1, 4, "top", 1.0),
                matchup(1, 5, "jungle", 50.0),
                matchup(2, 1, "top", 7.0),
            ],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            list_enemies_by_pickrate(&db, 1, "top").await.unwrap(),
            [3, 2, 4]
        );
        assert!(
            list_enemies_by_pickrate(&db, 9, "top")
                .await
                .unwrap()
                .is_empty()
        );
    }
}
