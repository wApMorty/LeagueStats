//! Parité du coach de gameplay (SPEC-64 §4.6, tâches 338 et 339) : sondes `coaching_metrics`, `grid`,
//! `coaching_findings`, `progression` et `results`, écrites par `scripts/parity/dump.py`. Les 40
//! parties personnelles sont lues dans `game_records` de `parity.db` par `read_personal_games` ;
//! les sondes qui en ont besoin les rangent dans une base en mémoire (un compte par `puuid`) avant
//! `analyze_pending`.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use ls_db::Db;
use ls_db::legacy::{PersonalGame, parse_timestamp_ms, read_personal_games};
use ls_db::repo::coaching::{
    AnalysisRecord, GameFindingRow, HistoryRow, ResultGame, goals as list_goals,
    list_game_findings, list_goal_verdicts, played_account, player_history, result_games,
    store_game_analysis,
};
use ls_db::repo::games::{
    AccountRow, GameImpactRow, GameMetricRow, GameRow, RawGame, insert_accounts,
    insert_game_impacts, insert_games, list_game_metrics, list_games,
};
use ls_db::repo::predictions::{PredictionRow, insert_predictions};
use ls_db::repo::ranks::{RankShot, RankSnapshotRow, insert_rank_snapshots};
use ls_domain::Role;
use ls_domain::onetricks::OneTricksPage;
use ls_model::ModelError;
use ls_model::coaching::findings::{
    Finding, GameAnalysis, Objectives, analyze_game, analyze_pending,
};
use ls_model::coaching::goals::{
    draft_reminder, judge, next_proposal, objective_value, propose, set_goal, target,
};
use ls_model::coaching::grid::{
    Reference, grid_weights, norm_reference, objective_from_history, reference_from, z_score,
};
use ls_model::coaching::metrics::{
    METRICS, MetricRow, compute_metrics, death_trades, format_value,
};
use ls_model::coaching::progression::{
    TIERS, lower_tail, lp_changes, lp_scale, objective_gaps, patterns, profile, trends, window_gaps,
};
use ls_model::coaching::report::review;
use ls_model::coaching::results::{
    adherence, by_duration, by_gold, by_session_rank, current_session, sessions,
};
use ls_model::raw::{Eog, Game, Timeline};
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

async fn personal() -> Vec<PersonalGame> {
    read_personal_games(&fixtures().join("parity.db"))
        .await
        .unwrap()
}

fn role_name(role: Option<Role>) -> Value {
    json!(role.map(Role::as_str))
}

/// Équipe, poste, champion et valeurs par métrique d'un participant.
type ByParticipant<'a> = (i64, Option<Role>, i64, BTreeMap<&'a str, f64>);

/// Poste, champion, nombre de lignes et somme des valeurs d'un participant.
type Others = (Option<String>, Option<i64>, usize, f64);

/// Lignes de métriques en colonnes, comme `_metric_columns` de la sonde.
fn columns(rows: &[MetricRow]) -> Value {
    let mut order: Vec<i64> = Vec::new();
    let mut by_pid: BTreeMap<i64, ByParticipant> = BTreeMap::new();
    for r in rows {
        if !order.contains(&r.participant_id) {
            order.push(r.participant_id);
        }
        by_pid
            .entry(r.participant_id)
            .or_insert_with(|| (r.team_id, r.role, r.champion_id, BTreeMap::new()))
            .3
            .insert(r.metric, r.value);
    }
    let names: Vec<&str> = rows
        .first()
        .map(|first| {
            rows.iter()
                .filter(|r| r.participant_id == first.participant_id)
                .map(|r| r.metric)
                .collect()
        })
        .unwrap_or_default();
    json!({
        "n": rows.len(),
        "names": names,
        "participants": order.iter().map(|pid| {
            let (team, role, champion, values) = &by_pid[pid];
            json!([
                pid, team, role_name(*role), champion,
                METRICS.iter().map(|(name, _)| values.get(name).copied()).collect::<Vec<_>>()
            ])
        }).collect::<Vec<_>>(),
    })
}

