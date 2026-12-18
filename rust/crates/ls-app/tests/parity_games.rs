//! Parité des écrans Parties et Post-game (SPEC-68 tâche 371 a) : sonde `client_games`, écrite par
//! `scripts/parity/client_games.py`. `games_view` et `game_page` doivent rendre ce que rendent ceux de
//! `src/client/review.py`, au caractère près (courbe SVG comprise), sur les parties fictives du cas.

#![allow(clippy::unwrap_used)]

use std::path::Path;

use ls_app::views::Champions;
use ls_app::views::game::{PageContext, game_page};
use ls_app::views::games::games_view;
use ls_app::{read_list, read_page};
use ls_db::Db;
use ls_db::legacy::parse_timestamp_ms;
use ls_db::repo::coaching::{
    CoachingGoalRow, GameFindingRow, GoalVerdictRow, insert_coaching_goals, insert_game_findings,
    insert_goal_verdicts,
};
use ls_db::repo::games::{
    GameImpactRow, GameMetricRow, GameRow, RawGame, insert_game_if_absent, insert_game_impacts,
    insert_game_metrics, upsert_account,
};
use ls_db::repo::predictions::{NewPrediction, insert_prediction, set_outcome};
use ls_db::repo::ranks::{NewRankSnapshot, insert_rank_snapshot};
use ls_model::winprob::model::WinModel;
use ls_parity::{cases, check_output};
use serde_json::Value;

/// La version du modèle de la sonde pour le Python (SHA-1 du JSON) ; Rust hache autrement (SHA-256) : les
/// lignes d'impact stockées portent ici la version du modèle Rust, qui reste le même modèle.
const PYTHON_VERSION: &str = "wp-d819a71d";

fn ms(text: &Value) -> i64 {
    parse_timestamp_ms(text.as_str().unwrap()).unwrap()
}

/// Les champions du cas : `[clé, id Data Dragon, nom]`.
fn champions(input: &Value) -> Champions {
    Champions::new(input["champions"].as_array().unwrap().iter().map(|c| {
        (
            c[0].as_i64().unwrap(),
            c[1].as_str().unwrap().to_owned(),
            c[2].as_str().unwrap().to_owned(),
        )
    }))
}

