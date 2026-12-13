//! Écran Pool (`pools_view` de `src/client/pools.py`, `tree_view` et `pool_lane` de `pool_tree.py`) : la
//! liste des pools, le pool ouvert et sa grille, le pool résolu de chaque poste, puis l'arbre de décision
//! du pool, chargé après l'écran.
//!
//! Les pools viennent de [`ls_draft::pool::load_pools`] : ceux de l'utilisateur sont en base, les pools
//! système « All <poste> Champions » se déduisent des matchups. Les noms des champions sont ceux de la
//! base (`champion_names`), pas ceux de Data Dragon.

use std::collections::{HashMap, HashSet};

use ls_db::repo::reference::list_champions;
use ls_db::{Db, DbError};
use ls_domain::config::analysis::POOL_SWIPE_MIN_POPULARITY;
use ls_domain::config::client::POOL_ROLE_LABELS;
use ls_domain::view::{
    PoolChampion, PoolDetail, PoolItem, PoolRole, PoolTreeView, PoolView, Portrait, TreeBlind,
    TreePayload, TreeRow,
};
use ls_domain::{ChampionId, Role};
use ls_draft::pool::{Pool, PoolSource, Pools};
use ls_model::exposure::{exposure_tree, lane_popularity};
use ls_model::game_eval::GameEvaluator;
use ls_model::matrix::MatchupMatrix;
use ls_model::pool::tree::PoolTree;
use ls_model::pool::value::dominant_lane;

use super::Champions;
use super::text::{fr, signed};

/// Un champion de la base : son identifiant et son nom.
pub type Names = Vec<(ChampionId, String)>;

/// Pourquoi l'arbre manque : le pool n'a aucun poste (`pool_tree_fragment`).
const NO_LANE: &str = "Aucun poste pour ce pool";
/// Pourquoi l'arbre manque : le pool n'a aucun champion.
const EMPTY_POOL: &str = "Pool vide";
/// Pourquoi l'arbre manque : la base n'a pas pu être lue (`DB_UNAVAILABLE` de `pool_swipe.py`).
const DB_UNAVAILABLE: &str = "Base de données indisponible";

/// Pliage de casse pour trier les noms (`str.casefold`).
fn casefold(text: &str) -> String {
    text.to_lowercase().replace('ß', "ss")
}

/// Les champions de la base, par nom (`champion_names`).
///
/// # Errors
///
/// Erreur de lecture de la base.
pub async fn read_names(db: &Db) -> Result<Names, DbError> {
    Ok(list_champions(db)
        .await?
        .into_iter()
        .filter_map(|row| Some((ChampionId(u32::try_from(row.id).ok()?), row.name)))
        .collect())
}

/// Le nom d'un champion de pool ; « Champion 123 » si la base ne le connaît plus : il reste visible, donc
/// retirable.
pub(crate) fn label(names: &HashMap<ChampionId, &str>, champion: ChampionId) -> String {
    names.get(&champion).map_or_else(
        || format!("Champion {}", champion.0),
        |&name| name.to_owned(),
    )
}

/// Les noms des champions par identifiant.
pub(crate) fn by_id(names: &Names) -> HashMap<ChampionId, &str> {
    names
        .iter()
        .map(|(id, name)| (*id, name.as_str()))
        .collect()
}

/// L'origine du pool d'un poste, telle que l'écran la nomme.
fn source_name(source: PoolSource) -> &'static str {
    match source {
        PoolSource::Lane => "poste",
        PoolSource::Default => "défaut",
        PoolSource::System => "système",
    }
}

/// Les cinq postes dans l'ordre de l'écran, avec leur libellé.
fn lanes() -> impl Iterator<Item = (Role, &'static str, &'static str)> {
    POOL_ROLE_LABELS
        .iter()
        .filter_map(|&(lane, label)| Some((lane.parse::<Role>().ok()?, lane, label)))
}

/// Le pool de ce nom.
#[must_use]
pub fn find<'a>(pools: &'a Pools, name: &str) -> Option<&'a Pool> {
    pools.all().iter().find(|pool| pool.name == name)
}

/// L'écran : le pool `selected` (à défaut le pool par défaut, à défaut le premier de la liste) et ce
/// qu'il faut pour le dessiner (`pools_view`).
#[must_use]
pub fn pool_view(
    pools: &Pools,
    names: &Names,
    selected: Option<&str>,
    notice: Option<String>,
) -> PoolView {
    let active = pools.default_pool().map(|pool| pool.name.clone());
    let roles: Vec<PoolRole> = lanes()
        .map(|(role, lane, label)| {
            let (pool, source) = pools.resolve_pool_for_lane(Some(role));
            PoolRole {
                lane: lane.to_owned(),
                label: label.to_owned(),
                pool: pool.map(|pool| pool.name.clone()),
                source: source_name(source).to_owned(),
            }
        })
        .collect();
    let mut ordered: Vec<&Pool> = pools.all().iter().collect();
    ordered.sort_by_cached_key(|pool| (pool.system, casefold(&pool.name)));
    let open = selected
        .and_then(|name| find(pools, name))
        .or_else(|| active.as_deref().and_then(|name| find(pools, name)))
        .or_else(|| ordered.first().copied());
    let labels = by_id(names);
    let detail = open.map(|pool| {
        let members: HashSet<String> = pool
            .champions
            .iter()
            .map(|&champion| label(&labels, champion))
            .collect();
        // Un champion du pool absent de la base reste visible, donc retirable.
        let mut universe: Vec<String> = names
            .iter()
            .map(|(_, name)| name.clone())
            .chain(members.iter().cloned())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        universe.sort_by_cached_key(|name| (casefold(name), name.clone()));
        PoolDetail {
            name: pool.name.clone(),
            description: pool.description.clone(),
            editable: !pool.system,
            active: active.as_deref() == Some(pool.name.as_str()),
            size: members.len(),
            champions: universe
                .into_iter()
                .map(|name| PoolChampion {
                    on: members.contains(&name),
                    name,
                })
                .collect(),
            roles_on: roles
                .iter()
                .filter(|role| {
                    role.pool.as_deref() == Some(pool.name.as_str()) && role.source == "poste"
                })
                .map(|role| role.lane.clone())
                .collect(),
        }
    });
    let pools_list = ordered
        .iter()
        .map(|pool| PoolItem {
            name: pool.name.clone(),
            size: pool.champions.len(),
            system: pool.system,
            active: active.as_deref() == Some(pool.name.as_str()),
            open: open.is_some_and(|open| open.name == pool.name),
            roles: lanes()
                .filter(|(role, _, _)| {
                    pools
                        .designated(*role)
                        .is_some_and(|designated| designated.name == pool.name)
                })
                .map(|(_, _, label)| label.to_owned())
                .collect(),
        })
        .collect();
    PoolView {
        notice,
        active,
        roles,
        selected: detail,
        pools: pools_list,
    }
}

