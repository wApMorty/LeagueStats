//! Parité des écrans Stratégies et Plans de jeu (SPEC-68 tâche 370) : sonde `client_plans`, écrite par
//! `scripts/parity/client_plans.py`. `strategies_view` et `edit_strategy`, `plans_screen`, `plan_save_of` et
//! `plan_delete_of` doivent rendre ce que rendent `strategies_view` et `edit`, `page_view` et les routes
//! `POST /plans` et `/plans/supprimer` du client Python, au caractère près.

#![allow(clippy::unwrap_used)]

use std::collections::HashMap;

use ls_app::views::strategies::{custom_of, strategies_view};
use ls_app::{edit_strategy, plan_delete_of, plan_save_of, plans_screen};
use ls_db::Db;
use ls_db::repo::derived::{DerivedKey, put_derived};
use ls_db::repo::plans::{GamePlanRow, insert_game_plans, list_game_plans};
use ls_db::repo::pools::{
    PoolChampionRow, PoolRow, RolePoolRow, insert_pool_champions, insert_pools, insert_role_pools,
};
use ls_db::repo::reference::{ChampionRow, MatchupRow, insert_champions, insert_matchups};
use ls_db::repo::settings::{
    SettingsRow, StrategyRow, insert_settings, insert_strategies, list_settings, list_strategies,
};
use ls_domain::view::PlanSheet;
use ls_parity::{Case, cases, check_output};
use serde_json::{Value, json};

/// Le rôle d'un pool en base pour le rôle du Python (`custom` : aucun).
fn role_of(python: &str) -> Option<&'static str> {
    match python {
        "top" => Some("top"),
        "jungle" => Some("jungle"),
        "mid" => Some("middle"),
        "adc" => Some("bottom"),
        "support" => Some("support"),
        _ => None,
    }
}

fn compare(case: &Case, actual: &Value, gaps: &mut Vec<String>) {
    if let Err(gap) = check_output(case, actual) {
        gaps.push(format!(
            "{} ({}) : {gap}",
            case.input["label"].as_str().unwrap(),
            case.file.display()
        ));
    }
}

fn finish(gaps: &[String], count: usize, least: usize) {
    assert!(count >= least, "les cas : {count}");
    assert!(
        gaps.is_empty(),
        "{} écart(s) de parité :\n{}",
        gaps.len(),
        gaps.join("\n")
    );
}

/// Une chaîne facultative de l'entrée.
fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

/// Les réglages du cas : le pool par défaut, le poste de la page Méta, la stratégie active.
fn settings(
    active_pool: Option<i64>,
    meta_role: Option<String>,
    strategy: Option<String>,
) -> SettingsRow {
    SettingsRow {
        id: 1,
        auto_hover: Some(false),
        auto_accept_queue: Some(false),
        auto_ban_hover: Some(false),
        active_pool_id: active_pool,
        motion: None,
        active_strategy: strategy,
        meta_role,
        scrape_tier: None,
    }
}

/// Les matchups de l'entrée.
fn matchup_rows(input: &Value) -> Vec<MatchupRow> {
    input["matchups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| MatchupRow {
            champion_id: row[0].as_i64().unwrap(),
            enemy_id: row[1].as_i64().unwrap(),
            role: row[2].as_str().unwrap().to_owned(),
            winrate: 50.0,
            delta1: 0.0,
            delta2: 0.0,
            pickrate: row[3].as_f64().unwrap(),
            games: 100,
        })
        .collect()
}

/// Les fiches de l'entrée.
fn plan_rows(input: &Value) -> Vec<GamePlanRow> {
    input["plans"]
        .as_array()
        .unwrap()
        .iter()
        .zip(1_i64..)
        .map(|(plan, id)| GamePlanRow {
            id,
            champion_id: plan["champion"].as_i64().unwrap(),
            role: plan["role"].as_str().unwrap().to_owned(),
            opponent_id: plan["opponent"].as_i64().unwrap(),
            identity: text(&plan["identity"]),
            power_spikes: text(&plan["power_spikes"]),
            prio_1: text(&plan["prio_1"]),
            prio_2: text(&plan["prio_2"]),
            prio_3: text(&plan["prio_3"]),
            prio_note: text(&plan["prio_note"]),
            wave_plan: text(&plan["wave_plan"]),
            wave_note: text(&plan["wave_note"]),
            threats: text(&plan["threats"]),
            mid_game: text(&plan["mid_game"]),
            source: text(&plan["source"]),
            updated_ms: 0,
        })
        .collect()
}

