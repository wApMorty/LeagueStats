//! Coach de gameplay (SPEC-64 tâche 339) : ce que les cas de parité n'exercent pas — cycle d'un
//! axe jusqu'à son acquisition, bilan d'une base vide, rapport sans constat, notification de rang
//! invalide.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use ls_db::Db;
use ls_db::repo::coaching::{goals, store_game_analysis, verdicts};
use ls_db::repo::games::{
    AccountRow, GameMetricRow, GameRow, RawGame, insert_accounts, insert_games,
};
use ls_db::repo::ranks::list_rank_snapshots;
use ls_domain::Role;
use ls_model::coaching::findings::GameAnalysis;
use ls_model::coaching::goals::{describe, draft_reminder, judge, set_goal};
use ls_model::coaching::ranked::{snapshot_after_game, valid_notification};
use ls_model::coaching::report::{game_report, review};
use serde_json::json;

/// Base en mémoire d'un compte et de `games` parties de poste `top`, chacune avec une ligne de
/// `cs_10` du joueur (norme de 20 parties, moyenne 70).
async fn base_with_games(games: i64) -> Db {
    let db = Db::open_in_memory().await.unwrap();
    let rows: Vec<(GameRow, RawGame)> = (1..=games)
        .map(|id| {
            (
                GameRow {
                    id,
                    account_id: 1,
                    queue_id: 420,
                    created_ms: 1_700_000_000_000 + id * 3_600_000,
                    duration_s: Some(1800),
                    participant_id: Some(1),
                    captured_ms: 1_700_000_000_000 + id * 3_600_000,
                },
                RawGame {
                    game: "{}".to_owned(),
                    timeline: None,
                    eog: None,
                },
            )
        })
        .collect();
    let mut tx = db.begin().await.unwrap();
    let account = AccountRow {
        id: 1,
        puuid: "p0001".to_owned(),
    };
    insert_accounts(&mut tx, &[account]).await.unwrap();
    insert_games(&mut tx, &rows).await.unwrap();
    tx.commit().await.unwrap();
    for id in 1..=games {
        let metric = GameMetricRow {
            game_id: id,
            participant_id: 1,
            metric: "cs_10".to_owned(),
            is_player: true,
            role: Some("top".to_owned()),
            champion_id: Some(54),
            value: 75.0,
            norm_mean: Some(70.0),
            norm_sd: Some(8.0),
            norm_n: Some(20),
            z_norm: Some(0.625),
            objective_value: None,
            objective_sd: None,
            objective_source: None,
            z_objective: None,
            grid_version: Some(3),
        };
        store_game_analysis(&db, id, &[metric], &[]).await.unwrap();
    }
    db
}

fn analysis(game_id: i64, cs_10: f64) -> GameAnalysis {
    GameAnalysis {
        game_id,
        queue_id: 420,
        duration_s: 1800,
        win: true,
        role: Some(Role::Top),
        champion_id: 54,
        opponent_champion_id: None,
        values: BTreeMap::from([("cs_10", cs_10)]),
        negatives: Vec::new(),
        positives: Vec::new(),
        norm_n: 20,
        objective_z: BTreeMap::new(),
    }
}

