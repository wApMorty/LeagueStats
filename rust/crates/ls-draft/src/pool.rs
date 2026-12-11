//! Pools, stratégie et préférences en lecture (`pool_manager.py`, `user_prefs.py`), lus dans la
//! base par les dépôts de `ls-db`.
//!
//! Les pools de la base sont ceux de l'utilisateur ; les pools système « All <poste> Champions »
//! se déduisent des matchups (les champions d'un poste, par nom), comme `PoolManager`.

use std::collections::{BTreeMap, BTreeSet};

use ls_db::Db;
use ls_db::repo::pools::{list_pool_champions, list_pools, list_role_pools};
use ls_db::repo::reference::{
    ChampionRoleRow, MatchupRow, list_champion_roles, list_champions, list_matchups,
};
use ls_db::repo::settings::{list_settings, list_strategies};
use ls_domain::{ChampionId, Role};
use ls_model::strategy::{Strategy, find_strategy, parse_strategies};
use serde_json::{Value, json};

use crate::error::DraftError;
use crate::roles::LaneDistributions;

/// Un pool de champions, dans l'ordre de la liste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pool {
    /// Nom unique.
    pub name: String,
    /// Poste du pool ; `None` : pool sans poste unique (« custom »).
    pub role: Option<Role>,
    /// Champions, sans doublon, dans l'ordre conservé du pool.
    pub champions: Vec<ChampionId>,
    /// Pool système (non modifiable), par opposition aux pools de l'utilisateur.
    pub system: bool,
}

/// Origine du pool qu'a choisi [`Pools::resolve_pool_for_lane`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoolSource {
    /// Le pool désigné pour le poste.
    Lane,
    /// Le pool par défaut.
    Default,
    /// Le premier pool système du poste.
    System,
}

/// Les pools connus, les pools désignés par poste et le pool par défaut.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pools {
    list: Vec<Pool>,
    designated: BTreeMap<Role, usize>,
    default: Option<usize>,
}

impl Pools {
    /// Assemble les pools ; `designated` et `default` sont des index dans `pools`.
    #[must_use]
    pub fn new(
        pools: Vec<Pool>,
        designated: BTreeMap<Role, usize>,
        default: Option<usize>,
    ) -> Self {
        Self {
            list: pools,
            designated,
            default,
        }
    }

    /// Tous les pools : système d'abord, puis ceux de l'utilisateur.
    #[must_use]
    pub fn all(&self) -> &[Pool] {
        &self.list
    }

    /// Le pool par défaut (pool actif des réglages), s'il existe.
    #[must_use]
    pub fn default_pool(&self) -> Option<&Pool> {
        self.default.and_then(|index| self.list.get(index))
    }

    /// Pool à utiliser pour un poste, avec sa source (`resolve_pool_for_lane`).
    ///
    /// Ordre : le pool désigné pour le poste ; sinon le pool par défaut s'il couvre ce poste ; sinon
    /// le premier pool système du poste. Sans poste : le pool par défaut. Renvoie `(None, Default)`
    /// si le poste est inconnu et sans pool par défaut, et `(None, System)` si aucun pool ne couvre le
    /// poste.
    #[must_use]
    pub fn resolve_pool_for_lane(&self, lane: Option<Role>) -> (Option<&Pool>, PoolSource) {
        let default = self.default_pool();
        let Some(lane) = lane else {
            return (default, PoolSource::Default);
        };
        if let Some(pool) = self.designated.get(&lane).and_then(|&i| self.list.get(i)) {
            return (Some(pool), PoolSource::Lane);
        }
        if let Some(pool) = default.filter(|pool| pool.role == Some(lane)) {
            return (Some(pool), PoolSource::Default);
        }
        match self
            .list
            .iter()
            .find(|pool| pool.system && pool.role == Some(lane))
        {
            Some(pool) => (Some(pool), PoolSource::System),
            None => (None, PoolSource::System),
        }
    }
}

/// Préférences du Live Coach (`UserPrefs`) et stratégie active.
#[derive(Debug, Clone, PartialEq)]
pub struct Prefs {
    /// Survol automatique du champion conseillé.
    pub auto_hover: bool,
    /// Acceptation automatique de la file.
    pub auto_accept_queue: bool,
    /// Survol automatique du ban conseillé.
    pub auto_ban_hover: bool,
    /// Stratégie active : la stratégie nommée dans les réglages, sinon celle par défaut.
    pub strategy: Strategy,
}

