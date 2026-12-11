//! Parité des pools et de l'ordre (SPEC-64 §4.5, tâche 334) : sondes `blindability`, `pick_order`,
//! `pool`, `bans`, `recommend`, écrites par `scripts/parity/dump.py`. Les noms de champions des cas
//! sont résolus en `ChampionId` par la matrice chargée depuis une copie en mémoire de `parity.db` ;
//! les K de shrink de `db_meta` sont passés dans l'entrée des cas (le Rust ne lit jamais `db_meta`).

#![allow(clippy::unwrap_used, clippy::too_many_lines)]

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};
use ls_domain::{ChampionId, Role};
use ls_model::MatchupMatrix;
use ls_model::bans::{get_ban_recommendations, rank_threats};
use ls_model::blindability::{RoleMatrix, compute_blindability, draw_shifts};
use ls_model::game_eval::GameEvaluator;
use ls_model::pick_order::{Pick, from_meta, pick_order, to_meta};
use ls_model::pool::generator::generate_pool;
use ls_model::pool::swipe::{PoolScorer, pool_score, swap_cards};
use ls_model::pool::value::{PoolEvaluator, dominant_lane};
use ls_model::recommend::RecommendationEngine;
use ls_model::scoring::ChampionScorer;
use ls_model::team::{Confidence, analyze_teams};
use ls_model::tier_list::{AnalysisType, generate_tier_list, scored_champions};
use ls_model::trio::ValidatePool;
use ls_model::trio::counterpick::{optimal_duo_for_champion, optimal_trio_from_pool};
use ls_model::trio::holistic::find;
use ls_model::trio::tactics::{CoverageLevel, analyze};
use ls_parity::{Case, cases, check_output};
use serde_json::{Map, Value, json};

/// `parity.db` du dépôt, depuis le `CARGO_MANIFEST_DIR` de ce crate.
fn parity_db() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("parity")
        .join("parity.db")
}

/// Base en mémoire contenant le référentiel de `parity.db`.
async fn imported() -> Db {
    let dst = Db::open_in_memory().await.expect("base en mémoire");
    let src = LegacySource {
        db: parity_db(),
        json_dir: None,
        model: None,
    };
    let scope = Scope {
        reference: true,
        personal: false,
    };
    import(&src, &dst, scope)
        .await
        .expect("import du référentiel de parity.db");
    dst
}

/// Champion d'un nom de cas (casse ignorée).
fn id(matrix: &MatchupMatrix, name: &Value) -> ChampionId {
    let name = name.as_str().expect("nom de champion textuel");
    matrix
        .id_of(name)
        .unwrap_or_else(|| panic!("champion inconnu : {name}"))
}

/// Nom affiché d'un champion.
fn name(matrix: &MatchupMatrix, champion: ChampionId) -> String {
    matrix
        .name(champion)
        .expect("champion du référentiel")
        .to_owned()
}

/// Poste d'une valeur de cas (`null` : aucun).
fn role(value: &Value) -> Option<Role> {
    value
        .as_str()
        .map(|s| s.parse::<Role>().expect("poste valide"))
}