#[tokio::test]
async fn axe_propose_juge_puis_acquis() {
    let db = base_with_games(6).await;
    let message = set_goal(&db, Some(1), "cs_10", Role::Top, "player", "norm")
        .await
        .unwrap();
    assert_eq!(
        message,
        "[AXE] Nouvel axe de travail : « CS @10 » (top, cible ≥ 70)"
    );
    let again = set_goal(&db, Some(1), "cs_10", Role::Top, "player", "norm")
        .await
        .unwrap();
    assert_eq!(again, "[AXE] CS @10 est déjà un axe actif");

    // 4 parties tenues sur 5 : l'axe est acquis à la cinquième, pas avant
    let values = [75.0, 80.0, 60.0, 72.0, 90.0];
    let mut last = Vec::new();
    for (game_id, value) in (1..).zip(values) {
        last = judge(&db, Some(1), &analysis(game_id, value))
            .await
            .unwrap();
        let acquired = goals(&db, None).await.unwrap()[0].status == "acquired";
        assert_eq!(acquired, game_id == 5, "partie {game_id}");
    }
    assert_eq!(
        last,
        [
            "[OK] Axe « CS @10 » (top, cible ≥ 70) : 90, tenu (4/5 sur les dernières parties)",
            "[OK] Axe acquis : CS @10 !"
        ]
    );
    let goal = goals(&db, None).await.unwrap().remove(0);
    assert!(goal.acquired_ms.is_some());
    assert_eq!(describe(&goal), "« CS @10 » (top, cible ≥ 70)");
    assert_eq!(verdicts(&db, Some(1), goal.id, 5).await.unwrap().len(), 5);
    // un axe acquis ne se juge plus et ne se rappelle plus
    assert!(
        judge(&db, Some(1), &analysis(6, 80.0))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(draft_reminder(&db).await.unwrap().is_empty());
}

#[tokio::test]
async fn axe_non_acquis_sous_le_seuil() {
    let db = base_with_games(5).await;
    set_goal(&db, Some(1), "cs_10", Role::Top, "player", "norm")
        .await
        .unwrap();
    for (game_id, value) in (1..).zip([75.0, 60.0, 60.0, 80.0, 90.0]) {
        judge(&db, Some(1), &analysis(game_id, value))
            .await
            .unwrap();
    }
    assert_eq!(goals(&db, None).await.unwrap()[0].status, "active");
    assert_eq!(
        draft_reminder(&db).await.unwrap(),
        ["[AXE] Axe de travail « CS @10 » (top, cible ≥ 70), tenu 3/5"]
    );
}

#[tokio::test]
async fn axe_sans_historique_ni_objectif() {
    let db = base_with_games(1).await;
    let none = set_goal(&db, Some(1), "cs_14", Role::Top, "player", "norm")
        .await
        .unwrap();
    assert_eq!(
        none,
        "[AXE] Aucune partie analysée en top pour fixer la cible de cs_14"
    );
    let objective = set_goal(&db, Some(1), "cs_10", Role::Top, "player", "objective")
        .await
        .unwrap();
    assert_eq!(
        objective,
        "[AXE] CS @10 n'a aucun objectif OneTricks en base"
    );
    assert!(goals(&db, None).await.unwrap().is_empty());
}

#[tokio::test]
async fn bilan_sur_base_vide() {
    let db = Db::open_in_memory().await.unwrap();
    assert_eq!(
        review(&db).await.unwrap(),
        ["[INFO] Bilan : aucune partie analysée pour l'instant"]
    );
}

#[test]
fn rapport_de_partie_sans_constat() {
    let name_of = |id: i64| format!("champion {id}");
    let mut game = analysis(1, 75.0);
    game.norm_n = 3;
    assert_eq!(
        game_report(&game, &name_of, None, None),
        [
            "[DATA] Fin de partie : champion 54 top, victoire (30 min, SoloQ)",
            "[INFO] Norme en construction (3/15 parties en top) : aucun verdict"
        ]
    );
    game.norm_n = 20;
    game.win = false;
    game.opponent_champion_id = Some(7);
    game.queue_id = 440;
    assert_eq!(
        game_report(&game, &name_of, Some(0.5), Some(-1.25)),
        [
            "[DATA] Fin de partie : champion 54 top vs champion 7, défaite (30 min, Flex)",
            "  Draft : 50% prédit, duel défavorable (-1.2 pts)",
            "[INFO] Aucun écart marquant face à la norme"
        ]
    );
    game.role = None;
    game.queue_id = 450;
    assert_eq!(
        game_report(&game, &name_of, None, None)[1],
        "[INFO] Poste inconnu pour cette partie : aucun constat"
    );
}

#[tokio::test]
async fn notification_de_rang_invalide() {
    for note in [
        json!({}),
        json!(null),
        json!({ "gameId": 0, "queueType": "RANKED_SOLO_5x5" }),
        json!({ "gameId": 9, "queueType": "RANKED_TFT" }),
        json!({ "gameId": 9 }),
        json!({ "gameId": "neuf", "queueType": "RANKED_SOLO_5x5" }),
    ] {
        assert_eq!(valid_notification(&note), None, "{note}");
    }
    let db = base_with_games(1).await;
    let note = valid_notification(&json!({
        "gameId": 1, "queueType": "RANKED_SOLO_5x5", "tier": "GOLD", "division": "II",
        "leaguePoints": 45, "leaguePointsDelta": -17, "wins": 10, "losses": 12
    }))
    .unwrap();
    assert_eq!(
        snapshot_after_game(&note, &db, 1).await.unwrap().as_deref(),
        Some("[DATA] Classement : -17 LP -> GOLD II 45 LP")
    );
    // une seule photo par partie
    assert_eq!(snapshot_after_game(&note, &db, 1).await.unwrap(), None);
    let shots = list_rank_snapshots(&db).await.unwrap();
    assert_eq!(shots.len(), 1);
    assert_eq!(
        (shots[0].lp, shots[0].lp_delta, shots[0].game_id),
        (45, Some(-17), Some(1))
    );
}