/// Le poste de l'arbre d'un pool : son rôle, sinon le premier poste où il est désigné (`pool_lane`).
/// Le poste dominant de ses champions vient après, une fois la matrice lue.
fn declared_lane(pools: &Pools, pool: &Pool) -> Option<Role> {
    pool.role.or_else(|| {
        lanes()
            .map(|(role, _, _)| role)
            .find(|&role| pools.designated(role).is_some_and(|p| p.name == pool.name))
    })
}

/// Un champion et son portrait, par son nom (`portrait`).
fn portrait(matrix: &MatchupMatrix, champions: &Champions, champion: ChampionId) -> Portrait {
    let name = matrix.name(champion).unwrap_or_default().to_owned();
    let img = champions.by_name(&name).map(|(_, img)| img);
    Portrait { name, img }
}

/// L'arbre prêt pour le gabarit : l'ordre de blind, puis une ligne par adversaire joué à
/// `POOL_SWIPE_MIN_POPULARITY` au moins, déjà triés par popularité (`tree_payload`).
#[must_use]
pub fn tree_payload(tree: &PoolTree, matrix: &MatchupMatrix, champions: &Champions) -> TreePayload {
    let rows = tree
        .counters
        .iter()
        .filter(|(_, popularity, table)| {
            *popularity >= POOL_SWIPE_MIN_POPULARITY && !table.is_empty()
        })
        .map(|(enemy, popularity, table)| {
            let fallback = table.get(1);
            TreeRow {
                enemy: portrait(matrix, champions, *enemy),
                popularity: format!("{} %", fr(popularity * 100.0, 1)),
                choice: portrait(matrix, champions, table[0].champion),
                value: signed(table[0].value, 2),
                fallback: fallback.map(|row| portrait(matrix, champions, row.champion)),
                fallback_value: fallback.map(|row| signed(row.value, 2)),
            }
        })
        .collect();
    let blind = tree
        .blind
        .iter()
        .map(|choice| {
            let Portrait { name, img } = portrait(matrix, champions, choice.champion);
            TreeBlind {
                name,
                img,
                value: signed(choice.value, 2),
            }
        })
        .collect();
    TreePayload { blind, rows }
}

/// Le fragment sans arbre : sa raison.
fn missing(message: &str) -> PoolTreeView {
    PoolTreeView {
        t: None,
        message: Some(message.to_owned()),
    }
}

/// L'arbre de décision du pool, sur les matrices du scrape actuel et sans maîtrise (`pool_tree_fragment`).
/// Le calcul est lourd : il tourne hors du fil des commandes. Sans poste, sans champion ou sur une base
/// illisible, le fragment l'explique à la place de l'arbre.
pub async fn tree_view(db: &Db, pools: &Pools, pool: &Pool, champions: Champions) -> PoolTreeView {
    let loaded = match MatchupMatrix::load(db).await {
        Ok(matrix) => GameEvaluator::load(db, &matrix)
            .await
            .map(|evaluator| (matrix, evaluator)),
        Err(error) => Err(error),
    };
    let loaded = loaded
        .inspect_err(|error| tracing::warn!("[ALERTE] Arbre du pool, matrices non lues : {error}"))
        .ok();
    let lane = declared_lane(pools, pool).or_else(|| {
        loaded
            .as_ref()
            .and_then(|(matrix, _)| dominant_lane(matrix, &pool.champions))
    });
    let Some(lane) = lane else {
        return missing(NO_LANE);
    };
    if pool.champions.is_empty() {
        return missing(EMPTY_POOL);
    }
    let Some((matrix, evaluator)) = loaded else {
        return missing(DB_UNAVAILABLE);
    };
    let champions_of_pool = pool.champions.clone();
    let computed = tokio::task::spawn_blocking(move || {
        let tree = exposure_tree(
            &matrix,
            &evaluator,
            lane,
            &champions_of_pool,
            &lane_popularity(&matrix),
        );
        tree_payload(&tree, &matrix, &champions)
    })
    .await;
    match computed {
        Ok(payload) => PoolTreeView {
            t: Some(payload),
            message: None,
        },
        Err(error) => {
            tracing::warn!("[ALERTE] Arbre du pool, calcul interrompu : {error}");
            missing(DB_UNAVAILABLE)
        }
    }
}
