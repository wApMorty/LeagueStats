//! Import de la base Python (SPEC-62 §4.5, §4.6). Chaque test construit sa base source dans un
//! `tempfile` depuis le DDL réel (`fixtures/legacy_schema.sql`) ; jamais `data/`.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use ls_db::legacy::{ImportError, LegacySource, Scope, import, import_final, parse_timestamp_ms};
use ls_db::repo::artifacts::{ArtifactRow, list_artifacts};
use ls_db::repo::coaching::{
    CoachingGoalRow, GameFindingRow, GoalVerdictRow, list_coaching_goals, list_game_findings,
    list_goal_verdicts,
};
use ls_db::repo::games::{
    AccountRow, GameImpactRow, GameMetricRow, GameRow, RawGame, list_accounts, list_game_impacts,
    list_game_metrics, list_games,
};
use ls_db::repo::plans::{GamePlanRow, list_game_plans};
use ls_db::repo::pools::{
    PoolChampionRow, PoolExclusionRow, PoolRow, PoolSwipeRow, RolePoolRow, list_pool_champions,
    list_pool_exclusions, list_pool_swipes, list_pools, list_role_pools,
};
use ls_db::repo::predictions::{
    PredictionPickRow, PredictionRow, list_prediction_picks, list_predictions,
};
use ls_db::repo::ranks::{RankSnapshotRow, list_rank_snapshots};
use ls_db::repo::reference::{ChampionRow, insert_champions, list_champions, list_matchups};
use ls_db::repo::settings::{
    SettingsRow, StrategyRow, imported_from, list_settings, list_strategies,
};
use ls_db::{CrawlDb, Db};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, SqliteConnection};

const LEGACY_DDL: &str = include_str!("fixtures/legacy_schema.sql");
const BOTH: Scope = Scope {
    reference: true,
    personal: true,
};
const PERSONAL: Scope = Scope {
    reference: false,
    personal: true,
};
const REFERENCE: Scope = Scope {
    reference: true,
    personal: false,
};

const SEED_REFERENCE: &str = "
INSERT INTO champions (id, key, name, title) VALUES (1, 'Aatrox', 'Aatrox', 'the Darkin Blade'), (2, 'Ahri', 'Ahri', NULL);
INSERT INTO champion_lanes (champion, lane, share) VALUES (1, 'top', 0.9);
INSERT INTO matchups (id, champion, enemy, winrate, delta1, delta2, pickrate, games, lane) VALUES (1, 1, 2, 0.5, 0.01, 0.02, 0.1, 100, 'top');
INSERT INTO synergies (id, champion, ally, winrate, delta1, delta2, pickrate, games, lane) VALUES (1, 1, 2, 0.51, 0.0, 0.0, 0.2, 50, 'top');
INSERT INTO champion_scores (id, lane, avg_delta2, variance, coverage, peak_impact, volatility, target_ratio) VALUES (1, 'all', 0.1, NULL, 0.5, NULL, NULL, NULL);
";

const SEED_PERSONAL: &str = "
INSERT INTO game_records (game_id, queue_id, game_creation_utc, duration_s, player_participant_id, raw_game, raw_timeline, raw_eog, captured_utc, puuid) VALUES
 (100, 420, '2026-12-01 10:00:00.5', 1800, 3, '{\"game\":100}', NULL, '{\"eog\":100}', '2026-12-01 10:30:00', 'pu-b'),
 (101, 420, '2026-12-02T10:00:00+00:00', NULL, NULL, '{\"game\":101}', '{\"tl\":101}', NULL, '2026-12-02T10:30:00.250000+00:00', 'pu-a');
INSERT INTO predictions (id, created_utc, ally_champions, enemy_champions, ally_lanes, predicted_probability, model_version, outcome, game_id, strategy, puuid, recommended_champion_id, picked_champion_id, adherence_gap_pts) VALUES
 (7, '2026-12-03 09:00:00.123456', '1,2,3,4,5', '6,7,8,9,10', 'top,jungle,middle,bottom,support', 0.61, 'wp-1', 1, 100, 'Arbre', 'pu-b', 2, 3, 0.4),
 (8, '2026-12-03 09:10:00', '1,2,3,4,5', '6,7,8,9,10', NULL, 0.5, 'wp-1', NULL, NULL, NULL, NULL, NULL, NULL, NULL);
