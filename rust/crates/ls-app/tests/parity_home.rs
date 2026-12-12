//! Parité de l'accueil (SPEC-67 tâche 361 b) : sonde `client_home`, écrite par
//! `scripts/parity/client_home.py`. Chaque cas décrit une base (les 40 parties personnelles de
//! `parity.db`, plus axes, verdicts, photos de rang, prédictions), les champions de Data Dragon et
//! l'instant ; `home_view` doit rendre exactement le JSON du `home_view` du client Python.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use ls_app::views::Champions;
use ls_app::views::home::home_view;
use ls_db::Db;
use ls_db::legacy::{PersonalGame, parse_timestamp_ms, read_personal_games};
use ls_db::repo::coaching::{
    CoachingGoalRow, GoalVerdictRow, insert_coaching_goals, insert_goal_verdicts, played_account,
};
use ls_db::repo::games::{AccountRow, GameRow, RawGame, insert_accounts, insert_games};
use ls_db::repo::predictions::{PredictionRow, insert_predictions};
use ls_db::repo::ranks::{RankSnapshotRow, insert_rank_snapshots};
use ls_domain::Role;
use ls_domain::view::HomeView;
use ls_model::coaching::findings::{Objectives, analyze_pending};
use ls_model::coaching::grid::Reference;
use ls_parity::{cases, check_output};
use serde_json::Value;

fn parity_db() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/parity/parity.db")
}

/// Objectifs synthétiques de l'entrée : par poste et métrique `[moyenne, écart-type, n, source]`,
/// aucun pour un champion multiple de `skip_modulus`, aucun du tout si la table est nulle.
fn objective_fn(input: &Value) -> impl Fn(i64, Role) -> Objectives + use<> {
    let table = input["objectives"].clone();
    let modulus = input["skip_modulus"].as_i64().unwrap();
    move |champion_id: i64, role: Role| -> Objectives {
        if table.is_null() || champion_id % modulus == 0 {
            return Objectives::new();
        }
        table[role.as_str()]
            .as_object()
            .unwrap()
            .iter()
            .map(|(metric, v)| {
                (
                    metric.clone(),
                    Reference {
                        mean: v[0].as_f64().unwrap(),
                        sd: v[1].as_f64(),
                        n: usize::try_from(v[2].as_u64().unwrap()).unwrap(),
                        source: v[3].as_str().unwrap().to_owned(),
                    },
                )
            })
            .collect()
    }
}

fn ms(text: &Value) -> i64 {
    parse_timestamp_ms(text.as_str().unwrap()).unwrap()
}

