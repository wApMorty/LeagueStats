//! Lectures des écrans Parties et Post-game (SPEC-68, tâche 371 a) : parties capturées, postes, impacts,
//! rang, prédiction, verdicts et constats d'une partie. Bases en mémoire, jamais `data/`.

#![allow(clippy::unwrap_used)]

use ls_db::Db;
use ls_db::repo::coaching::{
    CoachingGoalRow, GameFindingRow, GoalVerdictRow, game_findings, game_roles, game_verdicts,
    impact_rows, insert_coaching_goals, insert_game_findings, insert_goal_verdicts,
};
use ls_db::repo::games::{
    GameImpactRow, GameMetricRow, GameRow, RawGame, captured_game, captured_games,
    insert_game_if_absent, insert_game_impacts, insert_game_metrics, latest_game_id,
    upsert_account,
};
use ls_db::repo::predictions::{NewPrediction, game_prediction, insert_prediction, set_outcome};
use ls_db::repo::ranks::{NewRankSnapshot, insert_rank_snapshot, rank_after_game};

fn game(id: i64, account_id: i64, created_ms: i64) -> GameRow {
    GameRow {
        id,
        account_id,
        queue_id: 420,
        created_ms,
        duration_s: Some(1800),
        participant_id: Some(3),
        captured_ms: created_ms + 1,
    }
}

fn raw(text: &str, timeline: Option<&str>) -> RawGame {
    RawGame {
        game: text.to_owned(),
        timeline: timeline.map(str::to_owned),
        eog: None,
    }
}

/// Trois parties : deux du compte 1 (la 11 avec timeline), une du compte 2.
async fn seeded() -> (Db, i64, i64) {
    let db = Db::open_in_memory().await.unwrap();
    let first = upsert_account(&db, "p0001").await.unwrap();
    let second = upsert_account(&db, "p0002").await.unwrap();
    for (id, account, created, timeline) in [
        (10, first, 1000, None),
        (11, first, 3000, Some("{\"frames\": []}")),
        (12, second, 2000, None),
    ] {
        insert_game_if_absent(
            &db,
            &game(id, account, created),
            &raw(&format!("{{\"id\": {id}}}"), timeline),
        )
        .await
        .unwrap();
    }
    (db, first, second)
}

#[tokio::test]
async fn les_parties_se_lisent_du_compte_demande_sans_timeline() {
    let (db, first, second) = seeded().await;
    let mine = captured_games(&db, Some(first), 50).await.unwrap();
    assert_eq!(mine.iter().map(|g| g.id).collect::<Vec<_>>(), [11, 10]);
    assert_eq!(mine[0].game, "{\"id\": 11}");
    assert_eq!(mine[0].timeline, None, "la liste ne lit pas la timeline");
    assert_eq!(
        (mine[0].queue_id, mine[0].duration_s, mine[0].participant_id),
        (420, Some(1800), Some(3))
    );
    let all = captured_games(&db, None, 50).await.unwrap();
    assert_eq!(all.iter().map(|g| g.id).collect::<Vec<_>>(), [11, 12, 10]);
    let limited = captured_games(&db, None, 1).await.unwrap();
    assert_eq!(limited.len(), 1);
    let theirs = captured_games(&db, Some(second), 50).await.unwrap();
    assert_eq!(theirs.iter().map(|g| g.id).collect::<Vec<_>>(), [12]);
}

#[tokio::test]
async fn une_partie_se_lit_avec_sa_timeline_et_la_derniere_suit_le_compte() {
    let (db, first, second) = seeded().await;
    let with = captured_game(&db, 11).await.unwrap().unwrap();
    assert_eq!(with.timeline.as_deref(), Some("{\"frames\": []}"));
    assert_eq!(with.created_ms, 3000);
    let without = captured_game(&db, 10).await.unwrap().unwrap();
    assert_eq!(without.timeline, None);
    assert!(captured_game(&db, 99).await.unwrap().is_none());
    assert_eq!(latest_game_id(&db, Some(first)).await.unwrap(), Some(11));
    assert_eq!(latest_game_id(&db, Some(second)).await.unwrap(), Some(12));
    assert_eq!(latest_game_id(&db, None).await.unwrap(), Some(11));
    let empty = Db::open_in_memory().await.unwrap();
    assert_eq!(latest_game_id(&empty, None).await.unwrap(), None);
}

