//! Parité de l'évaluation (SPEC-64 §4.5, tâche 333) : sondes `game_eval`, `mastery`, `strategy`,
//! `exposure`, écrites par `scripts/parity/dump.py`. Les noms de champions des cas sont résolus en
//! `ChampionId` par la matrice chargée depuis une copie en mémoire de `parity.db` ; les K de
//! shrink de `db_meta` sont passés dans l'entrée des cas (le Rust ne lit jamais `db_meta`).

#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};
use ls_domain::{ChampionId, Role};
use ls_model::MatchupMatrix;
use ls_model::calibration::Calibration;
use ls_model::exposure::{DraftState, Popularity, d_scores, exposure_tree, lane_popularity};
use ls_model::game_eval::{GameEvaluator, Placed};
use ls_model::mastery::{
    Groups, MasteryTerm, ci95, decide, fit_logistic, leave_one_out_matchup_deviation,
    leave_one_out_points, masteries, matchup_deviations, matchup_shrink_k, player_bootstrap,
    player_mean_bootstrap, pooled_shrink_k, predict_logistic, shrink_k, to_win_points, with_term,
};
use ls_model::pool::tree::TreeChoice;
use ls_model::strategy::{
    Strategy, WeightedEvaluator, all_strategies, find_strategy, parse_strategies,
    strategy_from_dict, strategy_to_dict,
};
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

/// Poste d'une valeur de cas (`null` : inconnu).
fn role(value: &Value) -> Option<Role> {
    value
        .as_str()
        .map(|s| s.parse::<Role>().expect("poste valide"))
}

/// Liste de champions posés `[[nom, poste ou null], ...]`.
fn placed(matrix: &MatchupMatrix, list: &Value) -> Vec<Placed> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|pair| (id(matrix, &pair[0]), role(&pair[1])))
        .collect()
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

/// Évaluateurs déjà construits, par couple de K et calibration (les cas partagent ceux de `db_meta` :
/// construire un évaluateur précharge douze tables de paires).
#[derive(Default)]
struct Evaluators(HashMap<(u64, u64, String), GameEvaluator>);

impl Evaluators {
    /// Évaluateur d'un cas : les K de `db_meta` viennent de l'entrée, et la calibration appliquée de son
    /// champ `calibration` (les K du code sans lui).
    fn get(&mut self, matrix: &MatchupMatrix, input: &Value) -> &GameEvaluator {
        let k_matchup = input["k_matchup"].as_f64().unwrap();
        let k_synergy = input["k_synergy"].as_f64().unwrap();
        let calibration = input
            .get("calibration")
            .map(|c| Calibration::from_json(&c.to_string()).unwrap())
            .unwrap_or_default();
        self.0
            .entry((
                k_matchup.to_bits(),
                k_synergy.to_bits(),
                calibration.version.clone(),
            ))
            .or_insert_with(|| {
                GameEvaluator::new(matrix, k_matchup, k_synergy).with_calibration(calibration)
            })
    }
}

#[tokio::test]
async fn game_eval_match_python() {
    let db = imported().await;
    let matrix = MatchupMatrix::load(&db).await.unwrap();
    let mut outputs = Vec::new();
    let mut evaluators = Evaluators::default();
    for case in cases("game_eval") {
        let evaluator = evaluators.get(&matrix, &case.input);
        let allies = placed(&matrix, &case.input["allies"]);
        let enemies = placed(&matrix, &case.input["enemies"]);
        let synergies: Vec<Value> = [&allies, &enemies]
            .iter()
            .flat_map(|team| {
                (0..team.len())
                    .flat_map(move |i| (i + 1..team.len()).map(move |j| (team[i], team[j])))
            })
            .map(|(a, b)| {
                json!([
                    evaluator.synergy_points(a, b),
                    evaluator.synergy_logit(a, b)
                ])
            })
            .collect();
        let actual = json!({
            "team_logit": evaluator.team_logit(&allies, &enemies),
            "win_probability": evaluator.win_probability(&allies, &enemies),
            "contributions": {
                "allies": allies.iter().enumerate()
                    .map(|(i, &c)| evaluator.contribution(c, &allies[..i], &enemies))
                    .collect::<Vec<_>>(),
                "enemies": enemies.iter().enumerate()
                    .map(|(i, &c)| evaluator.contribution(c, &enemies[..i], &[]))
                    .collect::<Vec<_>>(),
            },
            "duels": allies.iter().flat_map(|&a| enemies.iter().map(move |&e| (a, e)))
                .map(|(a, e)| json!([
                    evaluator.duel_points(a, e),
                    evaluator.matchup_logit(a, e),
                    evaluator.has_matchup_data(a, e),
                ]))
                .collect::<Vec<_>>(),
            "synergies": synergies,
            "champions": allies.iter().chain(&enemies)
                .map(|&c| json!([
                    evaluator.strength_points(c),
                    evaluator.intrinsic_logit(c),
                    evaluator.draw_points(c),
                ]))
                .collect::<Vec<_>>(),
        });
        outputs.push((case, actual));
    }
    assert_all("game_eval", &outputs);
}

