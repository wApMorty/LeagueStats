//! Parité de la win chance (SPEC-64 §4.6, tâche 335) : sondes `winprob_state`, `winprob_infer`,
//! `form` et `impact`, écrites par `scripts/parity/dump.py`. Les 40 parties personnelles sont lues
//! dans `game_records` de `parity.db` par `read_personal_games` ; le référentiel (pour l'a priori de
//! draft) vient d'une copie en mémoire. Le modèle est `tests/fixtures/parity/winprob_model.json`.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import, read_personal_games};
use ls_model::MatchupMatrix;
use ls_model::coaching::metrics::{Roles, participant_roles};
use ls_model::game_eval::GameEvaluator;
use ls_model::raw::{Game, Timeline};
use ls_model::winprob::draft::game_draft;
use ls_model::winprob::form::{RankedGame, form, player_impact, ranked_games};
use ls_model::winprob::impact::{ImpactRow, Impacts, event_kind, impacts};
use ls_model::winprob::model::{INPUTS, WinModel, expand};
use ls_model::winprob::pending::roles_of;
use ls_model::winprob::report::{ReviewRow, curve, curve_points, impact_report, impact_review};
use ls_model::winprob::state::{
    FEATURES, Players, State, blue_win, frame_states, respawn_s, segments, teams_of, transitions,
};
use ls_parity::{Case, cases, check_output};
use serde_json::{Map, Value, json};

/// Dossier des fixtures de parité du dépôt.
fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("parity")
}

/// Copie en mémoire du référentiel de `parity.db`.
async fn imported() -> Db {
    let dst = Db::open_in_memory().await.expect("base en mémoire");
    let src = LegacySource {
        db: fixtures().join("parity.db"),
        json_dir: None,
        model: None,
    };
    let scope = Scope {
        reference: true,
        personal: false,
    };
    import(&src, &dst, scope)
        .await
        .expect("import de parity.db");
    dst
}

/// Le modèle de production figé dans les fixtures.
fn model() -> WinModel {
    let text = std::fs::read_to_string(fixtures().join("winprob_model.json")).unwrap();
    WinModel::from_json(&text).unwrap()
}

/// Une partie personnelle relue : brut décodé, écran de fin et participant du joueur.
struct Played {
    game: Game,
    timeline: Timeline,
    eog: Option<String>,
    participant_id: i64,
}

/// Les 40 parties de `parity.db`, par identifiant de partie.
async fn personal() -> BTreeMap<i64, Played> {
    read_personal_games(&fixtures().join("parity.db"))
        .await
        .unwrap()
        .into_iter()
        .map(|g| {
            (
                g.game_id,
                Played {
                    game: serde_json::from_str(&g.raw_game).unwrap(),
                    timeline: serde_json::from_str(&g.raw_timeline.expect("timeline")).unwrap(),
                    eog: g.raw_eog,
                    participant_id: g.player_participant_id.expect("participant du joueur"),
                },
            )
        })
        .collect()
}

/// Accumule les écarts de tous les cas, puis échoue une seule fois.
fn assert_all(probe: &str, outputs: &[(Case, Value)]) {
    let ecarts: Vec<String> = outputs
        .iter()
        .filter_map(|(case, actual)| {
            check_output(case, actual)
                .err()
                .map(|e| format!("{}: {e}", case.file.display()))
        })
        .collect();
    assert!(!cases(probe).is_empty(), "aucun cas dans cases/{probe}");
    assert!(
        ecarts.is_empty(),
        "{} écart(s) de parité ({probe}) :\n{}",
        ecarts.len(),
        ecarts.join("\n")
    );
}

/// Vecteur d'un état : `FEATURES` puis `gold` (l'ordre de `WINPROB_FIELDS` de la sonde).
fn state_vec(state: &State) -> Vec<f64> {
    FEATURES
        .iter()
        .chain(&["gold"])
        .map(|name| state.get(name).unwrap())
        .collect()
}

/// État d'un vecteur de cas (`FEATURES`, `gold`, puis éventuellement `draft`).
fn state_of(values: &Value) -> State {
    let v: Vec<f64> = values
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    State {
        time_min: v[0],
        kills: v[1],
        towers: v[2],
        inhibitors: v[3],
        dragons: v[4],
        soul: v[5],
        herald: v[6],
        grubs: v[7],
        baron: v[8],
        elder: v[9],
        level: v[10],
        cs: v[11],
        dead: v[12],
        dead_s: v[13],
        gold: v[14],
        draft: v.get(15).copied().unwrap_or(0.0),
    }
}

/// `players()` en trois listes (niveau, mort, réapparition) dans l'ordre des participants.
fn players_vec(players: &Players, order: &[i64]) -> Value {
    json!([
        order.iter().map(|p| players.level[p]).collect::<Vec<_>>(),
        order.iter().map(|p| players.dead[p]).collect::<Vec<_>>(),
        order.iter().map(|p| players.dead_s[p]).collect::<Vec<_>>(),
    ])
}