/// Liste de noms de champions d'un cas.
fn ids(matrix: &MatchupMatrix, names: &Value) -> Vec<ChampionId> {
    names
        .as_array()
        .unwrap()
        .iter()
        .map(|n| id(matrix, n))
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

/// Évaluateurs déjà construits, par couple de K (construire un évaluateur précharge douze tables
/// de paires).
#[derive(Default)]
struct Evaluators(HashMap<(u64, u64), GameEvaluator>);

impl Evaluators {
    /// Évaluateur d'un cas : les K de `db_meta` viennent de l'entrée.
    fn get(&mut self, matrix: &MatchupMatrix, input: &Value) -> &GameEvaluator {
        let k_matchup = input["k_matchup"].as_f64().unwrap();
        let k_synergy = input["k_synergy"].as_f64().unwrap();
        self.0
            .entry((k_matchup.to_bits(), k_synergy.to_bits()))
            .or_insert_with(|| GameEvaluator::new(matrix, k_matchup, k_synergy))
    }
}

/// Matrice de postes d'un cas : `{poste: {poste: valeur}}`.
fn role_matrix(value: &Value) -> RoleMatrix {
    value
        .as_object()
        .unwrap()
        .iter()
        .map(|(lane, row)| {
            let cells: BTreeMap<Role, f64> = row
                .as_object()
                .unwrap()
                .iter()
                .map(|(other, v)| (other.parse().unwrap(), v.as_f64().unwrap()))
                .collect();
            (lane.parse().unwrap(), cells)
        })
        .collect()
}

/// Matrice de postes en JSON.
fn role_matrix_json(matrix: &RoleMatrix) -> Value {
    Value::Object(
        matrix
            .iter()
            .map(|(lane, row)| {
                let cells: Map<String, Value> = row
                    .iter()
                    .map(|(other, v)| (other.as_str().to_owned(), json!(v)))
                    .collect();
                (lane.as_str().to_owned(), Value::Object(cells))
            })
            .collect(),
    )
}

#[tokio::test]
async fn blindability_match_python() {
    let db = imported().await;
    let matrix = MatchupMatrix::load(&db).await.unwrap();
    let result = compute_blindability(&matrix);
    let draws: Map<String, Value> = result
        .draws
        .iter()
        .map(|(lane, draws)| {
            let by_name: Map<String, Value> = draws
                .iter()
                .map(|(&champion, &v)| (name(&matrix, champion), json!(v)))
                .collect();
            (lane.as_str().to_owned(), Value::Object(by_name))
        })
        .collect();
    let actual = json!({
        "matchups": role_matrix_json(&result.matchups),
        "synergies": role_matrix_json(&result.synergies),
        "draws": draws,
    });
    // `draw_shifts` est la partie tirage de `compute_blindability`.
    assert_eq!(draw_shifts(&matrix), result.draws);
    let outputs: Vec<_> = cases("blindability")
        .into_iter()
        .map(|case| (case, actual.clone()))
        .collect();
    assert_all("blindability", &outputs);
}

/// Ligne de picks en `[rang, camp, poste]`.
fn line_json(line: &[Pick]) -> Value {
    Value::Array(
        line.iter()
            .map(|p| json!([p.slot, p.side.as_str(), p.lane.as_str()]))
            .collect(),
    )
}

#[test]
fn pick_order_match_python() {
    let mut outputs = Vec::new();
    for case in cases("pick_order") {
        let input = &case.input;
        let actual = match input["part"].as_str().unwrap() {
            "line" => {
                let line = pick_order(
                    &role_matrix(&input["matchups"]),
                    &role_matrix(&input["synergies"]),
                );
                let meta = to_meta(&line);
                json!({
                    "line": line_json(&line),
                    "roundtrip": line_json(&from_meta(Some(&meta))),
                    "meta": meta,
                })
            }
            "from_meta" => line_json(&from_meta(input["value"].as_str())),
            other => panic!("partie inconnue : {other}"),
        };
        outputs.push((case, actual));
    }
    assert_all("pick_order", &outputs);
}

/// `{nom: valeur}` des champions de `list`, valeur calculée par `value`.
fn by_name(
    matrix: &MatchupMatrix,
    list: &[ChampionId],
    mut value: impl FnMut(ChampionId) -> Value,
) -> Value {
    Value::Object(list.iter().map(|&c| (name(matrix, c), value(c))).collect())
}

/// `[[nom, valeur], ...]` d'une suite de champions et de valeurs.
fn named_pairs(matrix: &MatchupMatrix, pairs: &[(ChampionId, f64)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|&(c, v)| json!([name(matrix, c), v]))
            .collect(),
    )
}