INSERT INTO rank_snapshots (id, captured_utc, queue, tier, division, lp, wins, losses, lp_delta, game_id, puuid) VALUES (1, '2026-12-01 10:31:00', 'RANKED_SOLO_5x5', 'GOLD', 'II', 45, 10, 8, 15, 100, 'pu-b');
INSERT INTO coaching_goals (id, metric, role, target, origin, status, reference, started_utc, acquired_utc) VALUES (1, 'cs_min', 'top', 7.5, 'player', 'active', 'norm', '2026-12-01 00:00:00', NULL);
INSERT INTO goal_verdicts (goal_id, game_id, value, held) VALUES (1, 100, 0.8, 1);
INSERT INTO game_findings (game_id, metric, polarity, z, reference, rank) VALUES (100, 'vision', 'negative', -1.5, 'norm', 1);
INSERT INTO game_metrics (game_id, participant_id, metric, is_player, role, champion_id, value, norm_mean, norm_sd, norm_n, z_norm, objective_value, objective_sd, objective_source, z_objective, grid_version) VALUES (100, 3, 'kda', 1, 'top', 266, 4.2, 3.1, 1.1, 50, 0.9, NULL, NULL, NULL, NULL, 2);
INSERT INTO game_impact (game_id, participant_id, event_time_ms, event_type, delta_p, model_version) VALUES (100, 3, 1500, 'kill', 0.05, 'wp-1'), (100, 3, 1500, 'kill', 0.05, 'wp-1');
INSERT INTO game_plans (id, champion, role, opponent, identity, power_spikes, prio_1, prio_2, prio_3, prio_note, wave_plan, wave_note, threats, mid_game, source, updated_utc) VALUES (1, 266, 'top', 0, 'identité', NULL, 'moi', NULL, NULL, NULL, 'crash_3', NULL, NULL, NULL, 'manuel', '2026-12-04T08:00:00+00:00');
";

/// Rejoue le DDL réel. Le fichier est trié par nom (SPEC-62 §4.6) : des index y précèdent leur
/// table, donc les `CREATE TABLE` passent d'abord, puis le reste.
async fn replay_ddl(conn: &mut SqliteConnection) {
    let statements: Vec<String> = LEGACY_DDL
        .split(";\n")
        .filter(|s| !s.trim().is_empty())
        .map(|s| format!("{s};"))
        .collect();
    for tables_first in [true, false] {
        for statement in statements
            .iter()
            .filter(|s| s.contains("CREATE TABLE") == tables_first)
        {
            sqlx::raw_sql(sqlx::AssertSqlSafe(statement.as_str()))
                .execute(&mut *conn)
                .await
                .unwrap();
        }
    }
}

/// Crée `dir/db.db` : DDL réel, `alembic_version` au head, puis les `seeds` dans l'ordre.
async fn legacy_db(dir: &Path, seeds: &[&'static str]) -> PathBuf {
    let path = dir.join("db.db");
    let options = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true);
    let mut conn = SqliteConnection::connect_with(&options).await.unwrap();
    replay_ddl(&mut conn).await;
    sqlx::raw_sql("INSERT INTO alembic_version (version_num) VALUES ('c4e9a1f7b2d3');")
        .execute(&mut conn)
        .await
        .unwrap();
    for seed in seeds {
        sqlx::raw_sql(*seed).execute(&mut conn).await.unwrap();
    }
    conn.close().await.unwrap();
    path
}

fn source(path: PathBuf) -> LegacySource {
    LegacySource {
        db: path,
        json_dir: None,
        model: None,
    }
}

/// Écrit `text` dans `dir/name`.
fn write_file(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).unwrap();
}