/// La base d'un cas d'écran Plans de jeu : champions, matchups, pools, fiches, indices et réglages.
async fn seeded_plans(input: &Value) -> Db {
    let db = Db::open_in_memory().await.unwrap();
    let rows = input["champion_rows"].as_array().unwrap();
    let id_of = |name: &str| -> i64 {
        rows.iter()
            .find(|row| row[1] == name)
            .map(|row| row[0].as_i64().unwrap())
            .unwrap()
    };
    let champions: Vec<ChampionRow> = rows
        .iter()
        .map(|row| ChampionRow {
            id: row[0].as_i64().unwrap(),
            slug: row[1].as_str().unwrap().to_owned(),
            name: row[1].as_str().unwrap().to_owned(),
            title: None,
        })
        .collect();
    let matchups = matchup_rows(input);
    let plans = plan_rows(input);
    let pools = input["pools"].as_array().unwrap();
    let pool_rows: Vec<PoolRow> = pools
        .iter()
        .zip(1_i64..)
        .map(|(pool, id)| PoolRow {
            id,
            name: pool["name"].as_str().unwrap().to_owned(),
            role: role_of(pool["role"].as_str().unwrap()).map(str::to_owned),
            description: None,
        })
        .collect();
    let members: Vec<PoolChampionRow> = pools
        .iter()
        .zip(1_i64..)
        .flat_map(|(pool, pool_id)| {
            pool["champions"]
                .as_array()
                .unwrap()
                .iter()
                .zip(0_i64..)
                .map(move |(name, position)| (pool_id, position, name))
        })
        .map(|(pool_id, position, name)| PoolChampionRow {
            pool_id,
            position,
            champion_id: id_of(name.as_str().unwrap()),
        })
        .collect();
    let pool_id = |name: &str| {
        pool_rows
            .iter()
            .find(|row| row.name == name)
            .map(|row| row.id)
    };
    let designated: Vec<RolePoolRow> = input["by_role"]
        .as_object()
        .unwrap()
        .iter()
        .filter_map(|(role, name)| {
            Some(RolePoolRow {
                role: role.clone(),
                pool_id: pool_id(name.as_str()?)?,
            })
        })
        .collect();
    let mut tx = db.begin().await.unwrap();
    insert_champions(&mut tx, &champions).await.unwrap();
    insert_matchups(&mut tx, &matchups).await.unwrap();
    insert_game_plans(&mut tx, &plans).await.unwrap();
    insert_pools(&mut tx, &pool_rows).await.unwrap();
    insert_pool_champions(&mut tx, &members).await.unwrap();
    insert_role_pools(&mut tx, &designated).await.unwrap();
    let active = input["active"].as_str().and_then(pool_id);
    insert_settings(&mut tx, &settings(active, text(&input["meta_lane"]), None))
        .await
        .unwrap();
    if !input["indices"].as_object().unwrap().is_empty() {
        put_derived(&mut tx, DerivedKey::LaneIndices, &input["indices"], 0)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    db
}

/// Les fiches restantes, au format de la sonde.
async fn plans_left(db: &Db) -> Value {
    let rows = list_game_plans(db).await.unwrap();
    Value::Array(
        rows.iter()
            .map(|row| {
                json!({
                    "champion": row.champion_id, "role": row.role, "opponent": row.opponent_id,
                    "identity": row.identity, "power_spikes": row.power_spikes, "prio_1": row.prio_1,
                    "prio_2": row.prio_2, "prio_3": row.prio_3, "prio_note": row.prio_note,
                    "wave_plan": row.wave_plan, "wave_note": row.wave_note, "threats": row.threats,
                    "mid_game": row.mid_game, "source": row.source,
                })
            })
            .collect(),
    )
}

#[tokio::test]
async fn l_ecran_plans_de_jeu_et_ses_saisies_sont_ceux_du_client_python() {
    let all = cases("client_plans");
    let mut gaps = Vec::new();
    let mut count = 0;
    for case in all
        .iter()
        .filter(|case| case.input["op"] != "view" && case.input["op"] != "edit")
    {
        count += 1;
        let input = &case.input;
        let db = seeded_plans(input).await;
        let actual = match input["op"].as_str().unwrap() {
            "page" => {
                let view = plans_screen(&db, input["role"].as_str()).await.unwrap();
                serde_json::to_value(&view).unwrap()
            }
            "save" => {
                let sheet: PlanSheet = serde_json::from_value(input["sheet"].clone()).unwrap();
                let card = plan_save_of(&db, sheet, input["add"].as_bool().unwrap())
                    .await
                    .unwrap();
                json!({"card": card, "plans": plans_left(&db).await})
            }
            _ => {
                let refused = plan_delete_of(
                    &db,
                    input["champion"].as_i64().unwrap(),
                    input["role"].as_str().unwrap(),
                    input["opponent"].as_i64().unwrap(),
                )
                .await
                .err()
                .map(|refusal| refusal.message);
                json!({"refused": refused, "plans": plans_left(&db).await})
            }
        };
        compare(case, &actual, &mut gaps);
    }
    finish(&gaps, count, 25);
}

/// La base d'un cas d'écran Stratégies : la stratégie active et les stratégies perso.
async fn seeded_strategies(input: &Value) -> Db {
    let db = Db::open_in_memory().await.unwrap();
    let rows: Vec<StrategyRow> = input["custom"]
        .as_array()
        .unwrap()
        .iter()
        .map(|raw| StrategyRow {
            name: raw["name"].as_str().unwrap().to_owned(),
            force: raw["force"].as_f64().unwrap(),
            duel: raw["duel"].as_f64().unwrap(),
            other: raw["other"].as_f64().unwrap(),
            synergy: raw["synergy"].as_f64().unwrap(),
            mastery: raw["mastery"].as_f64().unwrap(),
            search: raw["search"].as_bool().unwrap(),
        })
        .collect();
    let mut tx = db.begin().await.unwrap();
    insert_strategies(&mut tx, &rows).await.unwrap();
    insert_settings(&mut tx, &settings(None, None, text(&input["active"])))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    db
}

#[tokio::test]
async fn l_ecran_strategies_et_ses_actions_sont_ceux_du_client_python() {
    let all = cases("client_plans");
    let mut gaps = Vec::new();
    let mut count = 0;
    for case in all
        .iter()
        .filter(|case| case.input["op"] == "view" || case.input["op"] == "edit")
    {
        count += 1;
        let input = &case.input;
        let db = seeded_strategies(input).await;
        let actual = if input["op"] == "view" {
            let active = list_settings(&db).await.unwrap().unwrap().active_strategy;
            let custom = custom_of(&list_strategies(&db).await.unwrap());
            let notice = text(&input["notice"]);
            let view = strategies_view(
                active.as_deref(),
                &custom,
                input["selected"].as_str(),
                notice,
            );
            json!({"view": view, "reload": false})
        } else {
            let form: HashMap<String, String> = input["form"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap().to_owned()))
                .collect();
            let edited = edit_strategy(
                &db,
                input["action"].as_str().unwrap(),
                input["name"].as_str().unwrap(),
                &form,
            )
            .await
            .unwrap();
            json!({"view": edited.view, "reload": edited.reload})
        };
        compare(case, &actual, &mut gaps);
    }
    finish(&gaps, count, 40);
}

/// Les états limites que la sonde doit couvrir.
#[test]
fn la_sonde_couvre_les_etats_limites() {
    let all = cases("client_plans");
    let by_label = |label: &str| {
        all.iter()
            .find(|case| case.input["label"] == label)
            .unwrap_or_else(|| panic!("cas {label}"))
    };
    assert_eq!(by_label("saisie reajout").output["card"], Value::Null);
    assert_eq!(
        by_label("saisie poste refuse").output["card"]["notice"],
        "Poste inconnu : 'mid'"
    );
    assert_eq!(by_label("modifier Alpha").output["reload"], true);
    assert_eq!(
        by_label("modifier Alpha autre active").output["reload"],
        false
    );
    assert_eq!(
        by_label("supprimer Beta pas active").output["reload"],
        false
    );
    assert_eq!(
        by_label("supprimer Alpha").output["view"]["active"],
        "Arbre"
    );
    assert_eq!(
        by_label("dupliquer Simple plein").output["view"]["count"],
        6
    );
}