/// `death_trades` de chaque participant : `[instant de la mort, instant de l'échange, type]`.
fn trades(game: &Game, timeline: &Timeline, minute: usize) -> Value {
    Value::Object(
        game.participants
            .iter()
            .map(|p| {
                let list: Vec<Value> = death_trades(game, timeline, p.participant_id, minute)
                    .iter()
                    .map(|t| {
                        json!([
                            t.death.timestamp,
                            t.trade.map(|e| e.timestamp),
                            t.trade.map(|e| e.kind.as_str())
                        ])
                    })
                    .collect();
                (p.participant_id.to_string(), Value::Array(list))
            })
            .collect(),
    )
}

/// Applique `[chemin, valeur]` à `data` (`{"__delete__": true}` supprime la clé).
fn apply_edits(data: &mut Value, edits: &Value) {
    for edit in edits.as_array().unwrap() {
        let path = edit[0].as_array().unwrap();
        let (last, parents) = path.split_last().unwrap();
        let mut node = &mut *data;
        for key in parents {
            node = match key {
                Value::String(k) => node.get_mut(k.as_str()).unwrap(),
                other => node
                    .get_mut(usize::try_from(other.as_u64().unwrap()).unwrap())
                    .unwrap(),
            };
        }
        let value = &edit[1];
        let delete = value.get("__delete__").is_some();
        match (last, delete) {
            (Value::String(k), true) => {
                node.as_object_mut().unwrap().remove(k.as_str());
            }
            (Value::String(k), false) => {
                node[k.as_str()] = value.clone();
            }
            (index, _) => {
                node[usize::try_from(index.as_u64().unwrap()).unwrap()] = value.clone();
            }
        }
    }
}

fn eog_of(raw: Option<&str>) -> Option<Eog> {
    raw.filter(|t| !t.is_empty())
        .and_then(|t| serde_json::from_str(t).unwrap())
}

#[tokio::test]
async fn coaching_metrics_match_python() {
    let games: BTreeMap<i64, PersonalGame> = personal()
        .await
        .into_iter()
        .map(|g| (g.game_id, g))
        .collect();
    let mut outputs = Vec::new();
    for case in cases("coaching_metrics") {
        let input = &case.input;
        let actual = match input["part"].as_str().unwrap() {
            "game" => {
                let g = &games[&input["game_id"].as_i64().unwrap()];
                let game: Game = serde_json::from_str(&g.raw_game).unwrap();
                let timeline: Timeline =
                    serde_json::from_str(g.raw_timeline.as_deref().unwrap()).unwrap();
                let eog = eog_of(g.raw_eog.as_deref());
                let mut out = Map::new();
                out.insert(
                    "with_eog".into(),
                    columns(&compute_metrics(&game, Some(&timeline), eog.as_ref()).unwrap()),
                );
                out.insert(
                    "no_timeline".into(),
                    columns(&compute_metrics(&game, None, eog.as_ref()).unwrap()),
                );
                out.insert(
                    "death_trades".into(),
                    Value::Object(
                        [14, 25]
                            .into_iter()
                            .map(|m| (m.to_string(), trades(&game, &timeline, m)))
                            .collect(),
                    ),
                );
                if case.output.get("without_eog").is_some() {
                    out.insert(
                        "without_eog".into(),
                        columns(&compute_metrics(&game, Some(&timeline), None).unwrap()),
                    );
                }
                Value::Object(out)
            }
            "edited" => {
                let g = &games[&input["game_id"].as_i64().unwrap()];
                let mut game: Value = serde_json::from_str(&g.raw_game).unwrap();
                let mut timeline: Value =
                    serde_json::from_str(g.raw_timeline.as_deref().unwrap()).unwrap();
                apply_edits(&mut game, &input["game_edits"]);
                apply_edits(&mut timeline, &input["timeline_edits"]);
                if let Some(n) = input["truncate_frames"].as_u64() {
                    timeline["frames"]
                        .as_array_mut()
                        .unwrap()
                        .truncate(usize::try_from(n).unwrap());
                }
                let eog = if input["no_eog"].as_bool().unwrap() {
                    None
                } else {
                    eog_of(g.raw_eog.as_deref())
                };
                let game: Game = serde_json::from_value(game).unwrap();
                let timeline: Timeline = serde_json::from_value(timeline).unwrap();
                match compute_metrics(&game, Some(&timeline), eog.as_ref()) {
                    Ok(rows) => json!({ "rows": columns(&rows) }),
                    Err(_) => json!({ "error": "missing" }),
                }
            }
            "format" => {
                let values: Vec<f64> = input["values"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_f64().unwrap())
                    .collect();
                Value::Object(
                    METRICS
                        .iter()
                        .map(|(name, _)| {
                            let texts: Vec<String> = values
                                .iter()
                                .map(|&v| format_value(name, v).unwrap())
                                .collect();
                            ((*name).to_owned(), json!(texts))
                        })
                        .collect(),
                )
            }
            other => panic!("partie inconnue : {other}"),
        };
        outputs.push((case, actual));
    }
    assert_all("coaching_metrics", &outputs);
}

