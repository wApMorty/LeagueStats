//! Parité du référentiel et du découpage des prédictions (SPEC-62 §4.7, critère 8). Les cas
//! sont écrits par `scripts/parity/dump.py` : `reference_tables` compare l'import de `parity.db`
//! (base en mémoire) relu par les `list_*` ; `predictions_split` compare `split_picks`.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import, split_picks};
use ls_db::repo::reference::{
    list_champion_roles, list_champion_scores, list_champions, list_matchups, list_synergies,
};
use ls_domain::Role;
use ls_parity::{cases, check_output};
use serde_json::{Map, Value, json};

/// Colonnes des scores de `champion_scores`.
const SCORES: [&str; 6] = [
    "avg_delta2",
    "variance",
    "coverage",
    "peak_impact",
    "volatility",
    "target_ratio",
];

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

/// Lignes d'une table du référentiel relues par le dépôt, en JSON (mêmes noms que la sonde).
async fn rust_rows(db: &Db, table: &str) -> Vec<Value> {
    match table {
        "champions" => list_champions(db)
            .await
            .unwrap()
            .iter()
            .map(|r| json!({"id": r.id, "slug": r.slug, "name": r.name, "title": r.title}))
            .collect(),
        "champion_roles" => list_champion_roles(db)
            .await
            .unwrap()
            .iter()
            .map(|r| json!({"champion_id": r.champion_id, "role": r.role, "share": r.share}))
            .collect(),
        "matchups" => list_matchups(db)
            .await
            .unwrap()
            .iter()
            .map(|r| {
                json!({
                    "champion_id": r.champion_id, "enemy_id": r.enemy_id, "role": r.role,
                    "winrate": r.winrate, "delta1": r.delta1, "delta2": r.delta2,
                    "pickrate": r.pickrate, "games": r.games,
                })
            })
            .collect(),
        "synergies" => list_synergies(db)
            .await
            .unwrap()
            .iter()
            .map(|r| {
                json!({
                    "champion_id": r.champion_id, "ally_id": r.ally_id, "role": r.role,
                    "winrate": r.winrate, "delta1": r.delta1, "delta2": r.delta2,
                    "pickrate": r.pickrate, "games": r.games,
                })
            })
            .collect(),
        "champion_scores" => list_champion_scores(db)
            .await
            .unwrap()
            .iter()
            .map(|r| {
                json!({
                    "champion_id": r.champion_id, "scope": r.scope,
                    "avg_delta2": r.avg_delta2, "variance": r.variance,
                    "coverage": r.coverage, "peak_impact": r.peak_impact,
                    "volatility": r.volatility, "target_ratio": r.target_ratio,
                })
            })
            .collect(),
        other => panic!("table inconnue de la sonde reference_tables : {other}"),
    }
}

/// Colonne de regroupement et mesures sommées par table (miroir de `REFERENCE_TABLES`).
fn group_and_measures(table: &str) -> (Option<&'static str>, Vec<&'static str>) {
    let matchup = vec!["games", "winrate", "delta1", "delta2", "pickrate"];
    match table {
        "champions" => (None, Vec::new()),
        "champion_roles" => (Some("role"), vec!["share"]),
        "matchups" | "synergies" => (Some("role"), matchup),
        "champion_scores" => (Some("scope"), SCORES.to_vec()),
        other => panic!("table inconnue de la sonde reference_tables : {other}"),
    }
}

/// Somme des valeurs non NULL (`null` si aucune), comme SQL `SUM`. `games` est un entier.
fn sum(members: &[&Value], column: &str) -> Value {
    let present: Vec<&Value> = members
        .iter()
        .map(|row| &row[column])
        .filter(|v| !v.is_null())
        .collect();
    if present.is_empty() {
        Value::Null
    } else if column == "games" {
        json!(present.iter().filter_map(|v| v.as_i64()).sum::<i64>())
    } else {
        json!(present.iter().filter_map(|v| v.as_f64()).sum::<f64>())
    }
}

/// Partie `sums` : compte total et, par groupe, compte et sommes des mesures.
fn sums(rows: &[Value], group: Option<&str>, measures: &[&str]) -> Value {
    let mut out = Map::new();
    out.insert("count".to_owned(), json!(rows.len()));
    let Some(group) = group else {
        return Value::Object(out);
    };
    let mut groups: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for row in rows {
        let value = row[group].as_str().unwrap().to_owned();
        groups.entry(value).or_default().push(row);
    }
    let mut out_groups = Map::new();
    for (value, members) in &groups {
        let mut entry = Map::new();
        entry.insert("count".to_owned(), json!(members.len()));
        for measure in measures {
            entry.insert((*measure).to_owned(), sum(members, measure));
        }
        out_groups.insert(value.clone(), Value::Object(entry));
    }
    out.insert("groups".to_owned(), Value::Object(out_groups));
    Value::Object(out)
}

/// Partie `rows` : compte, 10 premières et 10 dernières lignes.
fn rows_part(rows: &[Value]) -> Value {
    json!({
        "count": rows.len(),
        "first": rows.iter().take(10).cloned().collect::<Vec<Value>>(),
        "last": rows[rows.len().saturating_sub(10)..].to_vec(),
    })
}

#[tokio::test]
async fn reference_tables_match_python() {
    let cases = cases("reference_tables");
    assert!(!cases.is_empty(), "aucun cas dans cases/reference_tables");

    let db = imported().await;
    let mut ecarts = Vec::new();
    for case in &cases {
        let table = case.input["table"].as_str().unwrap();
        let rows = rust_rows(&db, table).await;
        let actual = match case.input["part"].as_str().unwrap() {
            "sums" => {
                let (group, measures) = group_and_measures(table);
                sums(&rows, group, &measures)
            }
            "rows" => rows_part(&rows),
            other => panic!("partie inconnue : {other}"),
        };
        if let Err(message) = check_output(case, &actual) {
            ecarts.push(format!("{}: {message}", case.file.display()));
        }
    }
    assert!(
        ecarts.is_empty(),
        "{} écart(s) de parité :\n{}",
        ecarts.len(),
        ecarts.join("\n")
    );
}

#[test]
fn predictions_split_match_python() {
    let cases = cases("predictions_split");
    assert!(!cases.is_empty(), "aucun cas dans cases/predictions_split");

    let mut ecarts = Vec::new();
    for (index, case) in cases.iter().enumerate() {
        let ally = case.input["ally"].as_str().unwrap();
        let enemy = case.input["enemy"].as_str().unwrap();
        let lanes = case.input["lanes"].as_str();
        let id = i64::try_from(index).unwrap();
        let picks = match split_picks(id, ally, enemy, lanes) {
            Ok(picks) => picks,
            Err(error) => {
                ecarts.push(format!("{}: {error}", case.file.display()));
                continue;
            }
        };
        let roles = lanes.map(|_| {
            picks
                .ally
                .iter()
                .map(|(_, role)| role.map(Role::as_str))
                .collect::<Vec<_>>()
        });
        let actual = json!({
            "ally": picks.ally.iter().map(|(id, _)| *id).collect::<Vec<i64>>(),
            "enemy": picks.enemy,
            "roles": roles,
        });
        if let Err(message) = check_output(case, &actual) {
            ecarts.push(format!("{}: {message}", case.file.display()));
        }
    }
    assert!(
        ecarts.is_empty(),
        "{} écart(s) de parité :\n{}",
        ecarts.len(),
        ecarts.join("\n")
    );
}