#[tokio::test]
async fn winprob_state_match_python() {
    let games = personal().await;
    let mut outputs = Vec::new();
    for case in cases("winprob_state") {
        let actual = match case.input["part"].as_str().unwrap() {
            "game" => {
                let p = &games[&case.input["game_id"].as_i64().unwrap()];
                let mut out = Map::new();
                out.insert("blue_win".into(), json!(blue_win(&p.game)));
                out.insert(
                    "frame_states".into(),
                    json!(
                        frame_states(&p.game, &p.timeline)
                            .iter()
                            .map(state_vec)
                            .collect::<Vec<_>>()
                    ),
                );
                if case.input["detail"].as_bool().unwrap() {
                    let order: Vec<i64> = p
                        .game
                        .participants
                        .iter()
                        .map(|x| x.participant_id)
                        .collect();
                    out.insert(
                        "transitions".into(),
                        json!(
                            transitions(&p.game, &p.timeline)
                                .iter()
                                .map(|(e, before, after)| json!([
                                    e.kind,
                                    event_kind(e),
                                    e.timestamp,
                                    state_vec(before),
                                    state_vec(after)
                                ]))
                                .collect::<Vec<_>>()
                        ),
                    );
                    out.insert(
                        "segments".into(),
                        json!(
                            segments(&p.game, &p.timeline)
                                .iter()
                                .map(|s| json!([
                                    state_vec(&s.a),
                                    state_vec(&s.b),
                                    players_vec(&s.players_a, &order),
                                    players_vec(&s.players_b, &order),
                                    s.killers
                                ]))
                                .collect::<Vec<_>>()
                        ),
                    );
                }
                Value::Object(out)
            }
            "respawn" => json!(
                case.input["points"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|pair| respawn_s(pair[0].as_i64().unwrap(), pair[1].as_f64().unwrap()))
                    .collect::<Vec<_>>()
            ),
            other => panic!("partie inconnue : {other}"),
        };
        outputs.push((case, actual));
    }
    assert_all("winprob_state", &outputs);
}

#[test]
fn winprob_infer_match_python() {
    let model = model();
    let mut outputs = Vec::new();
    for case in cases("winprob_infer") {
        let actual = if case.input["part"] == "model" {
            serde_json::from_str(&model.to_json().unwrap()).unwrap()
        } else {
            let states: Vec<State> = case.input["states"]
                .as_array()
                .unwrap()
                .iter()
                .map(state_of)
                .collect();
            json!({
                "expand": states.iter().map(|s| expand(s, &model.inputs)).collect::<Vec<_>>(),
                "expand_default": states.iter().take(5).map(|s| expand(s, &INPUTS[..])).collect::<Vec<_>>(),
                "logit": states.iter().map(|s| model.logit(s)).collect::<Vec<_>>(),
                "predict": states.iter().map(|s| model.predict(s)).collect::<Vec<_>>(),
                "logit_parts": states.windows(2)
                    .map(|w| model.logit_parts(&w[0], &w[1]).into_iter().map(|(_, v)| v).collect::<Vec<_>>())
                    .collect::<Vec<_>>(),
            })
        };
        outputs.push((case, actual));
    }
    assert_all("winprob_infer", &outputs);
}

/// Partie classée d'un cas (les clés de `ranked_games`).
fn ranked_of(value: &Value) -> RankedGame {
    let int = |key: &str| value[key].as_i64().unwrap();
    RankedGame {
        game_id: int("game_id"),
        creation_ms: int("creation_ms"),
        queue_id: int("queue_id"),
        champion_id: int("champion_id"),
        win: value["win"].as_bool().unwrap(),
        kills: int("kills"),
        deaths: int("deaths"),
        assists: int("assists"),
        cs: int("cs"),
        duration_s: int("duration_s"),
    }
}

fn ranked_json(g: &RankedGame) -> Value {
    json!({
        "game_id": g.game_id, "creation_ms": g.creation_ms, "queue_id": g.queue_id,
        "champion_id": g.champion_id, "win": g.win, "kills": g.kills, "deaths": g.deaths,
        "assists": g.assists, "cs": g.cs, "duration_s": g.duration_s,
    })
}