/// Une ligne de métrique : un poste (`value` 0) ou un constat du joueur.
fn metric(game_id: i64, pid: i64, name: &str, role: &str) -> GameMetricRow {
    GameMetricRow {
        game_id,
        participant_id: pid,
        metric: name.to_owned(),
        is_player: false,
        role: Some(role.to_owned()),
        champion_id: None,
        value: 0.0,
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

/// Le contenu de la partie `g` du cas : bruts, postes, impacts, rang, prédiction, axes et constats.
#[allow(clippy::too_many_lines)]
async fn seed_game(db: &Db, g: &Value, goal: &mut i64) {
    let id = g["id"].as_i64().unwrap();
    let account = upsert_account(db, g["account"].as_str().unwrap())
        .await
        .unwrap();
    let created = ms(&g["created"]);
    let row = GameRow {
        id,
        account_id: account,
        queue_id: g["queue"].as_i64().unwrap(),
        created_ms: created,
        duration_s: g["duration_s"].as_i64(),
        participant_id: g["pid"].as_i64(),
        captured_ms: created,
    };
    let raw = RawGame {
        game: g["game"].to_string(),
        timeline: g["timeline"].as_object().map(|_| g["timeline"].to_string()),
        eog: None,
    };
    insert_game_if_absent(db, &row, &raw).await.unwrap();

    let mut metrics: Vec<GameMetricRow> = g["roles"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(pid, role)| metric(id, pid.parse().unwrap(), "role", role.as_str().unwrap()))
        .collect();
    let pid = g["pid"].as_i64().unwrap();
    for f in g["findings"].as_array().unwrap() {
        metrics.push(GameMetricRow {
            is_player: true,
            value: f["value"].as_f64().unwrap(),
            norm_mean: f["norm_mean"].as_f64(),
            norm_n: f["norm_n"].as_i64(),
            objective_value: f["objective_value"].as_f64(),
            ..metric(id, pid, f["metric"].as_str().unwrap(), "middle")
        });
    }
    let impacts: Vec<GameImpactRow> = g["impacts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| GameImpactRow {
            game_id: id,
            participant_id: r[0].as_i64().unwrap(),
            event_ms: r[1].as_i64().unwrap(),
            event_type: r[2].as_str().unwrap().to_owned(),
            delta_p: r[3].as_f64().unwrap(),
            model_version: r[4]
                .as_str()
                .unwrap()
                .replace(PYTHON_VERSION, model().version()),
        })
        .collect();
    let findings: Vec<GameFindingRow> = g["findings"]
        .as_array()
        .unwrap()
        .iter()
        .zip(1..)
        .map(|(f, rank)| GameFindingRow {
            game_id: id,
            metric: f["metric"].as_str().unwrap().to_owned(),
            polarity: f["polarity"].as_str().unwrap().to_owned(),
            z: f["z"].as_f64().unwrap(),
            reference: "norm".to_owned(),
            rank,
        })
        .collect();
    let (mut goals, mut verdicts) = (Vec::new(), Vec::new());
    for v in g["verdicts"].as_array().unwrap() {
        *goal += 1;
        goals.push(CoachingGoalRow {
            id: *goal,
            metric: v["metric"].as_str().unwrap().to_owned(),
            role: "middle".to_owned(),
            target: v["target"].as_f64().unwrap(),
            origin: "player".to_owned(),
            status: "active".to_owned(),
            reference: v["reference"].as_str().unwrap().to_owned(),
            started_ms: created,
            acquired_ms: None,
        });
        verdicts.push(GoalVerdictRow {
            goal_id: *goal,
            game_id: id,
            value: v["value"].as_f64().unwrap(),
            held: v["held"].as_bool().unwrap(),
        });
    }
    let mut tx = db.begin().await.unwrap();
    insert_game_metrics(&mut tx, &metrics).await.unwrap();
    insert_game_impacts(&mut tx, &impacts).await.unwrap();
    insert_game_findings(&mut tx, &findings).await.unwrap();
    insert_coaching_goals(&mut tx, &goals).await.unwrap();
    insert_goal_verdicts(&mut tx, &verdicts).await.unwrap();
    tx.commit().await.unwrap();

    if let Some(rank) = g["rank"].as_object() {
        insert_rank_snapshot(
            db,
            &NewRankSnapshot {
                account_id: account,
                queue: "RANKED_SOLO_5x5",
                tier: rank["tier"].as_str().unwrap(),
                division: rank["division"].as_str(),
                lp: rank["lp"].as_i64().unwrap(),
                wins: None,
                losses: None,
                lp_delta: rank["lp_delta"].as_i64(),
                game_id: Some(id),
            },
        )
        .await
        .unwrap();
    }
    if let Some(p) = g["prediction"].as_array() {
        let prediction = insert_prediction(
            db,
            &NewPrediction {
                account_id: Some(account),
                created_ms: created,
                strategy: None,
                model_version: p[1].as_str().unwrap(),
                probability: p[0].as_f64().unwrap(),
                recommended_champion_id: None,
                picked_champion_id: None,
                adherence_gap_pts: None,
                allies: &[],
                enemies: &[],
            },
        )
        .await
        .unwrap();
        set_outcome(db, prediction, true, id).await.unwrap();
    }
}

/// La base du cas, en mémoire ; rend aussi le compte joué (`p0001`).
async fn database(input: &Value) -> (Db, i64) {
    let db = Db::open_in_memory().await.unwrap();
    let played = upsert_account(&db, "p0001").await.unwrap();
    let mut goal = 0;
    for g in input["games"].as_array().unwrap() {
        seed_game(&db, g, &mut goal).await;
    }
    (db, played)
}

fn model() -> WinModel {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/fixtures/parity/winprob_model.json");
    WinModel::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// La vue du cas, telle que la rend l'écran.
async fn render(input: &Value) -> Value {
    let (db, played) = database(input).await;
    let champions = champions(input);
    let now_s = ms(&input["now"]) / 1000;
    if input["op"] == "list" {
        let games = read_list(&db, Some(played)).await.unwrap();
        return serde_json::to_value(games_view(&games, &champions, now_s)).unwrap();
    }
    let Some((record, reads)) = read_page(&db, input["game_id"].as_i64().unwrap())
        .await
        .unwrap()
    else {
        return Value::Null;
    };
    let model = input["model"].as_bool().unwrap().then(model);
    let logit = input["draft"].as_f64().unwrap_or(0.0);
    let draft = move |_: &_, _: &_| logit;
    let ctx = PageContext {
        champions: &champions,
        model: model.as_ref(),
        now_s,
        review: input["review"].as_bool().unwrap(),
        draft: &draft,
    };
    serde_json::to_value(game_page(&record, &reads, &ctx).unwrap()).unwrap()
}

#[tokio::test]
async fn les_ecrans_rendent_ce_que_rend_le_client_python() {
    let all = cases("client_games");
    let mut gaps = Vec::new();
    for case in &all {
        let actual = render(&case.input).await;
        if let Err(gap) = check_output(case, &actual) {
            gaps.push(format!(
                "{} ({}) : {gap}",
                case.input["label"].as_str().unwrap(),
                case.file.display()
            ));
        }
    }
    assert!(all.len() >= 10, "les cas : {}", all.len());
    assert!(
        gaps.is_empty(),
        "{} écart(s) de parité :\n{}",
        gaps.len(),
        gaps.join("\n")
    );
}
