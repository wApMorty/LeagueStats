//! `leaguestats --check` (SPEC-69 §4.2, tâche 375) : ouvre la base, applique et vérifie les
//! migrations, sans fenêtre. Bases dans un `tempfile`, jamais `data/`.

#![allow(clippy::unwrap_used)]

use ls_app::check;

#[tokio::test]
async fn check_ouvre_et_migre_une_base_neuve() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sous").join("lsc.db");
    assert_eq!(check(Some(path.clone())).await.unwrap(), path);
    // Rouverte, elle est déjà à jour.
    assert_eq!(check(Some(path.clone())).await.unwrap(), path);
}

#[tokio::test]
async fn check_refuse_un_fichier_qui_n_est_pas_une_base() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lsc.db");
    std::fs::write(&path, b"pas une base SQLite, assez long pour un en-tete").unwrap();
    assert!(check(Some(path)).await.is_err());
}

#[tokio::test]
async fn check_refuse_une_base_migree_par_une_version_plus_recente() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lsc.db");
    check(Some(path.clone())).await.unwrap();
    let db = ls_db::Db::open(&path).await.unwrap();
    sqlx::query(
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
         VALUES (9999, 'future', 1, x'00', 0)",
    )
    .execute(db.pool())
    .await
    .unwrap();
    db.pool().close().await;
    assert!(check(Some(path)).await.is_err());
}