#[tokio::test]
async fn pool_match_python() {
    let db = imported().await;
    let matrix = MatchupMatrix::load(&db).await.unwrap();
    let draws = draw_shifts(&matrix);
    let mut evaluators = Evaluators::default();
    let mut outputs = Vec::new();
    for case in cases("pool") {
        let input = &case.input;
        let pool = ids(&matrix, &input["pool"]);
        let actual = match input["part"].as_str().unwrap() {
            "dominant" => json!(dominant_lane(&matrix, &pool).map(Role::as_str)),
            part => {
                let lane = role(&input["lane"]);
                let game = evaluators.get(&matrix, input);
                let evaluator = PoolEvaluator::new(&matrix, game, lane);
                let no_draws = HashMap::new();
                let lane_draws = lane.and_then(|l| draws.get(&l)).unwrap_or(&no_draws);
                match part {
                    "evaluator" => {
                        let head: Vec<_> = pool.iter().copied().take(5).collect();
                        json!({
                            "enemies": evaluator.enemies.iter().map(|&c| name(&matrix, c))
                                .collect::<Vec<_>>(),
                            "popularity": evaluator.popularity,
                            "strength": by_name(&matrix, &pool, |c| json!(
                                evaluator.strength.get(&c).copied().unwrap_or(0.0))),
                            "values": by_name(&matrix, &head, |c| json!(evaluator.values(c))),
                            "measured": by_name(&matrix, &pool, |c| json!(
                                evaluator.enemies.iter()
                                    .filter(|&&e| evaluator.measured(c, e)).count())),
                            "counter_value": evaluator.counter_value(&pool, None),
                            "counter_value_floor": evaluator.counter_value(&pool, Some(0.0)),
                            "counter_value_one": evaluator.counter_value(&pool[..1], None),
                            "single_floor": by_name(&matrix, &pool, |c| json!(
                                evaluator.counter_value(&[c], Some(0.0)))),
                            "coverage": evaluator.coverage(&pool),
                            "coverage_one": evaluator.coverage(&pool[..1]),
                        })
                    }
                    "scorer" => {
                        let scorer = PoolScorer::new(&evaluator, lane_draws);
                        let passed = ids(&matrix, &input["passed"]);
                        let excluded = ids(&matrix, &input["excluded"]);
                        let cards = swap_cards(&matrix, &scorer, &pool, &passed, &excluded);
                        json!({
                            "blind": by_name(&matrix, &pool, |c| json!(scorer.blind(c))),
                            "values": by_name(&matrix, &pool[..2], |c| json!(scorer.values(c))),
                            "counter_value": scorer.counter_value(&pool),
                            "pool_score": pool_score(&scorer, &pool),
                            "pool_score_three": pool_score(&scorer, &pool[..3]),
                            "pool_score_one": pool_score(&scorer, &pool[..1]),
                            "pool_score_empty": pool_score(&scorer, &[]),
                            "cards": cards.iter().map(|card| json!({
                                "incoming": name(&matrix, card.incoming),
                                "outgoing": name(&matrix, card.outgoing),
                                "gain": card.gain,
                                "counter_gain": card.counter_gain,
                                "blind_gain": card.blind_gain,
                                "below_noise": card.below_noise,
                                "wins": named_pairs(&matrix, &card.wins),
                                "losses": named_pairs(&matrix, &card.losses),
                            })).collect::<Vec<_>>(),
                        })
                    }
                    "generate" => {
                        let scrapes = usize::try_from(input["scrapes"].as_u64().unwrap()).unwrap();
                        let size = usize::try_from(input["size"].as_u64().unwrap()).unwrap();
                        let excluded = ids(&matrix, &input["excluded"]);
                        let scorers: Vec<_> = (0..scrapes)
                            .map(|_| PoolScorer::new(&evaluator, lane_draws))
                            .collect();
                        generate_pool(&matrix, &scorers, size, &excluded).map_or(Value::Null, |g| {
                            json!({
                                "lane": g.lane.map(Role::as_str),
                                "champions": g.champions.iter().map(|&c| name(&matrix, c))
                                    .collect::<Vec<_>>(),
                                "score": g.score,
                                "per_scrape": g.per_scrape,
                                "blind": named_pairs(&matrix, &g.blind),
                                "counter_share": named_pairs(&matrix, &g.counter_share),
                                "candidates": g.candidates,
                            })
                        })
                    }
                    other => panic!("partie inconnue : {other}"),
                }
            }
        };
        outputs.push((case, actual));
    }
    assert_all("pool", &outputs);
}

#[tokio::test]
async fn bans_match_python() {
    let db = imported().await;
    let matrix = MatchupMatrix::load(&db).await.unwrap();
    let mut evaluators = Evaluators::default();
    let mut outputs = Vec::new();
    for case in cases("bans") {
        let input = &case.input;
        let pool = ids(&matrix, &input["pool"]);
        let exclude = ids(&matrix, &input["exclude"]);
        let game = evaluators.get(&matrix, input);
        let evaluator = PoolEvaluator::new(&matrix, game, role(&input["lane"]));
        let threats = rank_threats(&matrix, &evaluator, &pool, &exclude);
        let top = get_ban_recommendations(&matrix, &evaluator, &pool, 5, &exclude);
        assert_eq!(top[..], threats[..threats.len().min(5)], "top 5 des bans");
        let actual = Value::Array(
            threats
                .iter()
                .map(|t| {
                    json!([
                        name(&matrix, t.enemy),
                        t.threat,
                        t.best_response_value,
                        name(&matrix, t.best_response_champion),
                        t.matchups_count,
                    ])
                })
                .collect(),
        );
        outputs.push((case, actual));
    }
    assert_all("bans", &outputs);
}

