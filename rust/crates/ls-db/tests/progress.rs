//! Lectures des écrans Progression, Rang et Calibration (SPEC-68, tâche 372 b) : versions du modèle qui
//! ont des issues connues, et photos de rang complètes. Bases en mémoire, jamais `data/`.

#![allow(clippy::unwrap_used)]

use ls_db::Db;
use ls_db::repo::games::upsert_account;
use ls_db::repo::predictions::{PredictionRow, insert_predictions, labelled_versions};
use ls_db::repo::ranks::{NewRankSnapshot, insert_rank_snapshot, rank_snapshots};

fn prediction(id: i64, account: i64, version: &str, outcome: Option<bool>) -> PredictionRow {
    PredictionRow {
        id,
        account_id: Some(account),
        created_ms: 1_000 + id,
        game_id: None,
        strategy: None,
        model_version: version.to_owned(),
        probability: 0.55,
        outcome,
        recommended_champion_id: None,
        picked_champion_id: None,
        adherence_gap_pts: None,
    }
}

#[tokio::test]
async fn les_versions_sont_comptees_par_compte_de_la_plus_fournie_a_la_moins_fournie() {
    let db = Db::open_in_memory().await.unwrap();
    let (one, two) = (
        upsert_account(&db, "p0001").await.unwrap(),
        upsert_account(&db, "p0002").await.unwrap(),
    );
    let rows = [
        prediction(1, one, "wp-b", Some(true)),
        prediction(2, one, "wp-b", Some(false)),
        prediction(3, one, "wp-a", Some(true)),
        prediction(4, one, "wp-a", Some(true)),
        prediction(5, one, "wp-c", Some(false)),
        prediction(6, one, "wp-c", None), // sans issue : ne compte pas
        prediction(7, two, "wp-d", Some(true)),
    ];
    let mut tx = db.begin().await.unwrap();
    insert_predictions(&mut tx, &rows).await.unwrap();
    tx.commit().await.unwrap();
    // Même effectif : l'ordre alphabétique des versions départage.
    assert_eq!(
        labelled_versions(&db, Some(one)).await.unwrap(),
        [
            ("wp-a".to_owned(), 2),
            ("wp-b".to_owned(), 2),
            ("wp-c".to_owned(), 1)
        ]
    );
    assert_eq!(
        labelled_versions(&db, Some(two)).await.unwrap(),
        [("wp-d".to_owned(), 1)]
    );
    // Sans compte : tous les comptes.
    assert_eq!(labelled_versions(&db, None).await.unwrap().len(), 4);
}

#[tokio::test]
async fn sans_prediction_labellisee_il_n_y_a_aucune_version() {
    let db = Db::open_in_memory().await.unwrap();
    assert!(labelled_versions(&db, None).await.unwrap().is_empty());
}

#[tokio::test]
async fn les_photos_de_rang_portent_leurs_victoires_leur_variation_et_leur_partie() {
    let db = Db::open_in_memory().await.unwrap();
    let account = upsert_account(&db, "p0001").await.unwrap();
    for (game_id, wins, delta) in [(Some(5), Some(12), Some(18)), (None, None, None)] {
        let shot = NewRankSnapshot {
            account_id: account,
            queue: "RANKED_SOLO_5x5",
            tier: "EMERALD",
            division: Some("II"),
            lp: 45,
            wins,
            losses: wins.map(|w| w - 4),
            lp_delta: delta,
            game_id,
        };
        assert!(insert_rank_snapshot(&db, &shot).await.unwrap());
    }
    let shots = rank_snapshots(&db, Some(account)).await.unwrap();
    assert_eq!(shots.len(), 2);
    assert_eq!(
        (
            shots[0].wins,
            shots[0].losses,
            shots[0].lp_delta,
            shots[0].game_id
        ),
        (Some(12), Some(8), Some(18), Some(5))
    );
    assert_eq!(
        (shots[1].wins, shots[1].lp_delta, shots[1].game_id),
        (None, None, None)
    );
}