/// `[[nom, valeur], ...]` d'un cas, en parties `(String, f64)`.
fn name_values(list: &Value) -> Vec<(String, f64)> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|g| (g[0].as_str().unwrap().to_owned(), g[1].as_f64().unwrap()))
        .collect()
}

/// Liste de flottants d'un cas.
fn floats(list: &Value) -> Vec<f64> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect()
}

/// Liste de listes de flottants d'un cas.
fn float_rows(list: &Value) -> Vec<Vec<f64>> {
    list.as_array().unwrap().iter().map(floats).collect()
}

/// `[(bas, haut), ...]` d'un cas.
fn intervals(list: &Value) -> Vec<(f64, f64)> {
    float_rows(list).iter().map(|p| (p[0], p[1])).collect()
}

/// Joueurs d'un cas : une liste de [`Groups`].
fn players_of(list: &Value) -> Vec<Groups> {
    list.as_array().unwrap().iter().map(float_rows).collect()
}

#[allow(clippy::too_many_lines)]
fn mastery_case(input: &Value) -> Value {
    match input["part"].as_str().unwrap() {
        "shrink_k" => {
            let players = players_of(&input["players"]);
            json!({
                "per_player": players.iter().map(shrink_k).collect::<Vec<_>>(),
                "pooled": pooled_shrink_k(&players),
            })
        }
        "masteries" => {
            let norms: Option<BTreeMap<String, f64>> = input["norms"].as_object().map(|o| {
                o.iter()
                    .map(|(k, v)| (k.clone(), v.as_f64().unwrap()))
                    .collect()
            });
            let table = masteries(
                &name_values(&input["games"]),
                input["k"].as_f64().unwrap(),
                norms.as_ref(),
            );
            Value::Object(
                table
                    .into_iter()
                    .map(|(name, m)| {
                        (
                            name,
                            json!({
                                "champion": m.champion,
                                "games": m.games,
                                "raw_points": m.raw_points,
                                "points": m.points,
                            }),
                        )
                    })
                    .collect(),
            )
        }
        "term" => {
            let term = MasteryTerm::new(masteries(
                &name_values(&input["games"]),
                ls_domain::config::analysis::MASTERY_K,
                None,
            ));
            Value::Object(
                input["names"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|n| {
                        let n = n.as_str().unwrap();
                        (
                            n.to_owned(),
                            json!({
                                "logit": term.logit(n),
                                "points": term.points(n),
                                "games": term.games(n),
                            }),
                        )
                    })
                    .collect(),
            )
        }
        "win_points" => {
            let terms = floats(&input["terms"]);
            json!({
                "win_points": terms.iter().map(|&t| to_win_points(t)).collect::<Vec<_>>(),
                "with_term": floats(&input["probabilities"]).iter()
                    .map(|&p| terms.iter().map(|&t| with_term(p, t)).collect::<Vec<_>>())
                    .collect::<Vec<_>>(),
            })
        }
        "logistic" => {
            let players: Vec<String> = input["players"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p.as_str().unwrap().to_owned())
                .collect();
            let xs = float_rows(&input["xs"]);
            let ys: Vec<i64> = input["ys"]
                .as_array()
                .unwrap()
                .iter()
                .map(|y| y.as_i64().unwrap())
                .collect();
            let resamples = usize::try_from(input["resamples"].as_u64().unwrap()).unwrap();
            let seed = input["seed"].as_u64().unwrap();
            let coef = fit_logistic(&xs, &ys);
            let boot = player_bootstrap(&players, &xs, &ys, &coef, resamples, seed);
            let means = player_mean_bootstrap(&players, &floats(&input["values"]), resamples, seed);
            let pair = |ci: Option<(f64, f64)>| {
                let (low, high) = ci.unwrap();
                json!([low, high])
            };
            json!({
                "coef": coef,
                "predictions": xs.iter().take(5).map(|x| predict_logistic(&coef, x)).collect::<Vec<_>>(),
                "bootstrap": boot,
                "cis": (0..coef.len())
                    .map(|i| pair(ci95(&boot.iter().map(|b| b[i]).collect::<Vec<_>>())))
                    .collect::<Vec<_>>(),
                "means": means,
                "mean_ci": pair(ci95(&means)),
            })
        }
        "ci95" => {
            let (low, high) = ci95(&floats(&input["samples"])).unwrap();
            json!([low, high])
        }
        "decide" => {
            let gain = floats(&input["gain_ci"]);
            json!(decide(&intervals(&input["coef_cis"]), (gain[0], gain[1])))
        }
        "leave_one_out" => {
            let norms: Option<BTreeMap<String, f64>> = input["norms"].as_object().map(|o| {
                o.iter()
                    .map(|(k, v)| (k.clone(), v.as_f64().unwrap()))
                    .collect()
            });
            json!(leave_one_out_points(
                &name_values(&input["games"]),
                input["k"].as_f64().unwrap(),
                norms.as_ref(),
            ))
        }
        "matchup" => {
            let cells = players_of(&input["cells"]);
            let k2 = matchup_shrink_k(&cells);
            let games: Vec<(String, Option<String>, f64)> = input["games"]
                .as_array()
                .unwrap()
                .iter()
                .map(|g| {
                    (
                        g[0].as_str().unwrap().to_owned(),
                        g[1].as_str().map(str::to_owned),
                        g[2].as_f64().unwrap(),
                    )
                })
                .collect();
            let k2_input = input["k2"].as_f64().unwrap();
            json!({
                "k2": k2,
                "leave_one_out": leave_one_out_matchup_deviation(&games, k2_input),
                "deviations": matchup_deviations(&games, k2_input).into_iter()
                    .map(|((champion, opponent), (n, gap))| json!([champion, opponent, n, gap]))
                    .collect::<Vec<_>>(),
            })
        }
        other => panic!("partie inconnue : {other}"),
    }
}

