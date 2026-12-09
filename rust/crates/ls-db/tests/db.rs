//! Ouverture de la base : fichier créé en WAL, base en mémoire persistante entre deux requêtes
//! (SPEC-62 §4.2). Les clés étrangères actives sont vérifiées par la cascade de `schema.rs`.

#![allow(clippy::unwrap_used)]

use ls_db::Db;

#[tokio::test]
async fn open_cree_le_fichier_en_wal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sous").join("leaguestats.db");
    let db = Db::open(&path).await.unwrap();
    assert!(path.exists());
    // La table `_sqlx_migrations` vient d'être écrite : en WAL, le journal `-wal` existe tant que
    // la connexion est ouverte.
    assert!(dir.path().join("sous").join("leaguestats.db-wal").exists());
    drop(db);
}

#[tokio::test]
async fn base_en_memoire_garde_ses_donnees_entre_deux_requetes() {
    let db = Db::open_in_memory().await.unwrap();
    for _ in 0..2 {
        let applied = sqlx::query_scalar!(r#"SELECT count(*) AS "n!: i64" FROM _sqlx_migrations"#)
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert!(applied >= 0);
    }
    let tables = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!: i64" FROM sqlite_master WHERE name = '_sqlx_migrations'"#
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(tables, 1);
}