/// Les trois champions d'un résultat, par nom.
fn names_of(matrix: &MatchupMatrix, champions: &[ChampionId]) -> Vec<String> {
    champions.iter().map(|&c| name(matrix, c)).collect()
}

/// Validation de pool des sondes : un champion est viable s'il a des matchups sur le poste.
fn with_matchups(
    matrix: &MatchupMatrix,
    lane: Option<Role>,
) -> impl Fn(&[ChampionId]) -> Vec<ChampionId> + '_ {
    move |pool| {
        pool.iter()
            .copied()
            .filter(|&c| !matrix.matchups_of(c, lane).is_empty())
            .collect()
    }
}

fn confidence_str(confidence: Confidence) -> &'static str {
    match confidence {
        Confidence::Strong => "strong",
        Confidence::Moderate => "moderate",
        Confidence::Small => "small",
        Confidence::VeryClose => "very_close",
    }
}

#[tokio::test]
async fn recommend_match_python() {
    let db = imported().await;
    let matrix = MatchupMatrix::load(&db).await.unwrap();
    let mut evaluators = Evaluators::default();
    let mut outputs = Vec::new();
    for case in cases("recommend") {
        let input = &case.input;
        let actual = match input["part"].as_str().unwrap() {
            "tier_list" => {
                let lane = role(&input["lane"]);
                let scored = scored_champions(&db, lane).await.unwrap();
                let mut expected_scored = ids(&matrix, &input["lane_champions"]);
                let mut found = scored.clone();
                found.sort();
                expected_scored.sort();
                assert_eq!(found, expected_scored, "scored_champions de {lane:?}");
                match input["analysis"].as_str().unwrap().parse::<AnalysisType>() {
                    Err(error) => json!({"error": error.to_string()}),
                    Ok(analysis) => {
                        let pool: Vec<ChampionId> = input["pool"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .filter_map(|n| matrix.id_of(n.as_str().unwrap()))
                            .collect();
                        let game = evaluators.get(&matrix, input);
                        let entries =
                            generate_tier_list(&matrix, game, &scored, &pool, analysis, lane);
                        Value::Array(
                            entries
                                .iter()
                                .map(|e| {
                                    let mut metrics = Map::new();
                                    metrics.insert("final_score".into(), json!(e.score));
                                    metrics
                                        .insert("avg_performance_norm".into(), json!(e.normalized));
                                    metrics.insert(analysis.metric().into(), json!(e.value));
                                    json!({
                                        "champion": name(&matrix, e.champion),
                                        "tier": e.tier,
                                        "score": e.score,
                                        "metrics": metrics,
                                    })
                                })
                                .collect(),
                        )
                    }
                }
            }
            "recommendations" => {
                let scorer = ChampionScorer::new(&matrix, input["gate"].as_bool().unwrap());
                let engine = RecommendationEngine::new(&matrix, &scorer, None);
                let result = engine.calculate_recommendations(
                    &ids(&matrix, &input["enemy_team"]),
                    &ids(&matrix, &input["ally_team"]),
                    &ids(&matrix, &input["pool"]),
                    &ids(&matrix, &input["banned"]),
                    role(&input["lane"]),
                );
                json!({
                    "scores": named_pairs(&matrix, &result.scores),
                    "skipped": result.skipped_low_data,
                })
            }
            "trios" => {
                let lane = role(&input["lane"]);
                let pool = ids(&matrix, &input["pool"]);
                let game = evaluators.get(&matrix, input);
                let evaluator = PoolEvaluator::new(&matrix, game, lane);
                let validate = with_matchups(&matrix, lane);
                let holistic = find(&evaluator, &pool, 5, Some(&validate)).unwrap();
                let classic = optimal_trio_from_pool(&evaluator, &pool, &validate).unwrap();
                let fixed_has_data = !matrix.matchups_of(pool[0], lane).is_empty();
                let fixed = optimal_duo_for_champion(
                    &matrix,
                    &evaluator,
                    pool[0],
                    fixed_has_data,
                    &pool,
                    &validate,
                )
                .unwrap();
                json!({
                    "holistic": holistic.iter().map(|t| json!({
                        "trio": names_of(&matrix, &t.trio),
                        "total_score": t.total_score,
                        "coverage": t.coverage,
                        "blind_strength": t.blind_strength,
                    })).collect::<Vec<_>>(),
                    "classic": {
                        "champions": names_of(&matrix, &classic.champions),
                        "total_score": classic.total_score,
                    },
                    "fixed": {
                        "champions": names_of(&matrix, &fixed.champions),
                        "total_score": fixed.total_score,
                    },
                })
            }
            "trio_error" => {
                let lane = role(&input["lane"]);
                let pool = ids(&matrix, &input["pool"]);
                let game = evaluators.get(&matrix, input);
                let evaluator = PoolEvaluator::new(&matrix, game, lane);
                let keep = input["keep"].as_u64().map(|n| usize::try_from(n).unwrap());
                let validate =
                    |p: &[ChampionId]| p[..keep.unwrap_or(p.len()).min(p.len())].to_vec();
                let error = match input["kind"].as_str().unwrap() {
                    "holistic" => {
                        let validator: Option<ValidatePool<'_>> =
                            keep.map(|_| &validate as ValidatePool<'_>);
                        find(&evaluator, &pool, 5, validator).err()
                    }
                    "classic" => optimal_trio_from_pool(&evaluator, &pool, &validate).err(),
                    "duo" => optimal_duo_for_champion(
                        &matrix,
                        &evaluator,
                        pool[0],
                        input["fixed_has_data"].as_bool().unwrap(),
                        &pool,
                        &validate,
                    )
                    .err(),
                    other => panic!("type inconnu : {other}"),
                };
                json!({"error": error.expect("une erreur est attendue").to_string()})
            }
            "tactics" => {
                let trio = ids(&matrix, &input["trio"]);
                let result = analyze(&matrix, [trio[0], trio[1], trio[2]], role(&input["lane"]));
                let c = &result.coverage;
                json!({
                    "strong": result.champions.iter().map(|t| json!({
                        "champion": name(&matrix, t.champion),
                        "strong": t.strong_against.iter()
                            .map(|&(e, d)| json!([name(&matrix, e), d])).collect::<Vec<_>>(),
                    })).collect::<Vec<_>>(),
                    "coverage": {
                        "total": c.total_enemies,
                        "covered": c.covered,
                        "percent": c.coverage_percent,
                        "excellent": c.excellent,
                        "good": c.good,
                        "decent": c.decent,
                        "struggling": c.struggling,
                        "difficult": c.difficult.iter()
                            .map(|&(e, counter, d)| json!([name(&matrix, e), name(&matrix, counter), d]))
                            .collect::<Vec<_>>(),
                        "uncovered": names_of(&matrix, &c.uncovered),
                        "level": match c.level {
                            CoverageLevel::Excellent => "excellent",
                            CoverageLevel::Good => "good",
                            CoverageLevel::Decent => "decent",
                            CoverageLevel::Gaps => "gaps",
                        },
                        "aggressive": c.aggressive,
                    },
                })
            }
            "team" => {
                let scorer = ChampionScorer::new(&matrix, input["gate"].as_bool().unwrap());
                let analysis = analyze_teams(
                    &matrix,
                    &scorer,
                    &ids(&matrix, &input["team1"]),
                    &ids(&matrix, &input["team2"]),
                );
                json!({
                    "advantages": [
                        named_pairs(&matrix, &analysis.team1.advantages),
                        named_pairs(&matrix, &analysis.team2.advantages),
                    ],
                    "raw": [analysis.team1.raw_winrate, analysis.team2.raw_winrate],
                    "normalized": [analysis.team1.team_winrate, analysis.team2.team_winrate],
                    "diff": analysis.team_diff,
                    "confidence": confidence_str(analysis.confidence),
                })
            }
            other => panic!("partie inconnue : {other}"),
        };
        outputs.push((case, actual));
    }
    assert_all("recommend", &outputs);
}
