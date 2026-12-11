//! Parité du conseil de ban (SPEC-65 §4.4, tâche 344) : sonde `draft_bans`, écrite par
//! `scripts/parity/dump.py`. Chaque cas est un état de draft et un pool : le poste du ban, les trois
//! premiers bans et `advice` (conseils et gains), comparés à `BanAdvisor`. Le cache `pool_bans` passe
//! par la base : écrit par `replace_pool_bans`, relu par `load_cached`.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};
use ls_db::repo::pool_bans::{PoolBanRow, replace_pool_bans};
use ls_db::repo::pools::{PoolRow, insert_pools};
use ls_domain::{ChampionId, Role};
use ls_draft::bans::{BanRequest, advice, ban_lane, load_cached, recommendations};
use ls_draft::state::DraftState;
use ls_model::MatchupMatrix;
use ls_model::bans::Threat;
use ls_model::game_eval::GameEvaluator;
use ls_parity::{cases, check_output};
use serde_json::{Value, json};

/// Pool de la base de test où les cas écrivent leur cache.
const POOL_ID: i64 = 1;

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

/// Base en mémoire avec le référentiel de `parity.db` et un pool pour le cache.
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
    let mut tx = dst.begin().await.unwrap();
    let pool = PoolRow {
        id: POOL_ID,
        name: "cache".to_owned(),
        role: None,
        description: None,
    };
    insert_pools(&mut tx, &[pool]).await.unwrap();
    tx.commit().await.unwrap();
    dst
}

fn id(value: &Value) -> ChampionId {
    ChampionId(u32::try_from(value.as_u64().unwrap()).unwrap())
}

fn ids(value: &Value) -> Vec<ChampionId> {
    value.as_array().unwrap().iter().map(id).collect()
}

fn role(value: &Value) -> Option<Role> {
    value.as_str().map(|r| r.parse().unwrap())
}

/// Une ligne de la sonde `[ennemi, menace, valeur, réponse, matchups]`.
fn threat(row: &Value) -> Threat {
    Threat {
        enemy: id(&row[0]),
        threat: row[1].as_f64().unwrap(),
        best_response_value: row[2].as_f64().unwrap(),
        best_response_champion: id(&row[3]),
        matchups_count: usize::try_from(row[4].as_u64().unwrap()).unwrap(),
    }
}

fn threat_json(t: &Threat) -> Value {
    json!([
        t.enemy.0,
        t.threat,
        t.best_response_value,
        t.best_response_champion.0,
        t.matchups_count
    ])
}

/// `DraftState` de l'entrée : picks, bans, postes assignés et cellule locale.
fn state(spec: &Value) -> DraftState {
    DraftState {
        ally_picks: ids(&spec["ally_picks"]),
        enemy_picks: ids(&spec["enemy_picks"]),
        ally_bans: ids(&spec["ally_bans"]),
        enemy_bans: ids(&spec["enemy_bans"]),
        ally_positions: spec["ally_positions"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(cell, lane)| (cell.parse().unwrap(), role(lane).unwrap()))
            .collect::<BTreeMap<_, _>>(),
        local_player_cell_id: spec["local_cell"].as_i64(),
        ..DraftState::default()
    }
}

#[tokio::test]
async fn draft_bans() {
    let db = imported().await;
    let matrix = MatchupMatrix::load(&db).await.unwrap();
    let all = cases("draft_bans");
    assert!(!all.is_empty(), "aucun cas dans cases/draft_bans");
    let mut ecarts = Vec::new();
    for case in &all {
        let input = &case.input;
        let game = GameEvaluator::new(
            &matrix,
            input["k_matchup"].as_f64().unwrap(),
            input["k_synergy"].as_f64().unwrap(),
        );
        // Le cache fait l'aller-retour par la base : `replace_pool_bans` puis `load_cached`.
        let rows: Vec<PoolBanRow> = input["cached"]
            .as_array()
            .unwrap()
            .iter()
            .zip(1_i64..)
            .map(|(row, rank)| {
                let t = threat(row);
                PoolBanRow {
                    rank,
                    champion_id: i64::from(t.enemy.0),
                    score: t.threat,
                    best_response_champion: i64::from(t.best_response_champion.0),
                    best_response_value: t.best_response_value,
                    matchups_count: i64::try_from(t.matchups_count).unwrap(),
                }
            })
            .collect();
        replace_pool_bans(&db, POOL_ID, &rows, 0).await.unwrap();
        let cached = load_cached(&db, POOL_ID).await.unwrap();
        assert_eq!(cached.len(), rows.len());

        let pool = ids(&input["pool"]);
        let request = BanRequest {
            pool: &pool,
            pool_lane: role(&input["pool_lane"]),
            declared_lane: role(&input["declared_lane"]),
            cached: input["has_pool_name"]
                .as_bool()
                .unwrap()
                .then_some(cached.as_slice()),
        };
        let state = state(&input["state"]);
        let limit = usize::try_from(input["limit"].as_u64().unwrap()).unwrap();
        let shown = recommendations(&matrix, &game, &request, Some(&state), 3);
        let (conseils, gains) = advice(&matrix, &game, &request, &state, limit);
        let actual = json!({
            "ban_lane": ban_lane(&matrix, &request, Some(&state)).map(Role::as_str),
            "recommendations": shown.iter().map(threat_json).collect::<Vec<_>>(),
            "advice": conseils.iter().map(|a| json!([
                a.champion.0, a.gain, a.best_response.0, a.best_response_value, a.matchups,
            ])).collect::<Vec<_>>(),
            "gains": gains.iter().map(|(c, g)| (c.0.to_string(), json!(g)))
                .collect::<serde_json::Map<_, _>>(),
        });
        if let Err(e) = check_output(case, &actual) {
            ecarts.push(format!("{}: {e}", case.file.display()));
        }
    }
    assert!(
        ecarts.is_empty(),
        "{} écart(s) de parité (draft_bans) :\n{}",
        ecarts.len(),
        ecarts.join("\n")
    );
}