fn pick(
    prediction_id: i64,
    side: &str,
    slot: i64,
    champion_id: i64,
    role: Option<&str>,
) -> PredictionPickRow {
    PredictionPickRow {
        prediction_id,
        side: side.to_owned(),
        slot,
        champion_id,
        role: role.map(str::to_owned),
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn aller_retour_des_tables_personnelles() {
    let dir = tempfile::tempdir().unwrap();
    let path = legacy_db(dir.path(), &[SEED_REFERENCE, SEED_PERSONAL]).await;
    let db = Db::open_in_memory().await.unwrap();

    let report = import(&source(path), &db, BOTH).await.unwrap();

    assert_eq!(
        list_accounts(&db).await.unwrap(),
        vec![
            AccountRow {
                id: 1,
                puuid: "pu-a".into()
            },
            AccountRow {
                id: 2,
                puuid: "pu-b".into()
            },
        ]
    );
    assert_eq!(
        list_games(&db).await.unwrap(),
        vec![
            GameRow {
                id: 100,
                account_id: 2,
                queue_id: 420,
                created_ms: 1_796_119_200_500,
                duration_s: Some(1800),
                participant_id: Some(3),
                captured_ms: 1_796_121_000_000,
            },
            GameRow {
                id: 101,
                account_id: 1,
                queue_id: 420,
                created_ms: 1_796_205_600_000,
                duration_s: None,
                participant_id: None,
                captured_ms: 1_796_207_400_250,
            },
        ]
    );
    let raw = db.raw_game(100).await.unwrap().unwrap();
    assert_eq!(
        raw,
        RawGame {
            game: "{\"game\":100}".into(),
            timeline: None,
            eog: Some("{\"eog\":100}".into()),
        }
    );
    assert_eq!(
        list_predictions(&db).await.unwrap(),
        vec![
            PredictionRow {
                id: 7,
                account_id: Some(2),
                created_ms: 1_796_288_400_123,
                game_id: Some(100),
                strategy: Some("Arbre".into()),
                model_version: "wp-1".into(),
                probability: 0.61,
                outcome: Some(true),
                recommended_champion_id: Some(2),
                picked_champion_id: Some(3),
                adherence_gap_pts: Some(0.4),
            },
            PredictionRow {
                id: 8,
                account_id: None,
                created_ms: 1_796_289_000_000,
                game_id: None,
                strategy: None,
                model_version: "wp-1".into(),
                probability: 0.5,
                outcome: None,
                recommended_champion_id: None,
                picked_champion_id: None,
                adherence_gap_pts: None,
            },
        ]
    );
    let mut picks = Vec::new();
    for (prediction, allies) in [
        (
            7,
            [
                (1, Some("top")),
                (2, Some("jungle")),
                (3, Some("middle")),
                (4, Some("bottom")),
                (5, Some("support")),
            ],
        ),
        (8, [(1, None), (2, None), (3, None), (4, None), (5, None)]),
    ] {
        for (slot, (champion, role)) in allies.into_iter().enumerate() {
            picks.push(pick(
                prediction,
                "ally",
                i64::try_from(slot).unwrap(),
                champion,
                role,
            ));
        }
        for (slot, champion) in (6..=10).enumerate() {
            picks.push(pick(
                prediction,
                "enemy",
                i64::try_from(slot).unwrap(),
                champion,
                None,
            ));
        }
    }
    assert_eq!(list_prediction_picks(&db).await.unwrap(), picks);
    assert_eq!(
        list_rank_snapshots(&db).await.unwrap(),
        vec![RankSnapshotRow {
            id: 1,
            account_id: 2,
            captured_ms: 1_796_121_060_000,
            queue: "RANKED_SOLO_5x5".into(),
            tier: "GOLD".into(),
            division: Some("II".into()),
            lp: 45,
            wins: Some(10),
            losses: Some(8),
            lp_delta: Some(15),
            game_id: Some(100),
        }]
    );
    assert_eq!(
        list_coaching_goals(&db).await.unwrap(),
        vec![CoachingGoalRow {
            id: 1,
            metric: "cs_min".into(),
            role: "top".into(),
            target: 7.5,
            origin: "player".into(),
            status: "active".into(),
            reference: "norm".into(),
            started_ms: 1_796_083_200_000,
            acquired_ms: None,
        }]
    );
    assert_eq!(
        list_goal_verdicts(&db).await.unwrap(),
        vec![GoalVerdictRow {
            goal_id: 1,
            game_id: 100,
            value: 0.8,
            held: true
        }]
    );
    assert_eq!(
        list_game_findings(&db).await.unwrap(),
        vec![GameFindingRow {
            game_id: 100,
            metric: "vision".into(),
            polarity: "negative".into(),
            z: -1.5,
            reference: "norm".into(),
            rank: 1,
        }]
    );
    assert_eq!(
        list_game_metrics(&db).await.unwrap(),
        vec![GameMetricRow {
            game_id: 100,
            participant_id: 3,
            metric: "kda".into(),
            is_player: true,
            role: Some("top".into()),
            champion_id: Some(266),
            value: 4.2,
            norm_mean: Some(3.1),
            norm_sd: Some(1.1),
            norm_n: Some(50),
            z_norm: Some(0.9),
            objective_value: None,
            objective_sd: None,
            objective_source: None,
            z_objective: None,
            grid_version: Some(2),
        }]
    );
    let impact = GameImpactRow {
        game_id: 100,
        participant_id: 3,
        event_ms: 1500,
        event_type: "kill".into(),
        delta_p: 0.05,
        model_version: "wp-1".into(),
    };
    assert_eq!(
        list_game_impacts(&db).await.unwrap(),
        vec![impact.clone(), impact]
    );
    assert_eq!(
        list_game_plans(&db).await.unwrap(),
        vec![GamePlanRow {
            id: 1,
            champion_id: 266,
            role: "top".into(),
            opponent_id: 0,
            identity: Some("identité".into()),
            power_spikes: None,
            prio_1: Some("moi".into()),
            prio_2: None,
            prio_3: None,
            prio_note: None,
            wave_plan: Some("crash_3".into()),
            wave_note: None,
            threats: None,
            mid_game: None,
            source: Some("manuel".into()),
            updated_ms: 1_796_371_200_000,
        }]
    );
    assert!(report.raw_bytes_before > 0);
    assert!(report.raw_bytes_after > 0);
    assert!(
        report
            .tables
            .iter()
            .any(|t| t.name == "game_impacts" && t.written == 2)
    );
}

#[tokio::test]
async fn deux_formes_d_horodatage_et_valeur_illisible() {
    let dir = tempfile::tempdir().unwrap();
    let naive = "INSERT INTO game_records (game_id, queue_id, game_creation_utc, raw_game, captured_utc, puuid) VALUES (100, 420, '2026-12-01 10:00:00', '{}', '2026-12-01T10:30:00.250000+00:00', 'pu-a');";
    let path = legacy_db(dir.path(), &[SEED_REFERENCE, naive]).await;
    let db = Db::open_in_memory().await.unwrap();
    import(&source(path), &db, BOTH).await.unwrap();
    let games = list_games(&db).await.unwrap();
    assert_eq!(games[0].created_ms, 1_796_119_200_000);
    assert_eq!(games[0].captured_ms, 1_796_121_000_250);

    let bad = "INSERT INTO game_records (game_id, queue_id, game_creation_utc, raw_game, captured_utc, puuid) VALUES (100, 420, 'pas une date', '{}', '2026-12-01 10:30:00', 'pu-a');";
    let dir2 = tempfile::tempdir().unwrap();
    let path = legacy_db(dir2.path(), &[SEED_REFERENCE, bad]).await;
    let db = Db::open_in_memory().await.unwrap();
    let err = import(&source(path), &db, BOTH).await.unwrap_err();
    assert!(
        matches!(&err, ImportError::BadTimestamp { table: "game_records", key, value }
            if key == "100" && value == "pas une date"),
        "{err}"
    );
    assert!(list_games(&db).await.unwrap().is_empty());
    assert!(list_champions(&db).await.unwrap().is_empty());
}

#[tokio::test]
async fn prediction_dont_la_partie_n_existe_pas_est_importee() {
    let dir = tempfile::tempdir().unwrap();
    let orphan = "INSERT INTO predictions (id, created_utc, ally_champions, enemy_champions, predicted_probability, model_version, game_id, puuid) VALUES (9, '2026-12-03 09:00:00', '1,2,3,4,5', '6,7,8,9,10', 0.5, 'wp-1', 999, 'pu-a');";
    let path = legacy_db(dir.path(), &[SEED_REFERENCE, orphan]).await;
    let db = Db::open_in_memory().await.unwrap();
    import(&source(path), &db, BOTH).await.unwrap();
    let predictions = list_predictions(&db).await.unwrap();
    assert_eq!(predictions.len(), 1);
    assert_eq!(predictions[0].game_id, Some(999));
}

#[tokio::test]
async fn puuid_repetes_donnent_un_seul_compte() {
    let dir = tempfile::tempdir().unwrap();
    let seed = "
INSERT INTO game_records (game_id, queue_id, game_creation_utc, raw_game, captured_utc, puuid) VALUES
 (1, 420, '2026-12-01 10:00:00', '{}', '2026-12-01 10:00:00', 'pu-x'),
 (2, 420, '2026-12-01 11:00:00', '{}', '2026-12-01 11:00:00', 'pu-x'),
 (3, 420, '2026-12-01 12:00:00', '{}', '2026-12-01 12:00:00', 'pu-y');
INSERT INTO rank_snapshots (id, captured_utc, queue, tier, lp, puuid) VALUES (1, '2026-12-01 13:00:00', 'RANKED_SOLO_5x5', 'GOLD', 1, 'pu-x');
INSERT INTO predictions (id, created_utc, ally_champions, enemy_champions, predicted_probability, model_version, puuid) VALUES (5, '2026-12-01 14:00:00', '1,2,3,4,5', '6,7,8,9,10', 0.5, 'wp-1', 'pu-y');
";
    let path = legacy_db(dir.path(), &[SEED_REFERENCE, seed]).await;
    let db = Db::open_in_memory().await.unwrap();
    import(&source(path), &db, BOTH).await.unwrap();
    assert_eq!(
        list_accounts(&db).await.unwrap(),
        vec![
            AccountRow {
                id: 1,
                puuid: "pu-x".into()
            },
            AccountRow {
                id: 2,
                puuid: "pu-y".into()
            },
        ]
    );
}

#[tokio::test]
async fn brut_de_un_mo_relu_a_l_identique() {
    let dir = tempfile::tempdir().unwrap();
    let path = legacy_db(
        dir.path(),
        &[
            SEED_REFERENCE,
            "INSERT INTO game_records (game_id, queue_id, game_creation_utc, raw_game, captured_utc, puuid) VALUES (100, 420, '2026-12-01 10:00:00', '', '2026-12-01 10:00:00', 'pu-a');",
        ],
    )
    .await;
    let big = "0123456789abcdef".repeat(65_536);
    let timeline = "tl".repeat(1000);
    let options = SqliteConnectOptions::new().filename(&path);
    let mut conn = SqliteConnection::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE game_records SET raw_game = ?, raw_timeline = ? WHERE game_id = 100")
        .bind(big.clone())
        .bind(timeline.clone())
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();

    let db = Db::open_in_memory().await.unwrap();
    let report = import(&source(path), &db, BOTH).await.unwrap();

    let raw = db.raw_game(100).await.unwrap().unwrap();
    assert_eq!(raw.game, big);
    assert_eq!(raw.timeline, Some(timeline.clone()));
    assert_eq!(
        report.raw_bytes_before,
        u64::try_from(big.len() + timeline.len()).unwrap()
    );
    assert!(report.raw_bytes_after < report.raw_bytes_before);
}

#[tokio::test]
async fn alembic_different_refuse() {
    let dir = tempfile::tempdir().unwrap();
    let path = legacy_db(
        dir.path(),
        &[
            SEED_REFERENCE,
            "UPDATE alembic_version SET version_num = 'autre';",
        ],
    )
    .await;
    let db = Db::open_in_memory().await.unwrap();
    let err = import(&source(path), &db, BOTH).await.unwrap_err();
    assert!(
        matches!(&err, ImportError::AlembicMismatch { found } if found == "autre"),
        "{err}"
    );
    assert!(list_champions(&db).await.unwrap().is_empty());
}

#[tokio::test]
async fn colonne_attendue_absente_refusee_en_la_nommant() {
    let dir = tempfile::tempdir().unwrap();
    let path = legacy_db(
        dir.path(),
        &[
            SEED_REFERENCE,
            SEED_PERSONAL,
            "ALTER TABLE coaching_goals DROP COLUMN reference;",
        ],
    )
    .await;
    let db = Db::open_in_memory().await.unwrap();
    let err = import(&source(path), &db, BOTH).await.unwrap_err();
    assert!(
        matches!(
            &err,
            ImportError::MissingColumn {
                table: "coaching_goals",
                column: "reference"
            }
        ),
        "{err}"
    );
    assert!(list_accounts(&db).await.unwrap().is_empty());
}

#[tokio::test]
async fn destination_non_vide_refusee() {
    let dir = tempfile::tempdir().unwrap();
    let path = legacy_db(dir.path(), &[SEED_REFERENCE]).await;
    let db = Db::open_in_memory().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    insert_champions(
        &mut tx,
        &[ChampionRow {
            id: 9,
            slug: "Zed".into(),
            name: "Zed".into(),
            title: None,
        }],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let err = import(&source(path), &db, REFERENCE).await.unwrap_err();
    assert!(
        matches!(
            &err,
            ImportError::DestinationNotEmpty { table: "champions" }
        ),
        "{err}"
    );
    assert_eq!(list_champions(&db).await.unwrap().len(), 1);
    assert!(list_matchups(&db).await.unwrap().is_empty());
}

#[tokio::test]
async fn referentiel_absent_avec_personnel_seul_refuse() {
    let dir = tempfile::tempdir().unwrap();
    let path = legacy_db(dir.path(), &[SEED_PERSONAL]).await;
    let db = Db::open_in_memory().await.unwrap();
    let err = import(&source(path), &db, PERSONAL).await.unwrap_err();
    assert!(matches!(err, ImportError::ReferenceMissing), "{err}");
    assert!(list_accounts(&db).await.unwrap().is_empty());
}

#[tokio::test]
async fn parity_db_passe_en_referentiel_seul() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/parity");
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap())
            .unwrap();
    let expected = |table: &str| -> usize {
        usize::try_from(manifest["rows"][table].as_u64().unwrap()).unwrap()
    };
    let db = Db::open_in_memory().await.unwrap();

    let report = import(&source(root.join("parity.db")), &db, REFERENCE)
        .await
        .unwrap();

    assert_eq!(
        list_champions(&db).await.unwrap().len(),
        expected("champions")
    );
    assert_eq!(
        list_matchups(&db).await.unwrap().len(),
        expected("matchups")
    );
    assert_eq!(
        report
            .tables
            .iter()
            .find(|t| t.name == "champion_roles")
            .map(|t| t.written),
        Some(expected("champion_lanes"))
    );
    assert_eq!(
        report
            .tables
            .iter()
            .find(|t| t.name == "synergies")
            .map(|t| t.written),
        Some(expected("synergies"))
    );
    assert_eq!(
        report
            .tables
            .iter()
            .find(|t| t.name == "champion_scores")
            .map(|t| t.written),
        Some(expected("champion_scores"))
    );
}

/// Pools aux postes `mid` et `adc`, un `created_by` étranger, un `tags` non vide, un rôle inconnu,
/// et des préférences désignant un pool absent (§4.6 cas 6, SPEC-62 plan 318).
#[tokio::test]
async fn pools_json_roles_et_avertissements() {
    let dir = tempfile::tempdir().unwrap();
    let path = legacy_db(dir.path(), &[SEED_REFERENCE]).await;
    let json = tempfile::tempdir().unwrap();
    write_file(
        json.path(),
        "champion_pools.json",
        r#"{"custom_pools": [
            {"name": "Mid", "champions": ["Ahri", "Inconnu", "Ahri"], "description": "", "role": "mid", "created_by": "user", "tags": []},
            {"name": "Bot", "champions": ["Aatrox"], "role": "adc", "created_by": "bot", "tags": ["x"]},
            {"name": "Libre", "champions": [], "role": "zzz"}
        ]}"#,
    );
    write_file(
        json.path(),
        "user_prefs.json",
        r#"{"pool_name": "Absent", "pools_by_role": {"top": "Fantome"}, "cle_inconnue": 1,
            "pool_exclusions": {"top": ["Aatrox", "Aatrox"]},
            "pool_swipe": {"version": "2026-11-25T16:27:23.814166+00:00",
                           "passed": {"top": ["Aatrox", "Aatrox"]}}}"#,
    );
    let src = LegacySource {
        db: path,
        json_dir: Some(json.path().to_path_buf()),
        model: None,
    };
    let db = Db::open_in_memory().await.unwrap();

    let report = import(&src, &db, BOTH).await.unwrap();

    let roles: Vec<(String, Option<String>)> = list_pools(&db)
        .await
        .unwrap()
        .into_iter()
        .map(|p| (p.name, p.role))
        .collect();
    assert_eq!(
        roles,
        vec![
            ("Mid".to_owned(), Some("middle".to_owned())),
            ("Bot".to_owned(), Some("bottom".to_owned())),
            ("Libre".to_owned(), None),
        ]
    );
    for attendu in [
        "champion « Inconnu » inconnu",
        "created_by « bot »",
        "tags",
        "rôle « zzz » inconnu",
        "pool_name « Absent »",
        "pool « Fantome »",
        "clé de préférence inconnue « cle_inconnue »",
        "pool « Mid » : champion « Ahri » en double",
        "pool_exclusions top : champion « Aatrox » en double",
        "pool_swipe top : champion « Aatrox » en double",
    ] {
        assert!(
            report.warnings.iter().any(|w| w.contains(attendu)),
            "avertissement absent : {attendu} ; {:?}",
            report.warnings
        );
    }
    // « Ahri » dans Mid (doublon écarté), « Aatrox » dans Bot ; « Inconnu » ignoré.
    assert_eq!(list_pool_champions(&db).await.unwrap().len(), 2);
    assert_eq!(list_pool_exclusions(&db).await.unwrap().len(), 1);
    assert_eq!(list_pool_swipes(&db).await.unwrap().len(), 1);
}