/// La base du cas, en mémoire. Les comptes suivent l'ordre alphabétique des `puuid`.
#[allow(
    clippy::too_many_lines,
    reason = "une ligne de la base par table, lues contre la sonde"
)]
async fn build(input: &Value) -> Db {
    let db = Db::open_in_memory().await.unwrap();
    let games: Vec<PersonalGame> = if input["games"].as_bool().unwrap() {
        read_personal_games(&parity_db()).await.unwrap()
    } else {
        Vec::new()
    };
    let merged = input["merged_puuid"].as_str();
    let puuid_of = |g: &PersonalGame| merged.or(g.puuid.as_deref()).unwrap().to_owned();
    let snapshots = input["snapshots"].as_array().unwrap();
    let mut puuids: Vec<String> = games.iter().map(puuid_of).collect();
    puuids.extend(snapshots.iter().map(|s| s[5].as_str().unwrap().to_owned()));
    puuids.sort_unstable();
    puuids.dedup();
    let account =
        |puuid: &str| i64::try_from(puuids.iter().position(|p| p == puuid).unwrap()).unwrap() + 1;
    let accounts: Vec<AccountRow> = puuids
        .iter()
        .map(|puuid| AccountRow {
            id: account(puuid),
            puuid: puuid.clone(),
        })
        .collect();
    let rows: Vec<(GameRow, RawGame)> = games
        .iter()
        .map(|g| {
            let created = parse_timestamp_ms(&g.game_creation_utc).unwrap();
            (
                GameRow {
                    id: g.game_id,
                    account_id: account(&puuid_of(g)),
                    queue_id: g.queue_id,
                    created_ms: created,
                    duration_s: g.duration_s,
                    participant_id: g.player_participant_id,
                    captured_ms: created,
                },
                RawGame {
                    game: g.raw_game.clone(),
                    timeline: g.raw_timeline.clone(),
                    eog: g.raw_eog.clone(),
                },
            )
        })
        .collect();
    let goals: Vec<CoachingGoalRow> = input["goals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| CoachingGoalRow {
            id: g[0].as_i64().unwrap(),
            metric: g[1].as_str().unwrap().to_owned(),
            role: g[2].as_str().unwrap().to_owned(),
            target: g[3].as_f64().unwrap(),
            origin: g[4].as_str().unwrap().to_owned(),
            status: g[5].as_str().unwrap().to_owned(),
            reference: g[6].as_str().unwrap().to_owned(),
            started_ms: parse_timestamp_ms("2026-12-01 10:00:00").unwrap(),
            acquired_ms: None,
        })
        .collect();
    let verdicts: Vec<GoalVerdictRow> = input["verdicts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| GoalVerdictRow {
            goal_id: v[0].as_i64().unwrap(),
            game_id: v[1].as_i64().unwrap(),
            value: v[2].as_f64().unwrap(),
            held: v[3].as_i64().unwrap() != 0,
        })
        .collect();
    let shots: Vec<RankSnapshotRow> = snapshots
        .iter()
        .zip(1..)
        .map(|(s, id)| RankSnapshotRow {
            id,
            account_id: account(s[5].as_str().unwrap()),
            captured_ms: ms(&s[0]),
            queue: s[1].as_str().unwrap().to_owned(),
            tier: s[2].as_str().unwrap().to_owned(),
            division: s[3].as_str().map(str::to_owned),
            lp: s[4].as_i64().unwrap(),
            wins: None,
            losses: None,
            lp_delta: None,
            game_id: None,
        })
        .collect();
    let links: Vec<PredictionRow> = input["predictions"]
        .as_array()
        .unwrap()
        .iter()
        .zip(1..)
        .map(|(p, id)| PredictionRow {
            id,
            account_id: None,
            created_ms: 0,
            game_id: p[0].as_i64(),
            strategy: None,
            model_version: "test".to_owned(),
            probability: 0.5,
            outcome: None,
            recommended_champion_id: p[1].as_i64(),
            picked_champion_id: p[2].as_i64(),
            adherence_gap_pts: None,
        })
        .collect();
    let mut tx = db.begin().await.unwrap();
    insert_accounts(&mut tx, &accounts).await.unwrap();
    insert_games(&mut tx, &rows).await.unwrap();
    tx.commit().await.unwrap();
    analyze_pending(&db, &objective_fn(input)).await.unwrap();
    let mut tx = db.begin().await.unwrap();
    insert_coaching_goals(&mut tx, &goals).await.unwrap();
    insert_goal_verdicts(&mut tx, &verdicts).await.unwrap();
    insert_rank_snapshots(&mut tx, &shots).await.unwrap();
    insert_predictions(&mut tx, &links).await.unwrap();
    tx.commit().await.unwrap();
    db
}

#[tokio::test]
async fn l_accueil_est_celui_du_client_python() {
    let all = cases("client_home");
    assert!(!all.is_empty(), "aucun cas dans cases/client_home");
    let mut gaps = Vec::new();
    for case in &all {
        let input = &case.input;
        let name = input["name"].as_str().unwrap();
        let db = build(input).await;
        let champions = Champions::new(input["champions"].as_array().unwrap().iter().map(|c| {
            (
                c[0].as_i64().unwrap(),
                c[1].as_str().unwrap().to_owned(),
                c[2].as_str().unwrap().to_owned(),
            )
        }));
        let account = played_account(&db, None).await.unwrap();
        let view = home_view(
            &db,
            account,
            &champions,
            ms(&input["now"]),
            input["notice"].as_str(),
        )
        .await
        .unwrap();
        let actual = serde_json::to_value(&view).unwrap();
        if let Err(gap) = check_output(case, &actual) {
            gaps.push(format!("{name} ({}) : {gap}", case.file.display()));
        }
        // Le JSON du Python se lit dans le type de la vue, sans champ en trop, et lui est égal.
        let read: HomeView = serde_json::from_value(case.output.clone())
            .unwrap_or_else(|error| panic!("{name} : {error}"));
        assert_eq!(read, view, "{name}");
    }
    assert!(
        gaps.is_empty(),
        "{} écart(s) de parité :\n{}",
        gaps.len(),
        gaps.join("\n")
    );
}

/// Les états limites que la sonde doit couvrir : un cas qui cesserait d'en produire un le dirait ici.
#[test]
fn la_sonde_couvre_les_etats_limites() {
    let views: BTreeMap<String, HomeView> = cases("client_home")
        .into_iter()
        .map(|case| {
            let name = case.input["name"].as_str().unwrap().to_owned();
            (name, serde_json::from_value(case.output).unwrap())
        })
        .collect();
    assert!(views["aucune_partie"].last.games.is_empty() && !views["aucune_partie"].fresh);
    assert!(views["sans_photo"].rank.is_none());
    assert!(views["une_photo"].rank.as_ref().unwrap().spark.is_none());
    let full = views["axes_pleins"].axes.as_ref().unwrap();
    assert_eq!(full.cards.len(), 2);
    assert!(full.note.ends_with("clos-en un pour en fixer un autre"));
}