#[test]
fn mastery_match_python() {
    let outputs: Vec<(Case, Value)> = cases("mastery")
        .into_iter()
        .map(|case| {
            let actual = mastery_case(&case.input);
            (case, actual)
        })
        .collect();
    assert_all("mastery", &outputs);
}

/// Stratégie en dict, avec l'indicateur `calibrated` (`_strategy_dict` de la sonde).
fn strategy_json(strategy: &Strategy) -> Value {
    let Value::Object(mut dict) = strategy_to_dict(strategy) else {
        panic!("strategy_to_dict rend un objet");
    };
    dict.insert("calibrated".to_owned(), json!(strategy.is_calibrated()));
    Value::Object(dict)
}

/// Stratégies perso d'un cas (dicts déjà validés par le Python).
fn custom_strategies(list: &Value) -> Vec<Strategy> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|raw| strategy_from_dict(raw.as_object().unwrap()).unwrap())
        .collect()
}

fn strategy_draft(matrix: &MatchupMatrix, base: &GameEvaluator, input: &Value) -> Value {
    let allies = placed(matrix, &input["allies"]);
    let enemies = placed(matrix, &input["enemies"]);
    let strategies = all_strategies(&custom_strategies(&input["custom"]));
    let mut output = Map::new();
    for strategy in &strategies {
        let weighted = WeightedEvaluator::new(base, strategy);
        let logit = weighted.team_logit(&allies, &enemies);
        let part_json = |p: ls_model::strategy::Parts| {
            json!({
                "force": p.force, "duel": p.duel, "other": p.other, "synergy": p.synergy,
            })
        };
        output.insert(
            strategy.name.clone(),
            json!({
                "calibrated": strategy.is_calibrated(),
                "team_logit": logit,
                "probability": WeightedEvaluator::probability(logit),
                "contributions": {
                    "allies": allies.iter().enumerate()
                        .map(|(i, &c)| weighted.contribution(c, &allies[..i], &enemies))
                        .collect::<Vec<_>>(),
                    "enemies": enemies.iter().enumerate()
                        .map(|(i, &c)| weighted.contribution(c, &enemies[..i], &[]))
                        .collect::<Vec<_>>(),
                },
                "parts": {
                    "allies": allies.iter().enumerate()
                        .map(|(i, &c)| part_json(weighted.parts(c, &allies[..i], &enemies)))
                        .collect::<Vec<_>>(),
                    "enemies": enemies.iter().enumerate()
                        .map(|(i, &c)| part_json(weighted.parts(c, &enemies[..i], &[])))
                        .collect::<Vec<_>>(),
                },
                "draw_correction": {
                    "allies": allies.iter().map(|&c| weighted.draw_correction(c, &enemies))
                        .collect::<Vec<_>>(),
                    "enemies": enemies.iter().map(|&c| weighted.draw_correction(c, &allies))
                        .collect::<Vec<_>>(),
                },
            }),
        );
    }
    Value::Object(output)
}

