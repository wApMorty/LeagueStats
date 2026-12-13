//! Parité de l'écran Pool (SPEC-68 tâche 369 a) : sonde `client_pool`, écrite par
//! `scripts/parity/client_pool.py`. Un cas de vue ou d'édition donne les champions de la base, les pools
//! système, les pools de l'utilisateur, le pool par défaut et les pools par poste ; un cas d'arbre donne un
//! pool sur `parity.db`. `pool_view`, `edit_pool` et `tree_view` doivent rendre ce que rendent `pools_view`,
//! `edit` (avec la logique de la route) et `tree_view` du client Python, au caractère près.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use ls_app::edit_pool;
use ls_app::views::Champions;
use ls_app::views::pool::{find, pool_view, read_names, tree_view};
use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};
use ls_db::repo::derived::{DerivedKey, put_derived};
use ls_db::repo::pools::{
    PoolChampionRow, PoolRow, RolePoolRow, insert_pool_champions, insert_pools, insert_role_pools,
};
use ls_db::repo::reference::{
    ChampionRow, MatchupRow, insert_champions, insert_matchups, list_champions,
};
use ls_db::repo::settings::{SettingsRow, insert_settings};
use ls_draft::pool::load_pools;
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

/// Écrit les pools de l'entrée, leurs désignations et le pool par défaut ; `ids` : champion par nom.
async fn write_pools(db: &Db, input: &Value, ids: &dyn Fn(&str) -> i64) {
    let pools = input["pools"].as_array().unwrap();
    let mut tx = db.begin().await.unwrap();
    let mut rows = Vec::new();
    let mut members = Vec::new();
    for (index, pool) in pools.iter().enumerate() {
        let id = i64::try_from(index).unwrap() + 1;
        let description = pool["description"].as_str().filter(|text| !text.is_empty());
        rows.push(PoolRow {
            id,
            name: pool["name"].as_str().unwrap().to_owned(),
            role: role_of(pool["role"].as_str().unwrap()).map(str::to_owned),
            description: description.map(str::to_owned),
        });
        for (position, champion) in pool["champions"].as_array().unwrap().iter().enumerate() {
            members.push(PoolChampionRow {
                pool_id: id,
                position: i64::try_from(position).unwrap(),
                champion_id: ids(champion.as_str().unwrap()),
            });
        }
    }
    insert_pools(&mut tx, &rows).await.unwrap();
    insert_pool_champions(&mut tx, &members).await.unwrap();
    let pool_id = |name: &str| rows.iter().find(|row| row.name == name).map(|row| row.id);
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
    insert_role_pools(&mut tx, &designated).await.unwrap();
    let settings = SettingsRow {
        id: 1,
        auto_hover: Some(false),
        auto_accept_queue: Some(false),
        auto_ban_hover: Some(false),
        active_pool_id: input["active"].as_str().and_then(pool_id),
        motion: None,
        active_strategy: None,
        meta_role: None,
        scrape_tier: None,
    };
    insert_settings(&mut tx, &settings).await.unwrap();
    tx.commit().await.unwrap();
}

