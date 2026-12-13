//! Schéma du référentiel (`0001_reference.sql`) : tables `STRICT`, contraintes `CHECK`, cascade,
//! aller-retour de chaque dépôt (SPEC-62 §4.6). Base en mémoire, jamais `data/`.

#![allow(clippy::unwrap_used)]

use ls_db::Db;
use ls_db::repo::artifacts::{ArtifactRow, insert_artifacts, list_artifacts};
use ls_db::repo::coaching::{
    CoachingGoalRow, GameFindingRow, GoalVerdictRow, insert_coaching_goals, insert_game_findings,
    insert_goal_verdicts, list_coaching_goals, list_game_findings, list_goal_verdicts,
};
use ls_db::repo::derived::{DerivedKey, get_derived, put_derived};
use ls_db::repo::games::{
    AccountRow, GameImpactRow, GameMetricRow, GameRow, RawGame, insert_accounts,
    insert_game_impacts, insert_game_metrics, insert_games, list_accounts, list_game_impacts,
    list_game_metrics, list_games,
};
use ls_db::repo::plans::{GamePlanRow, insert_game_plans, list_game_plans};
use ls_db::repo::pools::{
    PoolChampionRow, PoolExclusionRow, PoolRow, PoolSwipeRow, RolePoolRow, insert_pool_champions,
    insert_pool_exclusions, insert_pool_swipes, insert_pools, insert_role_pools,
    list_pool_champions, list_pool_exclusions, list_pool_swipes, list_pools, list_role_pools,
};
use ls_db::repo::predictions::{
    PredictionPickRow, PredictionRow, count_labelled, insert_prediction_picks, insert_predictions,
    list_prediction_picks, list_predictions,
};
use ls_db::repo::ranks::{RankSnapshotRow, insert_rank_snapshots, list_rank_snapshots};
use ls_db::repo::reference::{
    ChampionRoleRow, ChampionRow, ChampionScoreRow, MatchupRow, SynergyRow, insert_champion_roles,
    insert_champion_scores, insert_champions, insert_matchups, insert_synergies,
    list_champion_roles, list_champion_scores, list_champions, list_matchups, list_synergies,
    replace_scraped,
};
use ls_db::repo::scrape_archives::{archive_current, list_archive_versions, list_archives};
use ls_db::repo::scrape_runs::{ScrapeRunRow, insert_scrape_run, list_scrape_runs};
use ls_db::repo::settings::{
    SettingsRow, StrategyRow, insert_settings, insert_strategies, list_settings, list_strategies,
};
use serde_json::json;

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

// --- Tables personnelles (`0002_personal.sql`) ---

fn compte() -> AccountRow {
    AccountRow {
        id: 1,
        puuid: "puuid-1".into(),
    }
}

fn partie(id: i64) -> (GameRow, RawGame) {
    (
        GameRow {
            id,
            account_id: 1,
            queue_id: 420,
            created_ms: 1_700_000_000_000,
            duration_s: Some(1800),
            participant_id: Some(3),
            captured_ms: 1_700_000_100_000,
        },
        RawGame {
            game: "{\"gameId\":1}".into(),
            timeline: Some("{}".into()),
            eog: None,
        },
    )
}

fn prediction(id: i64) -> PredictionRow {
    PredictionRow {
        id,
        account_id: Some(1),
        created_ms: 1_700_000_000_000,
        game_id: Some(100),
        strategy: Some("Arbre".into()),
        model_version: "wp-test".into(),
        probability: 0.55,
        outcome: Some(true),
        recommended_champion_id: Some(2),
        picked_champion_id: None,
        adherence_gap_pts: Some(1.5),
    }
}

fn pick(prediction_id: i64, side: &str, slot: i64) -> PredictionPickRow {
    PredictionPickRow {
        prediction_id,
        side: side.into(),
        slot,
        champion_id: 1,
        role: Some("top".into()),
    }
}

fn objectif(id: i64) -> CoachingGoalRow {
    CoachingGoalRow {
        id,
        metric: "deaths_per_10".into(),
        role: "top".into(),
        target: 2.0,
        origin: "player".into(),
        status: "active".into(),
        reference: "norm".into(),
        started_ms: 1_700_000_000_000,
        acquired_ms: None,
    }
}

fn metrique(role: &str) -> GameMetricRow {
    GameMetricRow {
        game_id: 100,
        participant_id: 3,
        metric: "deaths_per_10".into(),
        is_player: true,
        role: Some(role.into()),
        champion_id: Some(2),
        value: 1.0,
        norm_mean: None,
        norm_sd: None,
        norm_n: None,
        z_norm: None,
        objective_value: None,
        objective_sd: None,
        objective_source: None,
        z_objective: None,
        grid_version: None,
    }
}