/// Libellé d'un poste dans le nom des pools système (`_ROLE_LABELS`).
fn label(role: Role) -> &'static str {
    match role {
        Role::Top => "Top",
        Role::Jungle => "Jungle",
        Role::Middle => "Mid",
        Role::Bottom => "ADC",
        Role::Support => "Support",
    }
}

/// Pools système : pour chaque poste qui a des matchups, ses champions triés par nom. L'ordre des
/// postes est celui de [`Role::ALL`].
fn system_pools(champions: &[(ChampionId, String)], matchups: &[MatchupRow]) -> Vec<Pool> {
    let mut seen: BTreeMap<Role, BTreeSet<i64>> = BTreeMap::new();
    for row in matchups {
        if let Ok(role) = row.role.parse::<Role>() {
            seen.entry(role).or_default().insert(row.champion_id);
        }
    }
    let mut by_name: Vec<&(ChampionId, String)> = champions.iter().collect();
    by_name.sort_by(|a, b| a.1.cmp(&b.1));
    Role::ALL
        .into_iter()
        .filter_map(|role| {
            let ids = seen.get(&role)?;
            let champions: Vec<ChampionId> = by_name
                .iter()
                .filter(|(id, _)| ids.contains(&i64::from(id.0)))
                .map(|(id, _)| *id)
                .collect();
            Some(Pool {
                name: format!("All {} Champions", label(role)),
                role: Some(role),
                champions,
                system: true,
            })
        })
        .collect()
}

/// Lit les pools (système puis utilisateur), les pools désignés par poste et le pool par défaut
/// (pool actif des réglages).
///
/// # Errors
///
/// Erreur de lecture de la base.
pub async fn load_pools(db: &Db) -> Result<Pools, DraftError> {
    let champions: Vec<(ChampionId, String)> = list_champions(db)
        .await?
        .into_iter()
        .filter_map(|row| Some((ChampionId(u32::try_from(row.id).ok()?), row.name)))
        .collect();
    let mut pools = system_pools(&champions, &list_matchups(db).await?);

    let mut index_of = BTreeMap::new();
    let mut members: BTreeMap<i64, Vec<ChampionId>> = BTreeMap::new();
    for row in list_pool_champions(db).await? {
        if let Ok(id) = u32::try_from(row.champion_id) {
            members.entry(row.pool_id).or_default().push(ChampionId(id));
        }
    }
    for row in list_pools(db).await? {
        index_of.insert(row.id, pools.len());
        pools.push(Pool {
            name: row.name,
            role: row.role.and_then(|role| role.parse().ok()),
            champions: members.remove(&row.id).unwrap_or_default(),
            system: false,
        });
    }

    let designated = list_role_pools(db)
        .await?
        .into_iter()
        .filter_map(|row| Some((row.role.parse::<Role>().ok()?, *index_of.get(&row.pool_id)?)))
        .collect();
    let default = list_settings(db)
        .await?
        .and_then(|settings| settings.active_pool_id)
        .and_then(|id| index_of.get(&id).copied());
    Ok(Pools::new(pools, designated, default))
}

/// Lit les préférences et la stratégie active (`find_strategy` sur les stratégies de l'utilisateur).
///
/// Sans ligne de réglages : rien d'automatique et la stratégie par défaut.
///
/// # Errors
///
/// Erreur de lecture de la base.
pub async fn load_prefs(db: &Db) -> Result<Prefs, DraftError> {
    let custom: Vec<Value> = list_strategies(db)
        .await?
        .into_iter()
        .map(|s| {
            json!({
                "name": s.name, "force": s.force, "duel": s.duel, "other": s.other,
                "synergy": s.synergy, "mastery": s.mastery, "search": s.search,
            })
        })
        .collect();
    let custom = parse_strategies(&Value::Array(custom));
    let settings = list_settings(db).await?;
    let flag = |pick: fn(&ls_db::repo::settings::SettingsRow) -> Option<bool>| {
        settings.as_ref().and_then(pick).unwrap_or(false)
    };
    Ok(Prefs {
        auto_hover: flag(|s| s.auto_hover),
        auto_accept_queue: flag(|s| s.auto_accept_queue),
        auto_ban_hover: flag(|s| s.auto_ban_hover),
        strategy: find_strategy(
            settings.as_ref().and_then(|s| s.active_strategy.as_deref()),
            &custom,
        ),
    })
}

