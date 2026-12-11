//! Recalculs après scrape (SPEC-64 tâche 340) : `after_scrape` sur `parity.db` et
//! `crawl_parity.db` importés en mémoire.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use ls_db::legacy::{LegacySource, Scope, import, import_crawl};
use ls_db::repo::derived::{DerivedKey, get_derived, put_derived};
use ls_db::repo::pool_bans::list_pool_bans;
use ls_db::repo::pools::{PoolChampionRow, PoolRow, insert_pool_champions, insert_pools};
use ls_db::repo::reference::list_champion_scores;
use ls_db::{CrawlDb, Db};
use ls_model::refresh::{StepStatus, after_scrape};
use serde_json::json;

/// Dossier des fixtures de parité du dépôt.
fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/parity")
}

/// Base en mémoire avec le référentiel de `parity.db`.
async fn imported() -> Db {
    let dst = Db::open_in_memory().await.unwrap();
    let src = LegacySource {
        db: fixtures().join("parity.db"),
        json_dir: None,
        model: None,
    };
    let scope = Scope {
        reference: true,
        personal: false,
    };
    import(&src, &dst, scope).await.unwrap();
    dst
}

async fn crawl() -> CrawlDb {
    let crawl = CrawlDb::open_in_memory().await.unwrap();
    import_crawl(&fixtures().join("crawl_parity.db"), &crawl)
        .await
        .unwrap();
    crawl
}

async fn stored(db: &Db, key: DerivedKey) -> Option<serde_json::Value> {
    get_derived(db, key).await.unwrap().map(|d| d.value)
}

async fn put(db: &Db, key: DerivedKey, value: &serde_json::Value) {
    let mut tx = db.begin().await.unwrap();
    put_derived(&mut tx, key, value, 1).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn trois_cles_derivees_avec_le_crawl_et_relance_sans_conflit() {
    let db = imported().await;
    let crawl = crawl().await;

    let report = after_scrape(&db, Some(&crawl)).await;
    for step in [
        &report.scores,
        &report.shrink_k,
        &report.pick_order,
        &report.lane_indices,
    ] {
        assert_eq!(step.status, StepStatus::Done, "{report:?}");
        assert!(step.count > 0);
    }
    assert_eq!(report.pick_order.count, 10);
    assert_eq!(
        list_champion_scores(&db).await.unwrap().len(),
        report.scores.count
    );
    let shrink = stored(&db, DerivedKey::ShrinkK).await.unwrap();
    assert!(shrink["matchups"].as_f64().unwrap() > 0.0);
    assert_eq!(
        stored(&db, DerivedKey::PickOrder)
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        10
    );
    let indices = stored(&db, DerivedKey::LaneIndices).await.unwrap();
    assert_eq!(
        indices["games"]["top"].as_u64().unwrap(),
        u64::try_from(report.lane_indices.count).unwrap()
    );

    // Deuxième passage : le remplacement des scores ne viole pas la clé primaire.
    let again = after_scrape(&db, Some(&crawl)).await;
    assert_eq!(again.scores, report.scores);
    assert_eq!(
        list_champion_scores(&db).await.unwrap().len(),
        report.scores.count
    );
}

#[tokio::test]
async fn sans_crawl_deux_cles_et_indices_sautes() {
    let db = imported().await;
    let report = after_scrape(&db, None).await;
    assert_eq!(report.lane_indices.status, StepStatus::Skipped);
    assert_eq!(report.scores.status, StepStatus::Done);
    assert_eq!(report.shrink_k.status, StepStatus::Done);
    assert_eq!(report.pick_order.status, StepStatus::Done);
    assert!(stored(&db, DerivedKey::ShrinkK).await.is_some());
    assert!(stored(&db, DerivedKey::PickOrder).await.is_some());
    assert!(stored(&db, DerivedKey::LaneIndices).await.is_none());
}

#[tokio::test]
async fn matrice_vide_garde_les_valeurs_precedentes() {
    let db = Db::open_in_memory().await.unwrap();
    let pick = json!([["blue", "top"]]);
    let shrink = json!({"matchups": 77.0});
    put(&db, DerivedKey::PickOrder, &pick).await;
    put(&db, DerivedKey::ShrinkK, &shrink).await;

    let report = after_scrape(&db, None).await;
    assert!(matches!(report.pick_order.status, StepStatus::Failed(_)));
    assert_eq!(report.shrink_k.status, StepStatus::Skipped);
    assert_eq!(stored(&db, DerivedKey::PickOrder).await, Some(pick));
    assert_eq!(stored(&db, DerivedKey::ShrinkK).await, Some(shrink));
}

/// Les trois premiers champions (par identifiant) joués à `role` dans `parity.db`.
async fn first_champions(db: &Db, role: &str) -> Vec<i64> {
    let ids: std::collections::BTreeSet<i64> = ls_db::repo::reference::list_matchups(db)
        .await
        .unwrap()
        .into_iter()
        .filter(|m| m.role == role)
        .map(|m| m.champion_id)
        .collect();
    ids.into_iter().take(3).collect()
}

/// Insère des pools de `parity.db` : un pool par poste déclaré (les trois premiers champions du
/// poste), un pool « custom » sans poste, un pool vide.
async fn insert_test_pools(db: &Db) {
    let top = first_champions(db, "top").await;
    let mid = first_champions(db, "middle").await;
    let pools = [
        (1, "Top", Some("top"), top.clone()),
        (2, "Mid", Some("middle"), mid),
        (3, "Fourre-tout", None, top),
        (4, "Vide", Some("support"), Vec::new()),
    ];
    let mut tx = db.begin().await.unwrap();
    for (id, name, role, champions) in pools {
        insert_pools(
            &mut tx,
            &[PoolRow {
                id,
                name: name.to_owned(),
                role: role.map(str::to_owned),
                description: None,
            }],
        )
        .await
        .unwrap();
        for (position, champion_id) in (0..).zip(champions) {
            insert_pool_champions(
                &mut tx,
                &[PoolChampionRow {
                    pool_id: id,
                    position,
                    champion_id,
                }],
            )
            .await
            .unwrap();
        }
    }
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn bans_de_pool_ecrits_pour_chaque_pool_non_vide_et_remplaces_au_second_passage() {
    let db = imported().await;
    insert_test_pools(&db).await;

    let report = after_scrape(&db, None).await;
    assert_eq!(report.pool_bans.status, StepStatus::Done, "{report:?}");
    assert_eq!(report.pool_bans.count, 3, "le pool vide n'écrit rien");

    let mut counts = Vec::new();
    for pool_id in 1..=4 {
        let rows = list_pool_bans(&db, pool_id, 10_000).await.unwrap();
        // Rangs consécutifs depuis 1, menace décroissante.
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(row.rank, i64::try_from(i).unwrap() + 1);
            assert!(row.matchups_count > 0);
        }
        assert!(rows.windows(2).all(|w| w[0].score >= w[1].score));
        counts.push(rows.len());
    }
    println!("lignes de pool_bans par pool : {counts:?}");
    assert!(counts[..3].iter().all(|&n| n > 0), "{counts:?}");
    assert_eq!(counts[3], 0);
    // Le pool « custom » prend le poste dominant (top) : mêmes menaces que le pool top.
    assert_eq!(counts[0], counts[2]);

    let again = after_scrape(&db, None).await;
    assert_eq!(again.pool_bans, report.pool_bans);
    let rows = list_pool_bans(&db, 1, 10_000).await.unwrap();
    assert_eq!(rows.len(), counts[0]);
}
