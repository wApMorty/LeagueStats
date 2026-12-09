//! Schéma du référentiel (`0001_reference.sql`) : tables `STRICT`, contraintes `CHECK`, cascade,
//! aller-retour de chaque dépôt (SPEC-62 §4.6). Base en mémoire, jamais `data/`.

#![allow(clippy::unwrap_used)]

use ls_db::Db;
use ls_db::repo::reference::{
    ChampionRoleRow, ChampionRow, ChampionScoreRow, MatchupRow, SynergyRow, insert_champion_roles,
    insert_champion_scores, insert_champions, insert_matchups, insert_synergies,
    list_champion_roles, list_champion_scores, list_champions, list_matchups, list_synergies,
};

fn champions() -> Vec<ChampionRow> {
    vec![
        ChampionRow {
            id: 1,
            slug: "Annie".into(),
            name: "Annie".into(),
            title: Some("la Petite Flamme".into()),
        },
        ChampionRow {
            id: 2,
            slug: "Olaf".into(),
            name: "Olaf".into(),
            title: None,
        },
    ]
}

/// Base en mémoire avec les champions 1 et 2 committés.
async fn base_avec_champions() -> Db {
    let db = Db::open_in_memory().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    insert_champions(&mut tx, &champions()).await.unwrap();
    tx.commit().await.unwrap();
    db
}

fn matchup(role: &str) -> MatchupRow {
    MatchupRow {
        champion_id: 1,
        enemy_id: 2,
        role: role.into(),
        winrate: 0.5,
        delta1: 0.0,
        delta2: 0.0,
        pickrate: 0.1,
        games: 10,
    }
}

fn synergie(role: &str) -> SynergyRow {
    SynergyRow {
        champion_id: 1,
        ally_id: 2,
        role: role.into(),
        winrate: 0.5,
        delta1: 0.0,
        delta2: 0.0,
        pickrate: 0.1,
        games: 10,
    }
}

fn score(scope: &str) -> ChampionScoreRow {
    ChampionScoreRow {
        champion_id: 1,
        scope: scope.into(),
        avg_delta2: None,
        variance: None,
        coverage: None,
        peak_impact: None,
        volatility: None,
        target_ratio: None,
    }
}

#[tokio::test]
async fn poste_hors_liste_refuse() {
    let db = base_avec_champions().await;
    let mut tx = db.begin().await.unwrap();
    let roles = [ChampionRoleRow {
        champion_id: 1,
        role: "mid".into(),
        share: 0.5,
    }];
    assert!(insert_champion_roles(&mut tx, &roles).await.is_err());
    assert!(insert_matchups(&mut tx, &[matchup("mid")]).await.is_err());
    assert!(insert_synergies(&mut tx, &[synergie("mid")]).await.is_err());
}

#[tokio::test]
async fn scope_hors_liste_refuse_dans_champion_scores() {
    let db = base_avec_champions().await;
    let mut tx = db.begin().await.unwrap();
    assert!(
        insert_champion_scores(&mut tx, &[score("mid")])
            .await
            .is_err()
    );
}

#[tokio::test]
async fn type_errone_refuse_dans_chaque_table_strict() {
    // `pragma_table_list` n'est pas décrit par `query!` : on vérifie `STRICT` par le refus d'un
    // type erroné sur une colonne de chaque table (SQLite : « cannot store … »).
    let db = base_avec_champions().await;
    let mut tx = db.begin().await.unwrap();
    let refus = [
        sqlx::query!("INSERT INTO champions (id, slug, name) VALUES (9, X'00', 'x')")
            .execute(&mut *tx)
            .await
            .err()
            .map(|e| e.to_string()),
        sqlx::query!("INSERT INTO champion_roles (champion_id, role, share) VALUES (1, 'top', 'x')")
            .execute(&mut *tx)
            .await
            .err()
            .map(|e| e.to_string()),
        sqlx::query!(
            "INSERT INTO matchups (champion_id, enemy_id, role, winrate, delta1, delta2, pickrate, games)              VALUES (1, 2, 'top', 0.5, 0.0, 0.0, 0.1, 'beaucoup')"
        )
        .execute(&mut *tx)
        .await
        .err()
        .map(|e| e.to_string()),
        sqlx::query!(
            "INSERT INTO synergies (champion_id, ally_id, role, winrate, delta1, delta2, pickrate, games)              VALUES (1, 2, 'top', 0.5, 0.0, 0.0, 0.1, 'beaucoup')"
        )
        .execute(&mut *tx)
        .await
        .err()
        .map(|e| e.to_string()),
        sqlx::query!("INSERT INTO champion_scores (champion_id, scope, avg_delta2) VALUES (1, 'all', 'x')")
            .execute(&mut *tx)
            .await
            .err()
            .map(|e| e.to_string()),
    ];
    for (table, message) in [
        "champions",
        "champion_roles",
        "matchups",
        "synergies",
        "champion_scores",
    ]
    .into_iter()
    .zip(refus)
    {
        let message = message.unwrap_or_else(|| panic!("{table} accepte un type erroné"));
        assert!(message.contains("cannot store"), "{table} : {message}");
    }
}