/// `calibration.json` absent : aucun artefact `calibration`, pas d'erreur ; le modèle, lui,
/// est importé avec `meta.trained` pour version et date.
#[tokio::test]
async fn calibration_absente_sans_artefact() {
    let dir = tempfile::tempdir().unwrap();
    let path = legacy_db(dir.path(), &[SEED_REFERENCE]).await;
    let json = tempfile::tempdir().unwrap();
    let model_text = r#"{"meta": {"games": 16224, "trained": "2026-11-01T19:32:04.363774+00:00"}}"#;
    let model = json.path().join("winprob_model.json");
    write_file(json.path(), "winprob_model.json", model_text);
    let src = LegacySource {
        db: path,
        json_dir: Some(json.path().to_path_buf()),
        model: Some(model),
    };
    let db = Db::open_in_memory().await.unwrap();

    let report = import(&src, &db, BOTH).await.unwrap();

    assert_eq!(
        list_artifacts(&db).await.unwrap(),
        vec![ArtifactRow {
            name: "winprob".into(),
            version: "2026-11-01T19:32:04.363774+00:00".into(),
            content: model_text.into(),
            created_ms: parse_timestamp_ms("2026-11-01T19:32:04.363774+00:00").unwrap(),
        }]
    );
    assert!(
        report
            .infos
            .iter()
            .any(|i| i.contains("calibration.json absent")),
        "{:?}",
        report.infos
    );
}