#[tokio::test]
async fn strategy_match_python() {
    let db = imported().await;
    let matrix = MatchupMatrix::load(&db).await.unwrap();
    let mut outputs = Vec::new();
    let mut evaluators = Evaluators::default();
    for case in cases("strategy") {
        let input = &case.input;
        let actual = match input["part"].as_str().unwrap() {
            "draft" => strategy_draft(&matrix, evaluators.get(&matrix, input), input),
            "validate" => match strategy_from_dict(input["raw"].as_object().unwrap()) {
                Ok(strategy) => json!({"ok": strategy_json(&strategy)}),
                Err(error) => json!({"error": error.to_string()}),
            },
            "parse" => Value::Array(
                parse_strategies(&input["raw"])
                    .iter()
                    .map(strategy_json)
                    .collect(),
            ),
            "find" => {
                let custom = custom_strategies(&input["custom"]);
                let found = find_strategy(input["name"].as_str(), &custom);
                let Value::Object(mut dict) = strategy_json(&found) else {
                    panic!("objet attendu");
                };
                dict.insert("system".to_owned(), json!(found.system));
                dict.insert("tree".to_owned(), json!(found.tree));
                Value::Object(dict)
            }
            "all" => json!(
                all_strategies(&custom_strategies(&input["custom"]))
                    .iter()
                    .map(|s| s.name.clone())
                    .collect::<Vec<_>>()
            ),
            other => panic!("partie inconnue : {other}"),
        };
        outputs.push((case, actual));
    }
    assert_all("strategy", &outputs);
}

/// Choix d'un arbre en `[nom, valeur]`.
fn choices_json(matrix: &MatchupMatrix, choices: &[TreeChoice]) -> Value {
    Value::Array(
        choices
            .iter()
            .map(|c| json!([name(matrix, c.champion), c.value]))
            .collect(),
    )
}

#[tokio::test]
async fn exposure_match_python() {
    let db = imported().await;
    let matrix = MatchupMatrix::load(&db).await.unwrap();
    let popularity: Popularity = lane_popularity(&matrix);
    let mut outputs = Vec::new();
    let mut evaluators = Evaluators::default();
    for case in cases("exposure") {
        let input = &case.input;
        let actual = match input["part"].as_str().unwrap() {
            "popularity" => Value::Object(
                popularity
                    .iter()
                    .map(|(lane, pool)| {
                        (
                            lane.as_str().to_owned(),
                            Value::Array(
                                pool.iter()
                                    .map(|&(champion, share)| {
                                        json!([name(&matrix, champion), share])
                                    })
                                    .collect(),
                            ),
                        )
                    })
                    .collect(),
            ),
            "d_scores" => {
                let evaluator = evaluators.get(&matrix, input);
                let allies = placed(&matrix, &input["allies"]);
                let enemies = placed(&matrix, &input["enemies"]);
                let unavailable = ids(&matrix, &input["unavailable"]);
                let state = DraftState {
                    allies: &allies,
                    enemies: &enemies,
                    unavailable: &unavailable,
                };
                let lane = role(&input["lane"]).unwrap();
                let candidates = ids(&matrix, &input["candidates"]);
                let scores = d_scores(&matrix, evaluator, lane, &candidates, &state, &popularity);
                Value::Array(
                    scores
                        .iter()
                        .map(|s| {
                            json!({
                                "champion": name(&matrix, s.champion),
                                "known": s.known,
                                "exposure": s.exposure,
                                "total": s.total(),
                            })
                        })
                        .collect(),
                )
            }
            "tree" => {
                let evaluator = evaluators.get(&matrix, input);
                let lane = role(&input["lane"]).unwrap();
                let pool = ids(&matrix, &input["pool"]);
                let tree = exposure_tree(&matrix, evaluator, lane, &pool, &popularity);
                json!({
                    "lane": tree.lane.map(Role::as_str),
                    "blind": choices_json(&matrix, &tree.blind),
                    "counters": tree.counters.iter()
                        .map(|(enemy, share, rows)| json!([
                            name(&matrix, *enemy),
                            share,
                            choices_json(&matrix, rows),
                        ]))
                        .collect::<Vec<_>>(),
                })
            }
            other => panic!("partie inconnue : {other}"),
        };
        outputs.push((case, actual));
    }
    assert_all("exposure", &outputs);
}