#[tokio::test]
async fn suppression_d_un_champion_efface_ses_lignes_de_reference() {
    let db = base_avec_champions().await;
    let mut tx = db.begin().await.unwrap();
    insert_champion_roles(
        &mut tx,
        &[ChampionRoleRow {
            champion_id: 1,
            role: "middle".into(),
            share: 0.5,
        }],
    )
    .await
    .unwrap();
    insert_matchups(&mut tx, &[matchup("middle")])
        .await
        .unwrap();
    insert_synergies(&mut tx, &[synergie("middle")])
        .await
        .unwrap();
    insert_champion_scores(&mut tx, &[score("all")])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    sqlx::query!("DELETE FROM champions WHERE id = ?", 1)
        .execute(db.pool())
        .await
        .unwrap();

    assert!(list_champion_roles(&db).await.unwrap().is_empty());
    assert!(list_matchups(&db).await.unwrap().is_empty());
    assert!(list_synergies(&db).await.unwrap().is_empty());
    assert!(list_champion_scores(&db).await.unwrap().is_empty());
    assert_eq!(
        list_champions(&db).await.unwrap(),
        vec![champions()[1].clone()]
    );
}

#[tokio::test]
async fn champions_aller_retour() {
    let db = base_avec_champions().await;
    assert_eq!(list_champions(&db).await.unwrap(), champions());
}

#[tokio::test]
async fn champion_roles_aller_retour() {
    let db = base_avec_champions().await;
    let lignes = vec![
        ChampionRoleRow {
            champion_id: 2,
            role: "top".into(),
            share: 0.75,
        },
        ChampionRoleRow {
            champion_id: 1,
            role: "middle".into(),
            share: 1.0,
        },
    ];
    let mut tx = db.begin().await.unwrap();
    insert_champion_roles(&mut tx, &lignes).await.unwrap();
    tx.commit().await.unwrap();
    // Triées par champion puis poste : le champion 1 vient avant le champion 2.
    assert_eq!(
        list_champion_roles(&db).await.unwrap(),
        vec![lignes[1].clone(), lignes[0].clone()]
    );
}

#[tokio::test]
async fn matchups_aller_retour() {
    let db = base_avec_champions().await;
    let lignes = vec![MatchupRow {
        delta1: 0.25,
        pickrate: 0.125,
        games: 42,
        ..matchup("middle")
    }];
    let mut tx = db.begin().await.unwrap();
    insert_matchups(&mut tx, &lignes).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(list_matchups(&db).await.unwrap(), lignes);
}

#[tokio::test]
async fn synergies_aller_retour() {
    let db = base_avec_champions().await;
    let lignes = vec![SynergyRow {
        champion_id: 2,
        ally_id: 1,
        role: "support".into(),
        delta1: -0.5,
        delta2: 0.5,
        pickrate: 0.25,
        games: 7,
        winrate: 0.5,
    }];
    let mut tx = db.begin().await.unwrap();
    insert_synergies(&mut tx, &lignes).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(list_synergies(&db).await.unwrap(), lignes);
}

#[tokio::test]
async fn champion_scores_aller_retour() {
    let db = base_avec_champions().await;
    let lignes = vec![ChampionScoreRow {
        avg_delta2: Some(0.5),
        variance: Some(0.25),
        peak_impact: Some(1.5),
        target_ratio: Some(0.75),
        ..score("all")
    }];
    let mut tx = db.begin().await.unwrap();
    insert_champion_scores(&mut tx, &lignes).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(list_champion_scores(&db).await.unwrap(), lignes);
}