/// Parts de poste par champion (`get_all_champion_lane_distributions`) : `champion_roles`, puis,
/// pour un champion qui n'y figure pas, son volume de parties en matchups ramené à 100 %.
///
/// # Errors
///
/// Erreur de lecture de la base.
pub async fn lane_distributions(db: &Db) -> Result<LaneDistributions, DraftError> {
    Ok(distributions_from_rows(
        &list_champion_roles(db).await?,
        &list_matchups(db).await?,
    ))
}

fn distributions_from_rows(
    roles: &[ChampionRoleRow],
    matchups: &[MatchupRow],
) -> LaneDistributions {
    let mut distributions = LaneDistributions::new();
    for row in roles {
        if let (Ok(id), Ok(role)) = (u32::try_from(row.champion_id), row.role.parse::<Role>()) {
            distributions
                .entry(ChampionId(id))
                .or_default()
                .insert(role, row.share);
        }
    }
    let mut games: BTreeMap<ChampionId, BTreeMap<Role, i64>> = BTreeMap::new();
    for row in matchups {
        if let (Ok(id), Ok(role)) = (u32::try_from(row.champion_id), row.role.parse::<Role>()) {
            *games
                .entry(ChampionId(id))
                .or_default()
                .entry(role)
                .or_insert(0) += row.games;
        }
    }
    for (champion, by_role) in games {
        if distributions.contains_key(&champion) {
            continue; // `champion_roles` a des données réelles, on ne les écrase pas
        }
        let total: i64 = by_role.values().sum();
        if total != 0 {
            #[allow(clippy::cast_precision_loss)]
            let share = by_role
                .into_iter()
                .map(|(role, n)| (role, (n as f64 / total as f64) * 100.0))
                .collect();
            distributions.insert(champion, share);
        }
    }
    distributions
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_db::repo::pools::{
        PoolChampionRow, PoolRow, RolePoolRow, insert_pool_champions, insert_pools,
        insert_role_pools,
    };
    use ls_db::repo::reference::{ChampionRow, insert_champions, insert_matchups};
    use ls_db::repo::settings::{SettingsRow, insert_settings};

    use super::*;

    fn champion(id: i64, name: &str) -> ChampionRow {
        ChampionRow {
            id,
            slug: name.to_lowercase(),
            name: name.to_owned(),
            title: None,
        }
    }

    fn matchup(champion_id: i64, enemy_id: i64, role: &str, games: i64) -> MatchupRow {
        MatchupRow {
            champion_id,
            enemy_id,
            role: role.to_owned(),
            winrate: 50.0,
            delta1: 0.0,
            delta2: 0.0,
            pickrate: 1.0,
            games,
        }
    }

    fn pool_row(id: i64, name: &str, role: Option<&str>) -> PoolRow {
        PoolRow {
            id,
            name: name.to_owned(),
            role: role.map(str::to_owned),
            description: None,
        }
    }

    /// Base : Zed(3), Ahri(1), Annie(2) en mid ; Garen(4) en top ; pools « Mon top » (Garen) désigné
    /// pour le top, « Mes mids » (Zed puis Ahri, dans cet ordre) par défaut.
    async fn base() -> Db {
        let db = Db::open_in_memory().await.unwrap();
        let mut tx = db.begin().await.unwrap();
        insert_champions(
            &mut tx,
            &[
                champion(1, "Ahri"),
                champion(2, "Annie"),
                champion(3, "Zed"),
                champion(4, "Garen"),
            ],
        )
        .await
        .unwrap();
        insert_matchups(
            &mut tx,
            &[
                matchup(3, 1, "middle", 100),
                matchup(1, 3, "middle", 300),
                matchup(2, 3, "middle", 200),
                matchup(4, 3, "top", 50),
            ],
        )
        .await
        .unwrap();
        insert_pools(
            &mut tx,
            &[
                pool_row(1, "Mon top", Some("top")),
                pool_row(2, "Mes mids", Some("middle")),
                pool_row(3, "Fourre-tout", None),
            ],
        )
        .await
        .unwrap();
        let member = |pool_id, position, champion_id| PoolChampionRow {
            pool_id,
            position,
            champion_id,
        };
        insert_pool_champions(
            &mut tx,
            &[member(1, 0, 4), member(2, 0, 3), member(2, 1, 1)],
        )
        .await
        .unwrap();
        insert_role_pools(
            &mut tx,
            &[RolePoolRow {
                role: "top".to_owned(),
                pool_id: 1,
            }],
        )
        .await
        .unwrap();
        insert_settings(
            &mut tx,
            &SettingsRow {
                id: 1,
                auto_hover: Some(true),
                auto_accept_queue: None,
                auto_ban_hover: Some(false),
                active_pool_id: Some(2),
                motion: None,
                active_strategy: None,
                meta_role: None,
                scrape_tier: None,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        db
    }

    fn names(pool: Option<&Pool>) -> Vec<u32> {
        pool.unwrap().champions.iter().map(|c| c.0).collect()
    }

    #[tokio::test]
    async fn pool_d_un_poste_puis_repli() {
        let pools = load_pools(&base().await).await.unwrap();

        // Désigné : l'ordre du pool est conservé.
        let (pool, source) = pools.resolve_pool_for_lane(Some(Role::Top));
        assert_eq!((names(pool), source), (vec![4], PoolSource::Lane));

        // Pas de pool désigné au mid : le pool par défaut le couvre, dans son ordre (Zed, Ahri).
        let (pool, source) = pools.resolve_pool_for_lane(Some(Role::Middle));
        assert_eq!((names(pool), source), (vec![3, 1], PoolSource::Default));

        // Poste inconnu : le pool par défaut.
        let (pool, source) = pools.resolve_pool_for_lane(None);
        assert_eq!((names(pool), source), (vec![3, 1], PoolSource::Default));

        // Aucun pool désigné ni par défaut au top : pas de pool système sans matchups au support.
        let (pool, source) = pools.resolve_pool_for_lane(Some(Role::Support));
        assert_eq!((pool, source), (None, PoolSource::System));
    }

    #[tokio::test]
    async fn pool_systeme_trie_par_nom_quand_rien_d_autre() {
        let mut pools = load_pools(&base().await).await.unwrap();
        pools.designated.clear();
        pools.default = None;
        let (pool, source) = pools.resolve_pool_for_lane(Some(Role::Middle));
        // Ahri, Annie, Zed par nom, pas par identifiant ni par parties.
        assert_eq!((names(pool), source), (vec![1, 2, 3], PoolSource::System));
        assert_eq!(pool.unwrap().name, "All Mid Champions");
        assert_eq!(
            pools.resolve_pool_for_lane(None),
            (None, PoolSource::Default)
        );
    }

    #[tokio::test]
    async fn preferences_et_strategie_par_defaut() {
        let prefs = load_prefs(&base().await).await.unwrap();
        assert!(prefs.auto_hover && !prefs.auto_accept_queue && !prefs.auto_ban_hover);
        assert_eq!(prefs.strategy.name, "Arbre");
        let vide = load_prefs(&Db::open_in_memory().await.unwrap())
            .await
            .unwrap();
        assert!(!vide.auto_hover);
    }

    #[tokio::test]
    async fn distributions_avec_repli_sur_les_parties() {
        let db = base().await;
        let mut tx = db.begin().await.unwrap();
        ls_db::repo::reference::insert_champion_roles(
            &mut tx,
            &[ChampionRoleRow {
                champion_id: 3,
                role: "middle".to_owned(),
                share: 80.0,
            }],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let d = lane_distributions(&db).await.unwrap();
        // Zed a des données réelles : ses matchups ne comptent pas.
        assert_eq!(d[&ChampionId(3)], BTreeMap::from([(Role::Middle, 80.0)]));
        // Ahri n'en a pas : 100 % de ses parties sont au mid.
        assert_eq!(d[&ChampionId(1)], BTreeMap::from([(Role::Middle, 100.0)]));
    }
}