fn metric(participant_id: i64, name: &str, is_player: bool, role: Option<&str>) -> GameMetricRow {
    GameMetricRow {
        game_id: 11,
        participant_id,
        metric: name.to_owned(),
        is_player,
        role: role.map(str::to_owned),
        champion_id: Some(1),
        value: 2.0,
        norm_mean: Some(1.5),
        norm_sd: Some(0.5),
        norm_n: Some(20),
        z_norm: Some(1.0),
        objective_value: None,
        objective_sd: None,
        objective_source: None,
        z_objective: None,
        grid_version: Some(3),
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn postes_impacts_verdicts_et_constats_d_une_partie() {
    let (db, ..) = seeded().await;
    let mut tx = db.begin().await.unwrap();
    insert_game_metrics(
        &mut tx,
        &[
            metric(1, "cs_10", false, Some("top")),
            metric(1, "cs_14", false, Some("top")),
            metric(3, "cs_10", true, Some("middle")),
            metric(3, "solo_deaths", true, Some("middle")),
            metric(4, "cs_10", false, None),
        ],
    )
    .await
    .unwrap();
    let impact = |participant_id, event_ms, delta_p| GameImpactRow {
        game_id: 11,
        participant_id,
        event_ms,
        event_type: "kill".to_owned(),
        delta_p,
        model_version: "wp-1+c3".to_owned(),
    };
    insert_game_impacts(
        &mut tx,
        &[
            impact(5, 90_000, -0.02),
            impact(3, 90_000, 0.01),
            impact(3, 30_000, 0.05),
        ],
    )
    .await
    .unwrap();
    let goal = |id, metric: &str, reference: &str| CoachingGoalRow {
        id,
        metric: metric.to_owned(),
        role: "middle".to_owned(),
        target: 1.0,
        origin: "player".to_owned(),
        status: "active".to_owned(),
        reference: reference.to_owned(),
        started_ms: 0,
        acquired_ms: None,
    };
    insert_coaching_goals(
        &mut tx,
        &[
            goal(2, "solo_deaths", "norm"),
            goal(1, "cs_10", "objective"),
        ],
    )
    .await
    .unwrap();
    insert_goal_verdicts(
        &mut tx,
        &[
            GoalVerdictRow {
                goal_id: 2,
                game_id: 11,
                value: 0.0,
                held: true,
            },
            GoalVerdictRow {
                goal_id: 1,
                game_id: 11,
                value: 60.0,
                held: false,
            },
            GoalVerdictRow {
                goal_id: 1,
                game_id: 10,
                value: 70.0,
                held: true,
            },
        ],
    )
    .await
    .unwrap();
    let finding = |metric: &str, polarity: &str, z, rank| GameFindingRow {
        game_id: 11,
        metric: metric.to_owned(),
        polarity: polarity.to_owned(),
        z,
        reference: "norm".to_owned(),
        rank,
    };
    insert_game_findings(
        &mut tx,
        &[
            finding("cs_10", "positive", 1.4, 1),
            finding("solo_deaths", "negative", -2.0, 1),
        ],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    // Un poste par participant (le doublon d'un participant ne compte qu'une fois), jamais le sans-poste.
    let mut roles = game_roles(&db, 11).await.unwrap();
    roles.sort();
    assert_eq!(roles, [(1, "top".to_owned()), (3, "middle".to_owned())]);
    assert!(game_roles(&db, 10).await.unwrap().is_empty());

    let rows = impact_rows(&db, 11).await.unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| (r.event_ms, r.participant_id))
            .collect::<Vec<_>>(),
        [(30_000, 3), (90_000, 3), (90_000, 5)],
        "par instant puis par participant"
    );
    assert!(impact_rows(&db, 10).await.unwrap().is_empty());

    let verdicts = game_verdicts(&db, 11).await.unwrap();
    assert_eq!(
        verdicts
            .iter()
            .map(|v| (v.metric.as_str(), v.held, v.reference.as_str()))
            .collect::<Vec<_>>(),
        [("cs_10", false, "objective"), ("solo_deaths", true, "norm")],
        "par identifiant d'axe, les verdicts des autres parties exclus"
    );
    assert_eq!((verdicts[0].value, verdicts[0].target), (60.0, 1.0));

    // Les constats négatifs d'abord, avec la valeur du joueur (pas celle des autres participants).
    let findings = game_findings(&db, 11).await.unwrap();
    assert_eq!(
        findings
            .iter()
            .map(|f| f.metric.as_str())
            .collect::<Vec<_>>(),
        ["solo_deaths", "cs_10"]
    );
    assert_eq!(
        (findings[0].z, findings[0].value, findings[0].norm_n),
        (-2.0, 2.0, Some(20))
    );
    assert!(game_findings(&db, 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn rang_et_prediction_d_une_partie() {
    let (db, first, _) = seeded().await;
    assert!(rank_after_game(&db, 11).await.unwrap().is_none());
    assert!(game_prediction(&db, 11).await.unwrap().is_none());
    insert_rank_snapshot(
        &db,
        &NewRankSnapshot {
            account_id: first,
            queue: "RANKED_SOLO_5x5",
            tier: "EMERALD",
            division: Some("II"),
            lp: 45,
            wins: None,
            losses: None,
            lp_delta: Some(-18),
            game_id: Some(11),
        },
    )
    .await
    .unwrap();
    let shot = rank_after_game(&db, 11).await.unwrap().unwrap();
    assert_eq!(
        (
            shot.queue.as_str(),
            shot.tier.as_str(),
            shot.division.as_deref()
        ),
        ("RANKED_SOLO_5x5", "EMERALD", Some("II"))
    );
    assert_eq!((shot.lp, shot.lp_delta), (45, Some(-18)));
    assert!(rank_after_game(&db, 10).await.unwrap().is_none());

    let id = insert_prediction(
        &db,
        &NewPrediction {
            account_id: Some(first),
            created_ms: 100,
            strategy: None,
            model_version: "wp-test",
            probability: 0.537,
            recommended_champion_id: None,
            picked_champion_id: None,
            adherence_gap_pts: None,
            allies: &[],
            enemies: &[],
        },
    )
    .await
    .unwrap();
    // Rattachée à la partie par `set_outcome`.
    assert!(game_prediction(&db, 11).await.unwrap().is_none());
    set_outcome(&db, id, true, 11).await.unwrap();
    assert_eq!(
        game_prediction(&db, 11).await.unwrap(),
        Some((0.537, "wp-test".to_owned()))
    );
}