fn plan(id: i64) -> GamePlanRow {
    GamePlanRow {
        id,
        champion_id: 1,
        role: "top".into(),
        opponent_id: 0,
        identity: Some("bagarreur".into()),
        power_spikes: None,
        prio_1: Some("moi".into()),
        prio_2: Some("lui".into()),
        prio_3: Some("egal".into()),
        prio_note: None,
        wave_plan: Some("freeze".into()),
        wave_note: None,
        threats: None,
        mid_game: None,
        source: Some("manuel".into()),
        updated_ms: 1_700_000_000_000,
    }
}

/// Base en mémoire avec un compte, la partie 100, la prédiction 1 et l'objectif 1 committés.
async fn base() -> Db {
    let db = Db::open_in_memory().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    insert_accounts(&mut tx, &[compte()]).await.unwrap();
    insert_games(&mut tx, &[partie(100)]).await.unwrap();
    insert_predictions(&mut tx, &[prediction(1)]).await.unwrap();
    insert_coaching_goals(&mut tx, &[objectif(1)])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    db
}

#[tokio::test]
async fn role_hors_liste_refuse_dans_les_tables_personnelles() {
    let db = base().await;
    let mut tx = db.begin().await.unwrap();
    assert!(
        insert_coaching_goals(
            &mut tx,
            &[CoachingGoalRow {
                role: "mid".into(),
                ..objectif(2)
            }]
        )
        .await
        .is_err()
    );
    assert!(
        insert_game_metrics(&mut tx, &[metrique("mid")])
            .await
            .is_err()
    );
    assert!(
        insert_game_plans(
            &mut tx,
            &[GamePlanRow {
                role: "mid".into(),
                ..plan(2)
            }]
        )
        .await
        .is_err()
    );
    assert!(
        insert_prediction_picks(
            &mut tx,
            &[PredictionPickRow {
                role: Some("mid".into()),
                ..pick(1, "ally", 0)
            }]
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn file_hors_liste_refusee() {
    let db = base().await;
    let mut tx = db.begin().await.unwrap();
    let ligne = RankSnapshotRow {
        id: 1,
        account_id: 1,
        captured_ms: 1,
        queue: "RANKED_TFT".into(),
        tier: "GOLD".into(),
        division: None,
        lp: 0,
        wins: None,
        losses: None,
        lp_delta: None,
        game_id: None,
    };
    assert!(insert_rank_snapshots(&mut tx, &[ligne]).await.is_err());
}

#[tokio::test]
async fn origin_status_reference_hors_liste_refuses() {
    let db = base().await;
    let mut tx = db.begin().await.unwrap();
    for ligne in [
        CoachingGoalRow {
            origin: "bot".into(),
            ..objectif(2)
        },
        CoachingGoalRow {
            status: "pending".into(),
            ..objectif(2)
        },
        CoachingGoalRow {
            reference: "rank".into(),
            ..objectif(2)
        },
    ] {
        assert!(insert_coaching_goals(&mut tx, &[ligne]).await.is_err());
    }
}

#[tokio::test]
async fn polarity_hors_liste_refusee() {
    let db = base().await;
    let mut tx = db.begin().await.unwrap();
    let ligne = GameFindingRow {
        game_id: 100,
        metric: "deaths".into(),
        polarity: "neutral".into(),
        z: 0.0,
        reference: "norm".into(),
        rank: 1,
    };
    assert!(insert_game_findings(&mut tx, &[ligne]).await.is_err());
}

#[tokio::test]
async fn side_et_slot_hors_liste_refuses() {
    let db = base().await;
    let mut tx = db.begin().await.unwrap();
    assert!(
        insert_prediction_picks(&mut tx, &[pick(1, "team", 0)])
            .await
            .is_err()
    );
    assert!(
        insert_prediction_picks(&mut tx, &[pick(1, "ally", 5)])
            .await
            .is_err()
    );
    assert!(
        insert_prediction_picks(&mut tx, &[pick(1, "ally", -1)])
            .await
            .is_err()
    );
}

#[tokio::test]
async fn outcome_hors_liste_refuse() {
    let db = base().await;
    let refus = sqlx::query!("UPDATE predictions SET outcome = 2 WHERE id = 1")
        .execute(db.pool())
        .await;
    assert!(refus.is_err());
}

#[tokio::test]
async fn prio_et_wave_plan_hors_liste_refuses() {
    let db = base().await;
    let mut tx = db.begin().await.unwrap();
    assert!(
        insert_game_plans(
            &mut tx,
            &[GamePlanRow {
                prio_1: Some("nous".into()),
                ..plan(2)
            }]
        )
        .await
        .is_err()
    );
    assert!(
        insert_game_plans(
            &mut tx,
            &[GamePlanRow {
                wave_plan: Some("push".into()),
                ..plan(3)
            }]
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn booleens_hors_zero_un_refuses() {
    let db = base().await;
    let verdict = sqlx::query!(
        "INSERT INTO goal_verdicts (goal_id, game_id, value, held) VALUES (1, 100, 0.5, 2)"
    )
    .execute(db.pool())
    .await;
    assert!(verdict.is_err());
    let joueur = sqlx::query!(
        "INSERT INTO game_metrics (game_id, participant_id, metric, is_player, value) \
         VALUES (100, 4, 'deaths', 2, 0.0)"
    )
    .execute(db.pool())
    .await;
    assert!(joueur.is_err());
}

#[tokio::test]
async fn suppression_d_un_champion_n_efface_aucune_ligne_personnelle() {
    let db = base().await;
    let mut tx = db.begin().await.unwrap();
    insert_champions(
        &mut tx,
        &[ChampionRow {
            id: 1,
            slug: "Annie".into(),
            name: "Annie".into(),
            title: None,
        }],
    )
    .await
    .unwrap();
    insert_prediction_picks(&mut tx, &[pick(1, "ally", 0)])
        .await
        .unwrap();
    insert_game_plans(&mut tx, &[plan(1)]).await.unwrap();
    insert_game_metrics(&mut tx, &[metrique("top")])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    sqlx::query!("DELETE FROM champions WHERE id = ?", 1)
        .execute(db.pool())
        .await
        .unwrap();

    assert_eq!(list_prediction_picks(&db).await.unwrap().len(), 1);
    assert_eq!(list_game_plans(&db).await.unwrap(), vec![plan(1)]);
    assert_eq!(list_game_metrics(&db).await.unwrap(), vec![metrique("top")]);
    assert_eq!(list_predictions(&db).await.unwrap(), vec![prediction(1)]);
}

#[tokio::test]
async fn brut_de_1_mo_relu_a_l_identique() {
    let db = base().await;
    let game: String = (0..1_000_000_u64)
        .map(|i| char::from(u8::try_from((i * 31 + i / 7) % 94 + 33).unwrap()))
        .collect();
    let brut = RawGame {
        game: game.clone(),
        timeline: Some(game),
        eog: None,
    };
    let mut tx = db.begin().await.unwrap();
    insert_games(&mut tx, &[(partie(200).0, brut.clone())])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(db.raw_game(200).await.unwrap(), Some(brut));
    assert_eq!(db.raw_game(999).await.unwrap(), None);
}

#[tokio::test]
async fn brut_zstd_ou_utf8_invalide_refuse_a_la_lecture() {
    let db = base().await;
    let pas_zstd = b"pas du zstd".to_vec();
    sqlx::query!(
        "INSERT INTO games (id, account_id, queue_id, created_ms, captured_ms, raw_game) \
         VALUES (300, 1, 420, 0, 0, ?)",
        pas_zstd
    )
    .execute(db.pool())
    .await
    .unwrap();
    assert!(db.raw_game(300).await.is_err());

    let non_utf8 = zstd::stream::encode_all(&[0xff_u8][..], 3).unwrap();
    sqlx::query!(
        "INSERT INTO games (id, account_id, queue_id, created_ms, captured_ms, raw_game) \
         VALUES (301, 1, 420, 0, 0, ?)",
        non_utf8
    )
    .execute(db.pool())
    .await
    .unwrap();
    assert!(db.raw_game(301).await.is_err());
}

#[tokio::test]
async fn comptes_et_parties_aller_retour() {
    let db = base().await;
    let mut tx = db.begin().await.unwrap();
    let autre = AccountRow {
        id: 2,
        puuid: "puuid-2".into(),
    };
    insert_accounts(&mut tx, std::slice::from_ref(&autre))
        .await
        .unwrap();
    insert_games(
        &mut tx,
        &[(
            GameRow {
                duration_s: None,
                participant_id: None,
                ..partie(200).0
            },
            partie(200).1,
        )],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(list_accounts(&db).await.unwrap(), vec![compte(), autre]);
    let parties = list_games(&db).await.unwrap();
    assert_eq!(parties.len(), 2);
    assert_eq!(parties[0], partie(100).0);
    assert_eq!(parties[1].duration_s, None);
    assert_eq!(parties[1].participant_id, None);
}

#[tokio::test]
async fn predictions_et_picks_aller_retour() {
    let db = base().await;
    let mut tx = db.begin().await.unwrap();
    let anonyme = PredictionRow {
        id: 2,
        account_id: None,
        game_id: None,
        strategy: None,
        outcome: None,
        recommended_champion_id: None,
        picked_champion_id: None,
        adherence_gap_pts: None,
        ..prediction(2)
    };
    insert_predictions(&mut tx, std::slice::from_ref(&anonyme))
        .await
        .unwrap();
    let picks = vec![
        pick(1, "ally", 0),
        PredictionPickRow {
            role: None,
            ..pick(1, "enemy", 4)
        },
    ];
    insert_prediction_picks(&mut tx, &picks).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        list_predictions(&db).await.unwrap(),
        vec![prediction(1), anonyme]
    );
    assert_eq!(list_prediction_picks(&db).await.unwrap(), picks);
}

#[tokio::test]
async fn rangs_aller_retour() {
    let db = base().await;
    let lignes = vec![
        RankSnapshotRow {
            id: 1,
            account_id: 1,
            captured_ms: 1_700_000_000_000,
            queue: "RANKED_SOLO_5x5".into(),
            tier: "GOLD".into(),
            division: Some("I".into()),
            lp: 42,
            wins: Some(10),
            losses: Some(9),
            lp_delta: Some(-18),
            game_id: Some(100),
        },
        RankSnapshotRow {
            id: 2,
            account_id: 1,
            captured_ms: 1_700_000_100_000,
            queue: "RANKED_FLEX_SR".into(),
            tier: "MASTER".into(),
            division: None,
            lp: 0,
            wins: None,
            losses: None,
            lp_delta: None,
            game_id: None,
        },
    ];
    let mut tx = db.begin().await.unwrap();
    insert_rank_snapshots(&mut tx, &lignes).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(list_rank_snapshots(&db).await.unwrap(), lignes);
}

#[tokio::test]
async fn coaching_aller_retour() {
    let db = base().await;
    let acquis = CoachingGoalRow {
        id: 2,
        status: "acquired".into(),
        origin: "proposed".into(),
        reference: "objective".into(),
        acquired_ms: Some(1_700_000_200_000),
        ..objectif(2)
    };
    let verdict = GoalVerdictRow {
        goal_id: 1,
        game_id: 100,
        value: 0.5,
        held: true,
    };
    let constat = GameFindingRow {
        game_id: 100,
        metric: "deaths".into(),
        polarity: "negative".into(),
        z: -2.5,
        reference: "norm".into(),
        rank: 1,
    };
    let mut tx = db.begin().await.unwrap();
    insert_coaching_goals(&mut tx, std::slice::from_ref(&acquis))
        .await
        .unwrap();
    insert_goal_verdicts(&mut tx, std::slice::from_ref(&verdict))
        .await
        .unwrap();
    insert_game_findings(&mut tx, std::slice::from_ref(&constat))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        list_coaching_goals(&db).await.unwrap(),
        vec![objectif(1), acquis]
    );
    assert_eq!(list_goal_verdicts(&db).await.unwrap(), vec![verdict]);
    assert_eq!(list_game_findings(&db).await.unwrap(), vec![constat]);
}

#[tokio::test]
async fn metriques_impacts_et_plans_aller_retour() {
    let db = base().await;
    let metriques = vec![GameMetricRow {
        participant_id: 3,
        norm_mean: Some(3.5),
        norm_sd: Some(1.25),
        norm_n: Some(120),
        z_norm: Some(-1.0),
        objective_value: Some(0.25),
        objective_sd: Some(0.5),
        objective_source: Some("OneTricks".into()),
        z_objective: Some(0.5),
        grid_version: Some(2),
        ..metrique("top")
    }];
    // Pas de clé primaire : deux impacts identiques sont acceptés (97 doublons réels).
    let impact = GameImpactRow {
        game_id: 100,
        participant_id: 3,
        event_ms: 60_000,
        event_type: "kill".into(),
        delta_p: 0.02,
        model_version: "wp-test".into(),
    };
    let impacts = vec![impact.clone(), impact];
    let mut tx = db.begin().await.unwrap();
    insert_game_metrics(&mut tx, &metriques).await.unwrap();
    insert_game_impacts(&mut tx, &impacts).await.unwrap();
    insert_game_plans(&mut tx, &[plan(1)]).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(list_game_metrics(&db).await.unwrap(), metriques);
    assert_eq!(list_game_impacts(&db).await.unwrap(), impacts);
    assert_eq!(list_game_plans(&db).await.unwrap(), vec![plan(1)]);
}

// --- Réglages, pools et artefacts (`0002_personal.sql`) ---

fn pool(id: i64, name: &str, role: Option<&str>) -> PoolRow {
    PoolRow {
        id,
        name: name.into(),
        role: role.map(Into::into),
        description: None,
    }
}

/// Base en mémoire avec le pool 1 (`GRIND`, top), référencé par les réglages.
async fn base_pools() -> Db {
    let db = Db::open_in_memory().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    insert_pools(&mut tx, &[pool(1, "GRIND", Some("top"))])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    db
}

fn reglages() -> SettingsRow {
    SettingsRow {
        id: 1,
        auto_hover: Some(true),
        auto_accept_queue: Some(false),
        auto_ban_hover: None,
        active_pool_id: Some(1),
        motion: Some("complet".into()),
        active_strategy: Some("Arbre".into()),
        meta_role: Some("top".into()),
        scrape_tier: Some("emerald_plus".into()),
    }
}

#[tokio::test]
async fn settings_id_2_refuse() {
    let db = base_pools().await;
    let mut tx = db.begin().await.unwrap();
    assert!(
        insert_settings(
            &mut tx,
            &SettingsRow {
                id: 2,
                ..reglages()
            }
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn artefact_hors_liste_ou_json_invalide_refuse() {
    let db = Db::open_in_memory().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    let nom_inconnu = ArtifactRow {
        name: "embeddings".into(),
        version: "v1".into(),
        content: "{}".into(),
        created_ms: 1,
    };
    assert!(insert_artifacts(&mut tx, &[nom_inconnu]).await.is_err());
    let json_invalide = ArtifactRow {
        name: "winprob".into(),
        version: "v1".into(),
        content: "pas du json".into(),
        created_ms: 1,
    };
    assert!(insert_artifacts(&mut tx, &[json_invalide]).await.is_err());
}

#[tokio::test]
async fn doublon_pool_champion_refuse() {
    let db = base_pools().await;
    let mut tx = db.begin().await.unwrap();
    insert_pool_champions(
        &mut tx,
        &[PoolChampionRow {
            pool_id: 1,
            position: 0,
            champion_id: 7,
        }],
    )
    .await
    .unwrap();
    let doublon = PoolChampionRow {
        pool_id: 1,
        position: 1,
        champion_id: 7,
    };
    assert!(insert_pool_champions(&mut tx, &[doublon]).await.is_err());
}

#[tokio::test]
async fn poste_hors_liste_refuse_dans_pools_et_reglages() {
    let db = base_pools().await;
    let mut tx = db.begin().await.unwrap();
    assert!(
        insert_pools(&mut tx, &[pool(2, "Mid", Some("mid"))])
            .await
            .is_err()
    );
    assert!(
        insert_role_pools(
            &mut tx,
            &[RolePoolRow {
                role: "mid".into(),
                pool_id: 1,
            }]
        )
        .await
        .is_err()
    );
    assert!(
        insert_settings(
            &mut tx,
            &SettingsRow {
                meta_role: Some("mid".into()),
                ..reglages()
            }
        )
        .await
        .is_err()
    );
    assert!(
        insert_pool_exclusions(
            &mut tx,
            &[PoolExclusionRow {
                role: "mid".into(),
                champion_id: 4,
            }]
        )
        .await
        .is_err()
    );
    assert!(
        insert_pool_swipes(
            &mut tx,
            &[PoolSwipeRow {
                role: "mid".into(),
                champion_id: 5,
                data_version_ms: 1,
            }]
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn booleens_hors_zero_un_refuses_dans_reglages() {
    let db = base_pools().await;
    let reglage = sqlx::query!("INSERT INTO settings (id, auto_hover) VALUES (1, 2)")
        .execute(db.pool())
        .await;
    assert!(reglage.is_err());
    let strategie = sqlx::query!(
        "INSERT INTO strategies (name, force, duel, other, synergy, mastery, search) \
         VALUES ('X', 1.0, 1.0, 1.0, 1.0, 1.0, 2)"
    )
    .execute(db.pool())
    .await;
    assert!(strategie.is_err());
}

#[tokio::test]
async fn pools_aller_retour() {
    let db = Db::open_in_memory().await.unwrap();
    let pools = vec![
        pool(1, "GRIND", Some("top")),
        PoolRow {
            description: Some("Sans rôle figé".into()),
            ..pool(2, "Divers", None)
        },
    ];
    let champions = vec![
        PoolChampionRow {
            pool_id: 1,
            position: 0,
            champion_id: 1,
        },
        PoolChampionRow {
            pool_id: 1,
            position: 1,
            champion_id: 2,
        },
        PoolChampionRow {
            pool_id: 2,
            position: 0,
            champion_id: 3,
        },
    ];
    let roles = vec![RolePoolRow {
        role: "top".into(),
        pool_id: 1,
    }];
    let exclusions = vec![PoolExclusionRow {
        role: "middle".into(),
        champion_id: 4,
    }];
    let swipes = vec![PoolSwipeRow {
        role: "top".into(),
        champion_id: 5,
        data_version_ms: 1_700_000_000_000,
    }];
    let mut tx = db.begin().await.unwrap();
    insert_pools(&mut tx, &pools).await.unwrap();
    insert_pool_champions(&mut tx, &champions).await.unwrap();
    insert_role_pools(&mut tx, &roles).await.unwrap();
    insert_pool_exclusions(&mut tx, &exclusions).await.unwrap();
    insert_pool_swipes(&mut tx, &swipes).await.unwrap();
    tx.commit().await.unwrap();

    assert_eq!(list_pools(&db).await.unwrap(), pools);
    assert_eq!(list_pool_champions(&db).await.unwrap(), champions);
    assert_eq!(list_role_pools(&db).await.unwrap(), roles);
    assert_eq!(list_pool_exclusions(&db).await.unwrap(), exclusions);
    assert_eq!(list_pool_swipes(&db).await.unwrap(), swipes);
}

#[tokio::test]
async fn reglages_et_strategies_aller_retour() {
    let db = base_pools().await;
    assert_eq!(list_settings(&db).await.unwrap(), None);
    let strategies = vec![
        StrategyRow {
            name: "PresqueComplet".into(),
            force: 1.0,
            duel: 1.0,
            other: 1.0,
            synergy: 1.0,
            mastery: 0.0,
            search: true,
        },
        StrategyRow {
            name: "WIN LANE".into(),
            force: 1.0,
            duel: 3.0,
            other: 0.25,
            synergy: 0.0,
            mastery: 0.0,
            search: false,
        },
    ];
    let mut tx = db.begin().await.unwrap();
    insert_settings(&mut tx, &reglages()).await.unwrap();
    insert_strategies(&mut tx, &strategies).await.unwrap();
    tx.commit().await.unwrap();

    assert_eq!(list_settings(&db).await.unwrap(), Some(reglages()));
    assert_eq!(list_strategies(&db).await.unwrap(), strategies);
}

#[tokio::test]
async fn artefacts_aller_retour() {
    let db = Db::open_in_memory().await.unwrap();
    let lignes = vec![
        ArtifactRow {
            name: "calibration".into(),
            version: "spec43-v1+cal1".into(),
            content: r#"{"K_MATCHUP": 0.5}"#.into(),
            created_ms: 1,
        },
        ArtifactRow {
            name: "winprob".into(),
            version: "2026-11-07".into(),
            content: "{}".into(),
            created_ms: 2,
        },
    ];
    let mut tx = db.begin().await.unwrap();
    insert_artifacts(&mut tx, &lignes).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(list_artifacts(&db).await.unwrap(), lignes);
}

#[tokio::test]
async fn type_errone_refuse_dans_chaque_table_reglage_strict() {
    // Même méthode que `type_errone_refuse_dans_chaque_table_strict` : `STRICT` se vérifie par
    // le refus d'un texte dans une colonne `INTEGER` ou `REAL`.
    let db = base_pools().await;
    let refus = [
        sqlx::query!("INSERT INTO pools (id, name) VALUES ('x', 'Y')")
            .execute(db.pool())
            .await
            .err()
            .map(|e| e.to_string()),
        sqlx::query!(
            "INSERT INTO pool_champions (pool_id, position, champion_id) VALUES (1, 'x', 1)"
        )
        .execute(db.pool())
        .await
        .err()
        .map(|e| e.to_string()),
        sqlx::query!("INSERT INTO settings (id, active_pool_id) VALUES (1, 'x')")
            .execute(db.pool())
            .await
            .err()
            .map(|e| e.to_string()),
        sqlx::query!("INSERT INTO role_pools (role, pool_id) VALUES ('top', 'x')")
            .execute(db.pool())
            .await
            .err()
            .map(|e| e.to_string()),
        sqlx::query!(
            "INSERT INTO strategies (name, force, duel, other, synergy, mastery, search) \
             VALUES ('X', 'x', 1.0, 1.0, 1.0, 1.0, 1)"
        )
        .execute(db.pool())
        .await
        .err()
        .map(|e| e.to_string()),
        sqlx::query!("INSERT INTO pool_exclusions (role, champion_id) VALUES ('top', 'x')")
            .execute(db.pool())
            .await
            .err()
            .map(|e| e.to_string()),
        sqlx::query!(
            "INSERT INTO pool_swipes (role, champion_id, data_version_ms) VALUES ('top', 1, 'x')"
        )
        .execute(db.pool())
        .await
        .err()
        .map(|e| e.to_string()),
        sqlx::query!(
            "INSERT INTO model_artifacts (name, version, content, created_ms) \
             VALUES ('winprob', 'v1', '{}', 'x')"
        )
        .execute(db.pool())
        .await
        .err()
        .map(|e| e.to_string()),
    ];
    for (table, message) in [
        "pools",
        "pool_champions",
        "settings",
        "role_pools",
        "strategies",
        "pool_exclusions",
        "pool_swipes",
        "model_artifacts",
    ]
    .into_iter()
    .zip(refus)
    {
        let message = message.unwrap_or_else(|| panic!("{table} accepte un type erroné"));
        // « cannot store » hors clé `INTEGER PRIMARY KEY`, « datatype mismatch » sur elle.
        assert!(
            message.contains("cannot store") || message.contains("datatype mismatch"),
            "{table} : {message}"
        );
    }
}

fn scrape_run(status: &str) -> ScrapeRunRow {
    ScrapeRunRow {
        id: 0,
        started_ms: 1_000,
        finished_ms: 2_000,
        status: status.into(),
        window: "14".into(),
        tier: "master_plus".into(),
        pages_ok: 3,
        pages_failed: 1,
        matchups: 10,
        synergies: 8,
        lanes: r#"{"top": {"success": 2, "failed": 1, "total": 3, "duration_s": 1.5}}"#.into(),
        warnings: r#"["1 champion(s) sous 75 matchups : 1"]"#.into(),
        error: None,
    }
}

#[tokio::test]
async fn scrape_runs_aller_retour_et_id_attribue() {
    let db = Db::open_in_memory().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    let first = insert_scrape_run(&mut tx, &scrape_run("ok")).await.unwrap();
    let second = insert_scrape_run(&mut tx, &scrape_run("partial"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(second > first);
    let runs = list_scrape_runs(&db).await.unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(
        runs[1],
        ScrapeRunRow {
            id: second,
            ..scrape_run("partial")
        }
    );
}

#[tokio::test]
async fn scrape_runs_strict_statut_et_json_controles() {
    let db = Db::open_in_memory().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    assert!(
        insert_scrape_run(&mut tx, &scrape_run("aborted"))
            .await
            .is_err()
    );
    let invalid = ScrapeRunRow {
        lanes: "{pas du json".into(),
        ..scrape_run("ok")
    };
    assert!(insert_scrape_run(&mut tx, &invalid).await.is_err());
    let message = sqlx::query!(
        "INSERT INTO scrape_runs (started_ms, finished_ms, status, \"window\", tier, pages_ok, \
         pages_failed, matchups, synergies, lanes, warnings) \
         VALUES ('tôt', 2, 'ok', '14', 'master_plus', 0, 0, 0, 0, '{}', '[]')"
    )
    .execute(&mut *tx)
    .await
    .err()
    .map(|e| e.to_string())
    .expect("scrape_runs accepte un type erroné");
    assert!(message.contains("cannot store"), "{message}");
}

#[tokio::test]
async fn replace_scraped_remplace_et_supprime_les_absents() {
    let db = base_avec_champions().await;
    let mut tx = db.begin().await.unwrap();
    insert_matchups(&mut tx, &[matchup("top")]).await.unwrap();
    insert_champion_scores(&mut tx, &[score("all")])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // Annie (1) reste, renommée ; Olaf (2) disparaît de DDragon ; Ahri (103) arrive.
    let annie = ChampionRow {
        id: 1,
        slug: "Annie".into(),
        name: "Annie2".into(),
        title: None,
    };
    let ahri = ChampionRow {
        id: 103,
        slug: "Ahri".into(),
        name: "Ahri".into(),
        title: None,
    };
    let duel = MatchupRow {
        enemy_id: 103,
        ..matchup("middle")
    };
    let synergie_ahri = SynergyRow {
        ally_id: 103,
        ..synergie("support")
    };
    let roles = [ChampionRoleRow {
        champion_id: 103,
        role: "middle".into(),
        share: 90.0,
    }];
    let mut tx = db.begin().await.unwrap();
    replace_scraped(
        &mut tx,
        &[annie.clone(), ahri.clone()],
        &roles,
        std::slice::from_ref(&duel),
        std::slice::from_ref(&synergie_ahri),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(list_champions(&db).await.unwrap(), vec![annie, ahri]);
    assert_eq!(list_champion_roles(&db).await.unwrap(), roles.to_vec());
    assert_eq!(list_matchups(&db).await.unwrap(), vec![duel]);
    assert_eq!(list_synergies(&db).await.unwrap(), vec![synergie_ahri]);
    // Le score d'Annie (champion conservé) reste.
    assert_eq!(list_champion_scores(&db).await.unwrap().len(), 1);
}

#[tokio::test]
async fn valeurs_derivees_upsert_et_relecture() {
    let db = base().await;
    assert_eq!(get_derived(&db, DerivedKey::ShrinkK).await.unwrap(), None);
    let mut tx = db.begin().await.unwrap();
    put_derived(&mut tx, DerivedKey::ShrinkK, &json!({"matchups": 900.5}), 1)
        .await
        .unwrap();
    put_derived(
        &mut tx,
        DerivedKey::ShrinkK,
        &json!({"matchups": 1000.0}),
        2,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let relue = get_derived(&db, DerivedKey::ShrinkK)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(relue.value, json!({"matchups": 1000.0}));
    assert_eq!(relue.computed_ms, 2);
    assert_eq!(get_derived(&db, DerivedKey::PickOrder).await.unwrap(), None);
}

#[tokio::test]
async fn valeurs_derivees_cle_hors_liste_et_json_invalide_refuses() {
    let db = base().await;
    let mut tx = db.begin().await.unwrap();
    let cle = sqlx::query!(
        "INSERT INTO derived_values (key, value, computed_ms) VALUES ('shrink_k_matchup', '{}', 1)"
    )
    .execute(&mut *tx)
    .await;
    assert!(cle.is_err(), "clé hors liste acceptée");
    let json = sqlx::query!(
        "INSERT INTO derived_values (key, value, computed_ms) VALUES ('shrink_k', '{pas du json', 1)"
    )
    .execute(&mut *tx)
    .await;
    assert!(json.is_err(), "JSON invalide accepté");
    let type_errone = sqlx::query!(
        "INSERT INTO derived_values (key, value, computed_ms) VALUES ('pick_order', '[]', 'x')"
    )
    .execute(&mut *tx)
    .await
    .err()
    .map(|e| e.to_string())
    .unwrap_or_default();
    assert!(type_errone.contains("cannot store"), "{type_errone}");
}

#[tokio::test]
async fn predictions_labellisees_comptees_par_version() {
    let db = base().await;
    let mut tx = db.begin().await.unwrap();
    let ligne = |id: i64, version: &str, outcome: Option<bool>| PredictionRow {
        account_id: None,
        game_id: None,
        model_version: version.into(),
        outcome,
        ..prediction(id)
    };
    let lignes = [
        ligne(11, "spec43-v1", Some(true)),
        ligne(12, "spec43-v1", Some(false)),
        ligne(13, "spec43-v1", None),
        ligne(14, "b7-v1", Some(true)),
    ];
    insert_predictions(&mut tx, &lignes).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(count_labelled(&db, Some("spec43-v1")).await.unwrap(), 2);
    assert_eq!(count_labelled(&db, Some("b7-v1")).await.unwrap(), 1);
    assert_eq!(count_labelled(&db, Some("inconnue")).await.unwrap(), 0);
    // `base()` pose déjà une prédiction labellisée (`wp-test`).
    assert_eq!(count_labelled(&db, None).await.unwrap(), 4);
}

#[tokio::test]
async fn archive_vide_relue_et_illisible_ecartee() {
    let db = base_avec_champions().await;
    let mut tx = db.begin().await.unwrap();
    archive_current(&mut tx).await.unwrap();
    insert_matchups(&mut tx, &[matchup("top")]).await.unwrap();
    archive_current(&mut tx).await.unwrap();
    archive_current(&mut tx).await.unwrap();
    tx.commit().await.unwrap();

    // Sans matchup, rien n'est archivé : il en reste deux.
    let archives = list_archives(&db).await.unwrap();
    assert_eq!(archives.len(), 2);
    assert_eq!(archives[0].content.matchups, vec![matchup("top")]);
    assert_eq!(list_archive_versions(&db).await.unwrap(), [0, 0]);

    sqlx::query!("UPDATE scrape_archives SET content = X'00' WHERE id = 1")
        .execute(db.pool())
        .await
        .unwrap();
    assert_eq!(list_archives(&db).await.unwrap().len(), 1);
    // Les versions se lisent sans décoder le contenu : l'archive illisible y reste.
    assert_eq!(list_archive_versions(&db).await.unwrap().len(), 2);
}
