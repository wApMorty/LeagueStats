//! Parité de l'écran Méta du poste (SPEC-68 tâche 369 b) : sonde `client_meta`, écrite par
//! `scripts/parity/client_meta.py`. Un cas donne l'état de départ (pools, préférences, exclusions, cartes
//! passées, scrapes) sur `parity.db`, puis une opération : la page, le panneau, ou l'une des cinq actions.
//! La vue ou le panneau rendu, le rechargement du Live Coach et l'état écrit doivent être ceux du client
//! Python, au caractère près.

#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use ls_app::views::Champions;
use ls_app::views::meta_aside::{GenCache, Mode, lane_of, read_inputs, size_of};
use ls_app::{
    Ask, Env, meta_create_panel, meta_exclude_panel, meta_generate_panel, meta_pass_panel,
    meta_screen, meta_take_panel,
};
use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};
use ls_db::repo::derived::{DerivedKey, put_derived};
use ls_db::repo::pools::{
    PoolChampionRow, PoolExclusionRow, PoolRow, PoolSwipeRow, RolePoolRow, insert_pool_champions,
    insert_pool_exclusions, insert_pool_swipes, insert_pools, insert_role_pools,
    list_pool_exclusions, list_pool_swipes,
};
use ls_db::repo::reference::{
    ChampionRow, list_champion_roles, list_champions, list_matchups, list_synergies,
    replace_scraped,
};
use ls_db::repo::scrape_archives::archive_current;
use ls_db::repo::scrape_runs::{ScrapeRunRow, insert_scrape_run};
use ls_db::repo::settings::{SettingsRow, insert_settings, list_settings};
use ls_domain::config::client::POOL_ROLE_LABELS;
use ls_domain::view::MetaAside;
use ls_domain::{ChampionId, Role};
use ls_draft::pool::{Pool, Pools, load_pools};
use ls_parity::{Case, cases, check_output};
use serde_json::{Value, json};

/// 2026-11-26 12:00 UTC : la date des pools générés de la sonde.
const NOW_MS: i64 = 1_795_694_400_000;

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

/// Le libellé du poste dans le nom d'un pool système (« Mid » pour `middle`).
fn label_of(lane: &str) -> &'static str {
    POOL_ROLE_LABELS
        .iter()
        .find(|(key, _)| *key == lane)
        .map_or("", |(_, label)| label)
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

fn run_row(finished_ms: i64) -> ScrapeRunRow {
    ScrapeRunRow {
        id: 0,
        started_ms: finished_ms - 1000,
        finished_ms,
        status: "ok".to_owned(),
        window: "7".to_owned(),
        tier: "emerald_plus".to_owned(),
        pages_ok: 1,
        pages_failed: 0,
        matchups: 1,
        synergies: 1,
        lanes: "{}".to_owned(),
        warnings: "[]".to_owned(),
        error: None,
    }
}