/// La base d'un cas de vue ou d'édition : les champions de l'entrée, un matchup par champion et poste de
/// `system` (d'où les pools « All <poste> Champions »), puis les pools de l'utilisateur.
async fn seeded(input: &Value) -> Db {
    let db = Db::open_in_memory().await.unwrap();
    let names: Vec<&str> = input["champions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap())
        .collect();
    let ids = |name: &str| -> i64 {
        i64::try_from(names.iter().position(|known| *known == name).unwrap()).unwrap() + 1
    };
    let champions: Vec<ChampionRow> = names
        .iter()
        .map(|name| ChampionRow {
            id: ids(name),
            slug: (*name).to_owned(),
            name: (*name).to_owned(),
            title: None,
        })
        .collect();
    let mut matchups = Vec::new();
    for (lane, list) in input["system"].as_object().unwrap() {
        for name in list.as_array().unwrap() {
            let id = ids(name.as_str().unwrap());
            matchups.push(MatchupRow {
                champion_id: id,
                enemy_id: id,
                role: lane.clone(),
                winrate: 50.0,
                delta1: 0.0,
                delta2: 0.0,
                pickrate: 1.0,
                games: 100,
            });
        }
    }
    let mut tx = db.begin().await.unwrap();
    insert_champions(&mut tx, &champions).await.unwrap();
    insert_matchups(&mut tx, &matchups).await.unwrap();
    tx.commit().await.unwrap();
    write_pools(&db, input, &ids).await;
    db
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

#[tokio::test]
async fn l_ecran_pool_et_ses_editions_sont_ceux_du_client_python() {
    let all = cases("client_pool");
    let mut gaps = Vec::new();
    let mut count = 0;
    for case in all.iter().filter(|case| case.input["op"] != "tree") {
        count += 1;
        let input = &case.input;
        let db = seeded(input).await;
        let actual = if input["op"] == "view" {
            let names = read_names(&db).await.unwrap();
            let pools = load_pools(&db).await.unwrap();
            let notice = input["notice"].as_str().map(str::to_owned);
            let view = pool_view(&pools, &names, input["selected"].as_str(), notice);
            json!({"view": view, "reload": false})
        } else {
            let (action, name, arg) = (
                input["action"].as_str().unwrap(),
                input["name"].as_str().unwrap(),
                input["arg"].as_str().unwrap(),
            );
            let edited = edit_pool(&db, action, name, arg).await.unwrap();
            json!({"view": edited.view, "reload": edited.reload})
        };
        compare(case, &actual, &mut gaps);
    }
    assert!(count >= 40, "les cas de vue et d'édition : {count}");
    assert!(
        gaps.is_empty(),
        "{} écart(s) de parité :\n{}",
        gaps.len(),
        gaps.join("\n")
    );
}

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

/// Le référentiel de `parity.db`, les K de shrink de l'entrée, et les pools de l'entrée.
async fn parity_with_pools(input: &Value) -> Db {
    let db = Db::open_in_memory().await.unwrap();
    let source = LegacySource {
        db: parity_db(),
        json_dir: None,
        model: None,
    };
    let scope = Scope {
        reference: true,
        personal: false,
    };
    import(&source, &db, scope).await.unwrap();
    let k = input["k"].as_array().unwrap();
    let value = json!({"matchups": k[0], "synergies": k[1]});
    let mut tx = db.begin().await.unwrap();
    put_derived(&mut tx, DerivedKey::ShrinkK, &value, 0)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let known = list_champions(&db).await.unwrap();
    let ids = |name: &str| known.iter().find(|row| row.name == name).unwrap().id;
    write_pools(&db, input, &ids).await;
    db
}

#[tokio::test]
async fn l_arbre_du_pool_est_celui_du_client_python() {
    let all = cases("client_pool");
    let mut gaps = Vec::new();
    let mut count = 0;
    for case in all.iter().filter(|case| case.input["op"] == "tree") {
        count += 1;
        let db = parity_with_pools(&case.input).await;
        let pools = load_pools(&db).await.unwrap();
        let pool = find(&pools, case.input["name"].as_str().unwrap()).unwrap();
        let champions = Champions::new(
            list_champions(&db)
                .await
                .unwrap()
                .into_iter()
                .map(|row| (row.id, row.slug, row.name)),
        );
        let tree = tree_view(&db, &pools, pool, champions).await;
        compare(case, &serde_json::to_value(&tree).unwrap(), &mut gaps);
    }
    assert!(count >= 6, "les cas d'arbre : {count}");
    assert!(
        gaps.is_empty(),
        "{} écart(s) de parité :\n{}",
        gaps.len(),
        gaps.join("\n")
    );
}

/// Les états limites que la sonde doit couvrir.
#[test]
fn la_sonde_couvre_les_etats_limites() {
    let all = cases("client_pool");
    let by_label = |label: &str| {
        all.iter()
            .find(|case| case.input["label"] == label)
            .unwrap_or_else(|| panic!("cas {label}"))
    };
    assert_eq!(by_label("pool_vide").output["t"], Value::Null);
    assert_eq!(by_label("pool_vide").output["message"], "Pool vide");
    assert_eq!(
        by_label("pool_vide_sans_poste").output["message"],
        "Aucun poste pour ce pool"
    );
    let single = &by_label("un_seul_champion").output["t"]["rows"][0];
    assert_eq!(single["fallback"], Value::Null);
    assert_eq!(by_label("ajouter Mes mids lux").output["reload"], true);
    assert_eq!(by_label("ajouter Mon top Teemo").output["reload"], false);
    assert_eq!(by_label("role Mon top middle").output["reload"], false);
}