#[tokio::test]
async fn form_match_python() {
    let games = personal().await;
    let model = model();
    let mut outputs = Vec::new();
    for case in cases("form") {
        let input = &case.input;
        let actual = match input["part"].as_str().unwrap() {
            "ranked" => {
                let queues: Vec<i64> = input["queue_ids"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|q| q.as_i64().unwrap())
                    .collect();
                Value::Array(
                    ranked_games(&input["history"], &queues)
                        .iter()
                        .map(ranked_json)
                        .collect(),
                )
            }
            "form" => {
                let games: Vec<RankedGame> = input["games"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(ranked_of)
                    .collect();
                let impacts: BTreeMap<i64, f64> = input["impacts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|p| (p[0].as_i64().unwrap(), p[1].as_f64().unwrap()))
                    .collect();
                let window = usize::try_from(input["window"].as_u64().unwrap()).unwrap();
                let f = form(
                    &games,
                    &impacts,
                    input["champion_id"].as_i64().unwrap(),
                    window,
                );
                json!({
                    "n": f.n, "win_rate": f.win_rate, "kda": f.kda, "cs_min": f.cs_min,
                    "on_champion": f.on_champion, "impact": f.impact, "impact_n": f.impact_n,
                })
            }
            "player_impact" => {
                let mut results = Vec::new();
                for entry in input["entries"].as_array().unwrap() {
                    let p = &games[&entry["game_id"].as_i64().unwrap()];
                    let timeline = entry["timeline"].as_bool().unwrap().then_some(&p.timeline);
                    results.push(player_impact(
                        &model,
                        &p.game,
                        timeline,
                        entry["puuid"].as_str().unwrap(),
                    ));
                }
                json!(results)
            }
            other => panic!("partie inconnue : {other}"),
        };
        outputs.push((case, actual));
    }
    assert_all("form", &outputs);
}

/// Postes en objet `{participantId: poste ou null}`.
fn roles_json(roles: &Roles) -> Value {
    Value::Object(
        roles
            .iter()
            .map(|(pid, role)| (pid.to_string(), json!(role.map(ls_domain::Role::as_str))))
            .collect(),
    )
}

fn rows_json(rows: &[ImpactRow]) -> Value {
    json!(
        rows.iter()
            .map(|r| json!([r.participant_id, r.event_time_ms, r.event_type, r.delta_p]))
            .collect::<Vec<_>>()
    )
}

fn teams_json(result: &Impacts) -> Value {
    Value::Object(
        result
            .teams
            .iter()
            .map(|t| {
                (
                    t.team.to_string(),
                    json!([t.attributed, t.total, t.unattributed]),
                )
            })
            .collect(),
    )
}

#[tokio::test]
async fn impact_match_python() {
    let db = imported().await;
    let matrix = MatchupMatrix::load(&db).await.unwrap();
    let model = model();
    let games = personal().await;
    let mut outputs = Vec::new();
    for case in cases("impact") {
        let input = &case.input;
        let actual = match input["part"].as_str().unwrap() {
            "roles" => {
                let mut out = Vec::new();
                for id in input["game_ids"].as_array().unwrap() {
                    let p = &games[&id.as_i64().unwrap()];
                    out.push(json!({
                        "eog": roles_of(&p.game, p.eog.as_deref()).map(|r| roles_json(&r)),
                        "game": roles_json(&participant_roles(&p.game, None)),
                    }));
                }
                json!(out)
            }
            "game" => {
                let game_id = input["game_id"].as_i64().unwrap();
                let p = &games[&game_id];
                let pid = p.participant_id;
                let roles = roles_of(&p.game, p.eog.as_deref());
                let with_roles = impacts(&model, &p.game, &p.timeline, roles.as_ref());
                let plain = impacts(&model, &p.game, &p.timeline, None);
                let team = teams_of(&p.game)[&pid];
                let evaluator = GameEvaluator::new(
                    &matrix,
                    input["k_matchup"].as_f64().unwrap(),
                    input["k_synergy"].as_f64().unwrap(),
                );
                let draft = game_draft(&p.game, &evaluator, roles.as_ref());
                json!({
                    "rows": rows_json(&with_roles.rows),
                    "teams": teams_json(&with_roles),
                    "rows_plain": rows_json(&plain.rows),
                    "teams_plain": teams_json(&plain),
                    "report": impact_report(&model, &p.game, &p.timeline, pid, &with_roles),
                    "curve": curve(&model, &p.game, &p.timeline, team),
                    "draft": draft,
                    "curve_points": curve_points(&model, &p.game, &p.timeline, team, draft)
                        .into_iter().map(|(m, pr)| json!([m, pr])).collect::<Vec<_>>(),
                })
            }
            "review" => {
                let rows: Vec<ReviewRow> = input["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| ReviewRow {
                        game_id: r[0].as_i64().unwrap(),
                        event_type: r[1].as_str().unwrap().to_owned(),
                        delta_p: r[2].as_f64().unwrap(),
                    })
                    .collect();
                json!(impact_review(&rows))
            }
            other => panic!("partie inconnue : {other}"),
        };
        outputs.push((case, actual));
    }
    assert_all("impact", &outputs);
}