fn reference_json(reference: Option<&Reference>) -> Value {
    reference.map_or(
        Value::Null,
        |r| json!({ "mean": r.mean, "sd": r.sd, "n": r.n, "source": r.source }),
    )
}

fn reference_of(value: &Value) -> Option<Reference> {
    (!value.is_null()).then(|| Reference {
        mean: value["mean"].as_f64().unwrap(),
        sd: value["sd"].as_f64(),
        n: usize::try_from(value["n"].as_u64().unwrap()).unwrap(),
        source: value["source"].as_str().unwrap().to_owned(),
    })
}

fn floats(value: &Value) -> Vec<f64> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect()
}

#[test]
fn grid_match_python() {
    let mut outputs = Vec::new();
    for case in cases("grid") {
        let input = &case.input;
        let actual = match input["part"].as_str().unwrap() {
            "reference" => {
                let values = floats(&input["values"]);
                let norm: BTreeMap<&str, Value> = ["cs_per_min", "gold_diff_15", "xp_diff_15"]
                    .into_iter()
                    .map(|name| (name, reference_json(norm_reference(name, &values).as_ref())))
                    .collect();
                json!({
                    "from": reference_json(reference_from(&values, "test").as_ref()),
                    "norm": norm,
                })
            }
            "z" => {
                let refs: Vec<Option<Reference>> = input["refs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(reference_of)
                    .collect();
                let points = floats(&input["values"]);
                json!(
                    refs.iter()
                        .map(|r| [1, -1].map(|sense| points
                            .iter()
                            .map(|&v| z_score(v, r.as_ref(), sense))
                            .collect::<Vec<_>>()))
                        .collect::<Vec<_>>()
                )
            }
            "objective" => {
                let page: OneTricksPage =
                    serde_json::from_value(json!({ "matchHistory": input["history"] })).unwrap();
                let name = input["name"].as_str().unwrap();
                Value::Object(
                    Role::ALL
                        .into_iter()
                        .map(|lane| {
                            let refs = objective_from_history(
                                &page.match_history,
                                lane,
                                &format!("OneTricks {name}"),
                            );
                            let by_metric: Map<String, Value> = refs
                                .iter()
                                .map(|(m, r)| (m.clone(), reference_json(Some(r))))
                                .collect();
                            (lane.as_str().to_owned(), Value::Object(by_metric))
                        })
                        .collect(),
                )
            }
            other => panic!("partie inconnue : {other}"),
        };
        outputs.push((case, actual));
    }
    assert_all("grid", &outputs);
}

/// Base en mémoire des 40 parties : un compte par `puuid` (tous au compte `merged` s'il est donné,
/// plus un compte vide par `extra`), `captured_ms` égal à la création. Les identifiants des comptes
/// suivent l'ordre alphabétique des `puuid`.
async fn build(merged: Option<&str>, extra: &[&str]) -> (Db, Vec<String>) {
    let db = Db::open_in_memory().await.unwrap();
    let games = personal().await;
    let puuid_of = |g: &PersonalGame| merged.or(g.puuid.as_deref()).map(str::to_owned);
    let mut puuids: Vec<String> = games.iter().filter_map(puuid_of).collect();
    puuids.extend(extra.iter().map(|p| (*p).to_owned()));
    puuids.sort_unstable();
    puuids.dedup();
    let accounts: Vec<AccountRow> = puuids
        .iter()
        .zip(1..)
        .map(|(puuid, id)| AccountRow {
            id,
            puuid: puuid.clone(),
        })
        .collect();
    let rows: Vec<(GameRow, RawGame)> = games
        .iter()
        .map(|g| {
            let created = parse_timestamp_ms(&g.game_creation_utc).unwrap();
            let account = puuids.iter().position(|p| Some(p) == puuid_of(g).as_ref());
            (
                GameRow {
                    id: g.game_id,
                    account_id: accounts[account.unwrap()].id,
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
    let mut tx = db.begin().await.unwrap();
    insert_accounts(&mut tx, &accounts).await.unwrap();
    insert_games(&mut tx, &rows).await.unwrap();
    tx.commit().await.unwrap();
    (db, puuids)
}

async fn populated() -> Db {
    build(None, &[]).await.0
}

fn finding_json(f: &Finding) -> Value {
    json!({
        "metric": f.metric, "value": f.value, "z": f.z, "reference": f.reference,
        "weight": f.weight, "norm": reference_json(f.norm.as_ref()),
        "objective": reference_json(f.objective.as_ref()),
    })
}

fn analysis_json(a: &GameAnalysis) -> Value {
    json!({
        "game_id": a.game_id, "queue_id": a.queue_id, "duration_s": a.duration_s, "win": a.win,
        "role": role_name(a.role), "champion_id": a.champion_id,
        "opponent_champion_id": a.opponent_champion_id, "values": a.values, "norm_n": a.norm_n,
        "objective_z": a.objective_z,
        "negatives": a.negatives.iter().map(finding_json).collect::<Vec<_>>(),
        "positives": a.positives.iter().map(finding_json).collect::<Vec<_>>(),
    })
}

/// Objectifs synthétiques de l'entrée d'un cas : `objectives` par poste, aucun pour un champion
/// multiple de `skip_modulus`.
fn objective_fn(input: &Value) -> impl Fn(i64, Role) -> Objectives + use<> {
    let table = input["objectives"].clone();
    let modulus = input["skip_modulus"].as_i64().unwrap();
    move |champion_id: i64, role: Role| -> Objectives {
        if champion_id % modulus == 0 {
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

#[tokio::test]
async fn coaching_findings_match_python() {
    let db = populated().await;
    let mut outputs = Vec::new();
    for case in cases("coaching_findings") {
        let objective = objective_fn(&case.input);
        let analyses = analyze_pending(&db, &objective).await.unwrap();
        let again = analyze_pending(&db, &objective).await.unwrap();
        let metrics = list_game_metrics(&db).await.unwrap();
        let player_rows: Vec<Value> = metrics
            .iter()
            .filter(|m| m.is_player)
            .map(|m| {
                json!([
                    m.game_id,
                    m.participant_id,
                    m.metric,
                    1,
                    m.role,
                    m.champion_id,
                    m.value,
                    m.norm_mean,
                    m.norm_sd,
                    m.norm_n,
                    m.z_norm,
                    m.objective_value,
                    m.objective_sd,
                    m.objective_source,
                    m.z_objective,
                    m.grid_version
                ])
            })
            .collect();
        // résumé des autres participants : (partie, participant) -> poste, champion, nombre, somme
        let mut others: BTreeMap<(i64, i64), Others> = BTreeMap::new();
        for m in metrics.iter().filter(|m| !m.is_player) {
            let entry = others
                .entry((m.game_id, m.participant_id))
                .or_insert_with(|| (m.role.clone(), m.champion_id, 0, 0.0));
            entry.2 += 1;
            entry.3 += m.value;
        }
        let others: Vec<Value> = others
            .into_iter()
            .map(|((game, pid), (role, champion, n, sum))| {
                json!([game, pid, role, champion, n, sum])
            })
            .collect();
        let findings: Vec<Value> = list_game_findings(&db)
            .await
            .unwrap()
            .iter()
            .map(|f| json!([f.game_id, f.metric, f.polarity, f.z, f.reference, f.rank]))
            .collect();
        let actual = json!({
            "analyses": analyses.iter().map(analysis_json).collect::<Vec<_>>(),
            "again": again.len(),
            "player_rows": player_rows,
            "others": others,
            "findings": findings,
        });
        outputs.push((case, actual));
    }
    assert_all("coaching_findings", &outputs);
}

fn no_objective(_: i64, _: Role) -> Objectives {
    Objectives::new()
}

/// Enregistrement d'analyse d'une partie personnelle, avec le participant donné.
fn record_of(g: &PersonalGame, participant_id: Option<i64>) -> AnalysisRecord {
    AnalysisRecord {
        game_id: g.game_id,
        queue_id: g.queue_id,
        created_ms: parse_timestamp_ms(&g.game_creation_utc).unwrap(),
        duration_s: g.duration_s,
        account_id: 1,
        participant_id,
        game: g.raw_game.clone(),
        timeline: g.raw_timeline.clone(),
        eog: g.raw_eog.clone(),
    }
}

#[tokio::test]
async fn joueur_absent_ou_brut_illisible() {
    let db = populated().await;
    let games = personal().await;
    let g = &games[1];
    for pid in [None, Some(99)] {
        let analysis = analyze_game(&db, &record_of(g, pid), &no_objective).await;
        assert!(matches!(analysis, Ok(None)), "participant {pid:?}");
    }
    // un brut illisible est une ligne invalide (la partie est passée), rien n'est écrit
    let mut broken = record_of(g, g.player_participant_id);
    broken.game = "{}".to_owned();
    let result = analyze_game(&db, &broken, &no_objective).await;
    assert!(matches!(result, Err(ModelError::InvalidRow(_))));
    assert!(list_game_metrics(&db).await.unwrap().is_empty());
}

#[tokio::test]
async fn grille_perimee_recalculee() {
    let db = populated().await;
    let first = analyze_pending(&db, &no_objective).await.unwrap();
    assert!(!first.is_empty());
    let rows = list_game_metrics(&db).await.unwrap();
    // une ligne du joueur d'une autre version de grille : tout est recalculé
    let stale = GameMetricRow {
        grid_version: Some(2),
        ..rows.iter().find(|m| m.is_player).unwrap().clone()
    };
    store_game_analysis(&db, stale.game_id, &[stale], &[])
        .await
        .unwrap();
    let second = analyze_pending(&db, &no_objective).await.unwrap();
    assert_eq!(second, first);
    assert_eq!(list_game_metrics(&db).await.unwrap(), rows);
}

// ---------- progression, axes et bilan (tâche 339) ----------

fn role_of(name: &str) -> Role {
    name.parse().unwrap()
}

/// `[métrique, z, parties]` des classements de `profile` et `objective_gaps`.
fn ranking_json(rows: &[(&str, f64, usize)]) -> Value {
    json!(
        rows.iter()
            .map(|(m, z, n)| json!([m, z, n]))
            .collect::<Vec<_>>()
    )
}

fn history_output(history: &[HistoryRow], role: Role) -> Value {
    let window: Map<String, Value> = [10, 20, 40]
        .into_iter()
        .map(|size| {
            let gaps: Vec<Value> = window_gaps(history, role, size)
                .iter()
                .map(|g| {
                    json!({
                        "metric": g.metric, "mean_z": g.mean_z, "zs": g.zs,
                        "game_ids": g.game_ids, "mean_value": g.mean_value,
                        "mean_norm": g.mean_norm, "objective": g.objective,
                    })
                })
                .collect();
            (size.to_string(), Value::Array(gaps))
        })
        .collect();
    let targets: Map<String, Value> = grid_weights(role)
        .iter()
        .map(|&(m, _)| {
            (
                m.to_owned(),
                json!([target(history, m), objective_value(history, m)]),
            )
        })
        .collect();
    json!({
        "rows": history.len(),
        "patterns": patterns(history, role).iter()
            .map(|p| json!([p.metric, p.polarity, p.count, p.games, p.p_value]))
            .collect::<Vec<_>>(),
        "profile": ranking_json(&profile(history, role)),
        "objective_gaps": ranking_json(&objective_gaps(history, role)),
        "trends": trends(history, role).iter()
            .map(|t| json!([t.metric, t.before, t.after, t.t, t.games, t.verdict()]))
            .collect::<Vec<_>>(),
        "window_gaps": window,
        "targets": targets,
    })
}

/// Photos `[capture, file, palier, division, lp]` des cas `lp_changes`.
fn shots_of(value: &Value) -> Vec<RankShot> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|s| RankShot {
            captured: s[0].as_str().unwrap().to_owned(),
            queue: s[1].as_str().unwrap().to_owned(),
            tier: s[2].as_str().unwrap().to_owned(),
            division: s[3].as_str().map(str::to_owned),
            lp: s[4].as_i64().unwrap(),
            wins: None,
            losses: None,
            lp_delta: None,
            game_id: None,
        })
        .collect()
}

/// Étape `mutate` du scénario : écrase des `z_norm` et fait suivre une rampe aux valeurs du joueur
/// (la même transformation que le SQL de la sonde), puis réécrit les parties touchées.
async fn mutate(db: &Db, step: &Value) {
    let mut games = list_games(db).await.unwrap();
    games.sort_by_key(|g| (g.created_ms, g.id));
    let mut rows = list_game_metrics(db).await.unwrap();
    for z in step["z"].as_array().unwrap() {
        for row in rows
            .iter_mut()
            .filter(|r| r.is_player && r.metric == z[0].as_str().unwrap())
        {
            row.z_norm = z[1].as_f64();
        }
    }
    for ramp in step["ramps"].as_array().unwrap() {
        let (name, first, delta) = (
            ramp[0].as_str().unwrap(),
            ramp[1].as_f64().unwrap(),
            ramp[2].as_f64().unwrap(),
        );
        let mut index = 0_u32;
        for game in &games {
            let found = rows
                .iter_mut()
                .find(|r| r.is_player && r.metric == name && r.game_id == game.id);
            if let Some(row) = found {
                row.value = first + delta * f64::from(index);
                index += 1;
            }
        }
    }
    let findings = list_game_findings(db).await.unwrap();
    for game in &games {
        let of_game: Vec<GameMetricRow> = rows
            .iter()
            .filter(|r| r.game_id == game.id)
            .cloned()
            .collect();
        let found: Vec<GameFindingRow> = findings
            .iter()
            .filter(|f| f.game_id == game.id)
            .cloned()
            .collect();
        store_game_analysis(db, game.id, &of_game, &found)
            .await
            .unwrap();
    }
}

/// Étape `load_extras` : photos de rang et impacts du scénario.
async fn load_extras(db: &Db, input: &Value, puuids: &[String]) -> usize {
    let account = |puuid: &str| -> i64 {
        i64::try_from(puuids.iter().position(|p| p == puuid).unwrap()).unwrap() + 1
    };
    let shots: Vec<RankSnapshotRow> = input["snapshots"]
        .as_array()
        .unwrap()
        .iter()
        .zip(1..)
        .map(|(s, id)| RankSnapshotRow {
            id,
            account_id: account(s[5].as_str().unwrap()),
            captured_ms: parse_timestamp_ms(s[0].as_str().unwrap()).unwrap(),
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
    let impacts: Vec<GameImpactRow> = input["impacts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| GameImpactRow {
            game_id: i[0].as_i64().unwrap(),
            participant_id: i[1].as_i64().unwrap(),
            event_ms: i[2].as_i64().unwrap(),
            event_type: i[3].as_str().unwrap().to_owned(),
            delta_p: i[4].as_f64().unwrap(),
            model_version: i[5].as_str().unwrap().to_owned(),
        })
        .collect();
    let mut tx = db.begin().await.unwrap();
    insert_rank_snapshots(&mut tx, &shots).await.unwrap();
    insert_game_impacts(&mut tx, &impacts).await.unwrap();
    tx.commit().await.unwrap();
    shots.len() + impacts.len()
}

/// Rejoue le script d'étapes d'un cas `scenario` ; rend le résultat de chaque étape.
async fn run_scenario(
    db: &Db,
    input: &Value,
    puuids: &[String],
    analyses: &[GameAnalysis],
) -> Value {
    let account = played_account(db, None).await.unwrap();
    let mut results = Vec::new();
    for step in input["steps"].as_array().unwrap() {
        let role = step["role"].as_str().map(role_of);
        let result = match step["op"].as_str().unwrap() {
            "propose" => json!(propose(db, account, role.unwrap()).await.unwrap()),
            "next_proposal" => json!(
                next_proposal(db, account, role.unwrap())
                    .await
                    .unwrap()
                    .map(|p| json!([p.metric, p.reference, p.net, p.gap]))
            ),
            "set_goal" => json!(
                set_goal(
                    db,
                    account,
                    step["metric"].as_str().unwrap(),
                    role.unwrap(),
                    step["origin"].as_str().unwrap(),
                    step["reference"].as_str().unwrap(),
                )
                .await
                .unwrap()
            ),
            "judge_all" => {
                let mut lines = Vec::new();
                for analysis in analyses {
                    lines.extend(judge(db, account, analysis).await.unwrap());
                }
                json!(lines)
            }
            "reminder" => json!(draft_reminder(db).await.unwrap()),
            "load_extras" => json!(load_extras(db, input, puuids).await),
            "mutate" => {
                mutate(db, step).await;
                json!(step["z"].as_array().unwrap().len() + step["ramps"].as_array().unwrap().len())
            }
            "review" => json!(review(db).await.unwrap()),
            other => panic!("étape inconnue : {other}"),
        };
        results.push(result);
    }
    let goals: Vec<Value> = list_goals(db, None)
        .await
        .unwrap()
        .iter()
        .map(|g| {
            json!([
                g.id,
                g.metric,
                g.role,
                g.target,
                g.origin,
                g.status,
                g.reference
            ])
        })
        .collect();
    let verdicts: Vec<Value> = list_goal_verdicts(db)
        .await
        .unwrap()
        .iter()
        .map(|v| json!([v.goal_id, v.game_id, v.value, i64::from(v.held)]))
        .collect();
    json!({ "results": results, "goals": goals, "verdicts": verdicts })
}

#[tokio::test]
async fn progression_match_python() {
    let db = populated().await;
    let mut analyzed = false;
    let mut outputs = Vec::new();
    for case in cases("progression") {
        let input = &case.input;
        let actual = match input["part"].as_str().unwrap() {
            "history" => {
                if !analyzed {
                    analyze_pending(&db, &objective_fn(input)).await.unwrap();
                    analyzed = true;
                }
                let role = role_of(input["role"].as_str().unwrap());
                let history = player_history(&db, None, Some(role.as_str()), 1000)
                    .await
                    .unwrap();
                history_output(&history, role)
            }
            "lower_tail" => json!(
                floats(&input["values"])
                    .into_iter()
                    .map(lower_tail)
                    .collect::<Vec<_>>()
            ),
            "lp_scale" => json!(
                input["cases"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| lp_scale(
                        c[0].as_str().unwrap(),
                        c[1].as_str(),
                        c[2].as_i64().unwrap()
                    ))
                    .collect::<Vec<_>>()
            ),
            "lp_changes" => json!(
                lp_changes(&shots_of(&input["snapshots"]))
                    .iter()
                    .map(|c| {
                        let shot = |s: &RankShot| json!([s.captured, s.tier, s.division, s.lp]);
                        json!([c.queue, shot(&c.first), shot(&c.last), c.delta])
                    })
                    .collect::<Vec<_>>()
            ),
            "scenario" => {
                let merged = input["merged_puuid"].as_str().unwrap();
                let (db, puuids) = build(Some(merged), &["p9999"]).await;
                let analyses = analyze_pending(&db, &objective_fn(input)).await.unwrap();
                run_scenario(&db, input, &puuids, &analyses).await
            }
            other => panic!("partie inconnue : {other}"),
        };
        outputs.push((case, actual));
    }
    assert!(TIERS.contains(&"MASTER"));
    assert_all("progression", &outputs);
}

// ---------- résultats (tâche 339) ----------

fn result_game_of(value: &Value) -> ResultGame {
    ResultGame {
        game_id: value["game_id"].as_i64().unwrap(),
        created_ms: parse_timestamp_ms(value["created"].as_str().unwrap()).unwrap(),
        duration_s: value["duration_s"].as_i64(),
        win: value["win"].as_bool().unwrap(),
        gold_diff_15: value["gold_diff_15"].as_f64(),
        champion_id: value["champion_id"].as_i64().unwrap(),
        recommended_champion_id: value["recommended_champion_id"].as_i64(),
        picked_champion_id: value["picked_champion_id"].as_i64(),
    }
}

fn rows_json(rows: &[(String, usize, usize)]) -> Value {
    json!(
        rows.iter()
            .map(|(l, n, w)| json!([l, n, w]))
            .collect::<Vec<_>>()
    )
}

fn session_ids(sessions: &[&[ResultGame]]) -> Value {
    json!(
        sessions
            .iter()
            .map(|s| s.iter().map(|g| g.game_id).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    )
}

#[tokio::test]
async fn results_match_python() {
    let mut outputs = Vec::new();
    for case in cases("results") {
        let input = &case.input;
        let actual = match input["part"].as_str().unwrap() {
            "synthetic" => {
                let games: Vec<ResultGame> = input["games"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(result_game_of)
                    .collect();
                let current: Vec<Value> = input["nows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|n| {
                        let c = current_session(&games, n.as_i64().unwrap() * 1000, 90);
                        json!({ "games": c.games, "wins": c.wins, "losses": c.losses })
                    })
                    .collect();
                let (followed, others) = adherence(&games);
                json!({
                    "sessions": session_ids(&sessions(&games, 90)),
                    "sessions_30": session_ids(&sessions(&games, 30)),
                    "current": current,
                    "by_gold": rows_json(&by_gold(&games)),
                    "by_duration": rows_json(&by_duration(&games)),
                    "by_session_rank": rows_json(&by_session_rank(&games)),
                    "adherence": [[followed.0, followed.1], [others.0, others.1]],
                })
            }
            "repo" => {
                let db = populated().await;
                analyze_pending(&db, &|_, _| Objectives::new())
                    .await
                    .unwrap();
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
                insert_predictions(&mut tx, &links).await.unwrap();
                tx.commit().await.unwrap();
                let queues: Vec<i64> = input["queues"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|q| q.as_i64().unwrap())
                    .collect();
                json!(
                    result_games(&db, None, &queues)
                        .await
                        .unwrap()
                        .iter()
                        .map(|g| json!([
                            g.game_id,
                            g.created_ms / 1000,
                            g.duration_s,
                            g.win,
                            g.gold_diff_15,
                            g.champion_id,
                            g.recommended_champion_id,
                            g.picked_champion_id
                        ]))
                        .collect::<Vec<_>>()
                )
            }
            other => panic!("partie inconnue : {other}"),
        };
        outputs.push((case, actual));
    }
    assert_all("results", &outputs);
}