/// Chaque table de réglages relue par `list_*` égale les valeurs écrites depuis les JSON.
#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn aller_retour_des_reglages_json() {
    let dir = tempfile::tempdir().unwrap();
    let path = legacy_db(dir.path(), &[SEED_REFERENCE]).await;
    let json = tempfile::tempdir().unwrap();
    write_file(
        json.path(),
        "champion_pools.json",
        r#"{"custom_pools": [
            {"name": "Mid", "champions": ["Ahri", "Aatrox"], "description": "", "role": "mid", "created_by": "user", "tags": []},
            {"name": "Bot", "champions": ["Aatrox"], "description": null, "role": "adc", "created_by": "user", "tags": []}
        ]}"#,
    );
    let prefs = r#"{
        "auto_hover": true, "auto_accept_queue": false, "auto_ban_hover": true,
        "pool_name": "Mid",
        "pools_by_role": {"middle": "Mid", "bottom": "Bot"},
        "motion": "complet", "active_strategy": "Arbre",
        "strategies": [{"name": "WIN LANE", "force": 1.0, "duel": 3.0, "other": 0.25,
                        "synergy": 0.0, "mastery": 0.0, "search": true}],
        "pool_swipe": {"version": "2026-11-25T16:27:23.814166+00:00",
                       "passed": {"top": ["Aatrox", "Ahri"]}},
        "pool_exclusions": {"top": ["Aatrox"]},
        "meta_lane": "top", "scrape_tier": "emerald_plus"
    }"#;
    write_file(json.path(), "user_prefs.json", prefs);
    let calibration = r#"{"K_MATCHUP": 1.2, "K_SYNERGY": 0.8, "MODEL_VERSION": "spec43-v1+cal1"}"#;
    write_file(json.path(), "calibration.json", calibration);
    let src = LegacySource {
        db: path,
        json_dir: Some(json.path().to_path_buf()),
        model: None,
    };
    let db = Db::open_in_memory().await.unwrap();

    let report = import(&src, &db, BOTH).await.unwrap();

    assert_eq!(report.preferences.len(), 12, "{:?}", report.preferences);
    assert_eq!(
        list_pools(&db).await.unwrap(),
        vec![
            PoolRow {
                id: 1,
                name: "Mid".into(),
                role: Some("middle".into()),
                description: Some(String::new()),
            },
            PoolRow {
                id: 2,
                name: "Bot".into(),
                role: Some("bottom".into()),
                description: None,
            },
        ]
    );
    assert_eq!(
        list_pool_champions(&db).await.unwrap(),
        vec![
            PoolChampionRow {
                pool_id: 1,
                position: 0,
                champion_id: 2,
            },
            PoolChampionRow {
                pool_id: 1,
                position: 1,
                champion_id: 1,
            },
            PoolChampionRow {
                pool_id: 2,
                position: 0,
                champion_id: 1,
            },
        ]
    );
    assert_eq!(
        list_role_pools(&db).await.unwrap(),
        vec![
            RolePoolRow {
                role: "bottom".into(),
                pool_id: 2,
            },
            RolePoolRow {
                role: "middle".into(),
                pool_id: 1,
            },
        ]
    );
    assert_eq!(
        list_pool_exclusions(&db).await.unwrap(),
        vec![PoolExclusionRow {
            role: "top".into(),
            champion_id: 1,
        }]
    );
    let version_ms = parse_timestamp_ms("2026-11-25T16:27:23.814166+00:00").unwrap();
    assert_eq!(
        list_pool_swipes(&db).await.unwrap(),
        vec![
            PoolSwipeRow {
                role: "top".into(),
                champion_id: 1,
                data_version_ms: version_ms,
            },
            PoolSwipeRow {
                role: "top".into(),
                champion_id: 2,
                data_version_ms: version_ms,
            },
        ]
    );
    assert_eq!(
        list_settings(&db).await.unwrap(),
        Some(SettingsRow {
            id: 1,
            auto_hover: Some(true),
            auto_accept_queue: Some(false),
            auto_ban_hover: Some(true),
            active_pool_id: Some(1),
            motion: Some("complet".into()),
            active_strategy: Some("Arbre".into()),
            meta_role: Some("top".into()),
            scrape_tier: Some("emerald_plus".into()),
        })
    );
    assert_eq!(
        list_strategies(&db).await.unwrap(),
        vec![StrategyRow {
            name: "WIN LANE".into(),
            force: 1.0,
            duel: 3.0,
            other: 0.25,
            synergy: 0.0,
            mastery: 0.0,
            search: true,
        }]
    );
    let artifacts = list_artifacts(&db).await.unwrap();
    assert_eq!(artifacts.len(), 1);
    assert_eq!(artifacts[0].name, "calibration");
    assert_eq!(artifacts[0].version, "spec43-v1+cal1");
    assert_eq!(artifacts[0].content, calibration);
    assert!(artifacts[0].created_ms > 0);
}