/// Écrit les fins de scrape de l'entrée, la plus récente d'abord : la base est celle de `parity.db`, et
/// l'archive (si deux scrapes) le même référentiel au signal inversé, comme la sauvegarde du Python.
async fn write_scrapes(db: &Db, scrapes: &[i64]) {
    let champions = list_champions(db).await.unwrap();
    let roles = list_champion_roles(db).await.unwrap();
    let matchups = list_matchups(db).await.unwrap();
    let synergies = list_synergies(db).await.unwrap();
    if let [new, old] = scrapes {
        let flip = |delta: f64| -delta;
        let flipped_matchups: Vec<_> = matchups
            .iter()
            .cloned()
            .map(|mut row| {
                (row.delta1, row.delta2) = (flip(row.delta1), flip(row.delta2));
                row
            })
            .collect();
        let flipped_synergies: Vec<_> = synergies
            .iter()
            .cloned()
            .map(|mut row| {
                (row.delta1, row.delta2) = (flip(row.delta1), flip(row.delta2));
                row
            })
            .collect();
        let mut tx = db.begin().await.unwrap();
        insert_scrape_run(&mut tx, &run_row(*old)).await.unwrap();
        replace_scraped(
            &mut tx,
            &champions,
            &roles,
            &flipped_matchups,
            &flipped_synergies,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut tx = db.begin().await.unwrap();
        archive_current(&mut tx).await.unwrap();
        replace_scraped(&mut tx, &champions, &roles, &matchups, &synergies)
            .await
            .unwrap();
        insert_scrape_run(&mut tx, &run_row(*new)).await.unwrap();
        tx.commit().await.unwrap();
    } else {
        let mut tx = db.begin().await.unwrap();
        insert_scrape_run(&mut tx, &run_row(scrapes[0]))
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
}

/// La base d'un cas : `parity.db`, ses K de shrink, ses scrapes, les pools, les exclusions et les cartes
/// passées de l'entrée.
async fn seeded(input: &Value) -> Db {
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
    let mut tx = db.begin().await.unwrap();
    let value = json!({"matchups": k[0], "synergies": k[1]});
    put_derived(&mut tx, DerivedKey::ShrinkK, &value, 0)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let scrapes: Vec<i64> = input["scrapes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|ms| ms.as_i64().unwrap())
        .collect();
    write_scrapes(&db, &scrapes).await;
    let known = list_champions(&db).await.unwrap();
    let id = |name: &str| known.iter().find(|row| row.name == name).unwrap().id;
    write_pools(&db, input, &id).await;
    let lane_rows = |key: &str| -> Vec<(String, i64)> {
        input[key]
            .as_object()
            .unwrap()
            .iter()
            .flat_map(|(lane, names)| {
                names
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|name| (lane.clone(), id(name.as_str().unwrap())))
            })
            .collect()
    };
    let mut tx = db.begin().await.unwrap();
    let exclusions: Vec<PoolExclusionRow> = lane_rows("exclusions")
        .into_iter()
        .map(|(role, champion_id)| PoolExclusionRow { role, champion_id })
        .collect();
    insert_pool_exclusions(&mut tx, &exclusions).await.unwrap();
    let passes: Vec<PoolSwipeRow> = lane_rows("passes")
        .into_iter()
        .map(|(role, champion_id)| PoolSwipeRow {
            role,
            champion_id,
            data_version_ms: scrapes[0],
        })
        .collect();
    insert_pool_swipes(&mut tx, &passes).await.unwrap();
    tx.commit().await.unwrap();
    db
}

/// Écrit les pools de l'entrée, leurs désignations, le pool par défaut et le poste mémorisé.
async fn write_pools(db: &Db, input: &Value, id: &dyn Fn(&str) -> i64) {
    let mut tx = db.begin().await.unwrap();
    let (mut rows, mut members) = (Vec::new(), Vec::new());
    for (index, pool) in input["pools"].as_array().unwrap().iter().enumerate() {
        let pool_id = i64::try_from(index).unwrap() + 1;
        let description = pool["description"].as_str().filter(|text| !text.is_empty());
        rows.push(PoolRow {
            id: pool_id,
            name: pool["name"].as_str().unwrap().to_owned(),
            role: role_of(pool["role"].as_str().unwrap()).map(str::to_owned),
            description: description.map(str::to_owned),
        });
        for (position, champion) in pool["champions"].as_array().unwrap().iter().enumerate() {
            members.push(PoolChampionRow {
                pool_id,
                position: i64::try_from(position).unwrap(),
                champion_id: id(champion.as_str().unwrap()),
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
        meta_role: input["meta_lane"].as_str().map(str::to_owned),
        scrape_tier: None,
    };
    insert_settings(&mut tx, &settings).await.unwrap();
    tx.commit().await.unwrap();
}

/// Les noms des champions de la base, par identifiant.
async fn names_of(db: &Db) -> HashMap<ChampionId, String> {
    list_champions(db)
        .await
        .unwrap()
        .into_iter()
        .map(|row| (ChampionId(u32::try_from(row.id).unwrap()), row.name))
        .collect()
}

/// `after` de la sonde : pools de l'utilisateur, pools par poste, pool par défaut, exclusions, cartes passées
/// (de la version courante) et poste mémorisé.
async fn after(db: &Db, version_ms: i64) -> Value {
    let names = names_of(db).await;
    let pools = load_pools(db).await.unwrap();
    let list = |champions: &[ChampionId]| -> Vec<&str> {
        champions.iter().map(|id| names[id].as_str()).collect()
    };
    let user: BTreeMap<&str, Vec<&str>> = pools
        .all()
        .iter()
        .filter(|pool| !pool.system)
        .map(|pool| (pool.name.as_str(), list(&pool.champions)))
        .collect();
    let by_role: BTreeMap<&str, &str> = Role::ALL
        .into_iter()
        .filter_map(|lane| Some((lane.as_str(), pools.designated(lane)?.name.as_str())))
        .collect();
    let by_name = |rows: Vec<(String, i64)>| -> BTreeMap<String, Vec<String>> {
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (role, champion) in rows {
            let id = ChampionId(u32::try_from(champion).unwrap());
            out.entry(role).or_default().push(names[&id].clone());
        }
        for list in out.values_mut() {
            list.sort_by_key(|name| name.to_lowercase());
        }
        out
    };
    let exclusions = list_pool_exclusions(db)
        .await
        .unwrap()
        .into_iter()
        .map(|row| (row.role, row.champion_id))
        .collect();
    let passes = list_pool_swipes(db)
        .await
        .unwrap()
        .into_iter()
        .filter(|row| row.data_version_ms == version_ms)
        .map(|row| (row.role, row.champion_id))
        .collect();
    let meta_lane = list_settings(db)
        .await
        .unwrap()
        .and_then(|row| row.meta_role)
        .unwrap_or_else(|| "top".to_owned());
    json!({
        "pools": user,
        "by_role": by_role,
        "active": pools.default_pool().map(|pool| pool.name.as_str()),
        "exclusions": by_name(exclusions),
        "passes": by_name(passes),
        "meta_lane": meta_lane,
    })
}

/// Le panneau d'un cas `aside`, sur des pools système que l'entrée donne (le Rust les déduit des matchups,
/// ici toute la base) : posés à la main à la place de ceux de la base.
async fn aside_of(db: &Db, input: &Value, champions: &Champions) -> MetaAside {
    let lane = lane_of(input["poste"].as_str().unwrap());
    let mut inputs = read_inputs(db, lane).await.unwrap();
    let system = input["system"].as_object().unwrap();
    if !system.is_empty() {
        let names = names_of(db).await;
        let id_of = |name: &str| *names.iter().find(|(_, known)| *known == name).unwrap().0;
        let mut pools: Vec<Pool> = inputs
            .pools
            .all()
            .iter()
            .filter(|pool| !pool.system)
            .cloned()
            .collect();
        for (lane, list) in system {
            pools.push(Pool {
                id: None,
                name: format!("All {} Champions", label_of(lane)),
                description: String::new(),
                role: lane.parse().ok(),
                champions: list
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|name| id_of(name.as_str().unwrap()))
                    .collect(),
                system: true,
            });
        }
        inputs.pools = Pools::new(pools, BTreeMap::new(), None);
    }
    let notice = input["notice"].as_str().map(str::to_owned);
    let size = size_of(input["taille"].as_str().unwrap());
    let mode = Mode::parse(input["mode"].as_str().unwrap());
    inputs.aside(champions, lane, notice, size, mode, &GenCache::default())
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
async fn la_page_et_le_panneau_sont_ceux_du_client_python() {
    let all = cases("client_meta");
    let mut gaps = Vec::new();
    for case in &all {
        let input = &case.input;
        let db = seeded(input).await;
        let champions = Champions::new(
            list_champions(&db)
                .await
                .unwrap()
                .into_iter()
                .map(|row: ChampionRow| (row.id, row.slug, row.name)),
        );
        let cache = Arc::new(GenCache::default());
        let env = Env {
            db: &db,
            champions: &champions,
            cache: &cache,
        };
        let str_of = |key: &str| input[key].as_str().unwrap();
        let ask = Ask {
            poste: str_of("poste"),
            taille: str_of("taille"),
            mode: str_of("mode"),
        };
        let mut reload = false;
        let output = match str_of("op") {
            "view" => json!({"view": meta_screen(env, input["poste"].as_str()).await.unwrap()}),
            "aside" => json!({"aside": aside_of(&db, input, &champions).await}),
            "generate" => json!({"aside": meta_generate_panel(env, ask).await.unwrap()}),
            "create" => json!({"aside": meta_create_panel(env, ask, NOW_MS).await.unwrap()}),
            "exclude" => {
                let (champion, remove) = (str_of("champion"), str_of("retirer"));
                json!({"aside": meta_exclude_panel(env, ask, champion, remove).await.unwrap()})
            }
            "take" => {
                let (entrant, sortant) = (str_of("entrant"), str_of("sortant"));
                let taken = meta_take_panel(env, ask.poste, entrant, sortant)
                    .await
                    .unwrap();
                reload = taken.reload;
                json!({"aside": taken.aside})
            }
            "pass" => {
                json!({"aside": meta_pass_panel(env, ask.poste, str_of("entrant")).await.unwrap()})
            }
            other => panic!("opération inconnue : {other}"),
        };
        let scrapes = input["scrapes"].as_array().unwrap();
        let version = scrapes[0].as_i64().unwrap();
        let mut actual = output;
        actual["reload"] = json!(reload);
        actual["after"] = after(&db, version).await;
        compare(case, &actual, &mut gaps);
    }
    assert!(all.len() >= 18, "les cas de la sonde : {}", all.len());
    assert!(
        gaps.is_empty(),
        "{} écart(s) de parité :\n{}",
        gaps.len(),
        gaps.join("\n")
    );
}

/// Les états que la sonde doit couvrir.
#[test]
fn la_sonde_couvre_les_etats_limites() {
    let all = cases("client_meta");
    let by_label = |label: &str| {
        all.iter()
            .find(|case| case.input["label"] == label)
            .unwrap_or_else(|| panic!("cas {label}"))
    };
    let aside = |label: &str| {
        let output = &by_label(label).output;
        output
            .get("aside")
            .unwrap_or(&output["view"]["aside"])
            .clone()
    };
    for label in ["génération", "génération deux scrapes"] {
        assert!(aside(label)["generated"].is_object(), "{label}");
    }
    assert_eq!(
        aside("génération deux scrapes")["generated"]["per_scrape"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(by_label("prendre pool par défaut").output["reload"], true);
    assert_eq!(by_label("prendre").output["reload"], false);
    assert!(aside("page top")["card"].is_object());
    assert!(
        by_label("page top").output["view"]["histogram"]
            .as_array()
            .unwrap()
            .len()
            > 3
    );
}