/// `crawl_parity.db` du dépôt, depuis le `CARGO_MANIFEST_DIR` de ce crate.
fn crawl_parity() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/parity/crawl_parity.db")
}

async fn crawl_games(db: &CrawlDb) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM crawl_games")
        .fetch_one(db.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn import_final_importe_tout_et_note_l_origine() {
    let dir = tempfile::tempdir().unwrap();
    let path = legacy_db(dir.path(), &[SEED_REFERENCE, SEED_PERSONAL]).await;
    let db = Db::open_in_memory().await.unwrap();
    let crawl = CrawlDb::open_in_memory().await.unwrap();

    let (main, crawled) = import_final(
        &source(path),
        &crawl_parity(),
        &db,
        &crawl,
        "2026-12-18 6493594",
    )
    .await
    .unwrap();

    assert!(main.tables.iter().all(|t| t.read == t.written), "{main}");
    assert!(
        crawled.tables.iter().all(|t| t.read == t.written),
        "{crawled}"
    );
    assert_eq!(list_games(&db).await.unwrap().len(), 2);
    assert_eq!(crawl_games(&crawl).await, 500);
    assert_eq!(
        imported_from(&db).await.unwrap().as_deref(),
        Some("2026-12-18 6493594")
    );
}

#[tokio::test]
async fn relancer_import_final_echoue_sans_rien_ecrire() {
    let dir = tempfile::tempdir().unwrap();
    let path = legacy_db(dir.path(), &[SEED_REFERENCE, SEED_PERSONAL]).await;
    let db = Db::open_in_memory().await.unwrap();
    let crawl = CrawlDb::open_in_memory().await.unwrap();
    import_final(&source(path.clone()), &crawl_parity(), &db, &crawl, "a")
        .await
        .unwrap();

    let err = import_final(&source(path.clone()), &crawl_parity(), &db, &crawl, "b")
        .await
        .unwrap_err();
    assert!(
        matches!(err, ImportError::DestinationNotEmpty { .. }),
        "{err}"
    );
    assert_eq!(list_games(&db).await.unwrap().len(), 2);
    assert_eq!(crawl_games(&crawl).await, 500);
    assert_eq!(imported_from(&db).await.unwrap().as_deref(), Some("a"));

    // Base principale vide, crawl déjà importé : refus avant toute écriture dans la base principale.
    let fresh = Db::open_in_memory().await.unwrap();
    let err = import_final(&source(path), &crawl_parity(), &fresh, &crawl, "c")
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            ImportError::DestinationNotEmpty {
                table: "crawl_games"
            }
        ),
        "{err}"
    );
    assert!(list_champions(&fresh).await.unwrap().is_empty());
    assert_eq!(imported_from(&fresh).await.unwrap(), None);
}
