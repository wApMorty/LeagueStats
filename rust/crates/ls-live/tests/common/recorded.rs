//! Un enregistrement joué dans la boucle : `tests/replay.rs` en compare les décisions à celles du Python,
//! `tests/edge.rs` y ajoute des pannes.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use ls_db::Db;
use ls_db::repo::games::{list_accounts, list_games};
use ls_db::repo::pools::{
    PoolChampionRow, PoolRow, RolePoolRow, insert_pool_champions, insert_pools, insert_role_pools,
};
use ls_db::repo::predictions::{list_prediction_picks, list_predictions};
use ls_db::repo::ranks::list_rank_snapshots;
use ls_db::repo::reference::list_champions;
use ls_db::repo::settings::{SettingsRow, insert_settings};
use ls_domain::Role;
use ls_domain::champion_name::normalize_for_onetricks;
use ls_domain::config::lcu::TICK_LOG_FILENAME;
use ls_domain::onetricks::onetricks_role;
use ls_lcu::{Lcu, ReplayLcu};
use ls_live::{Clock, Journal, Monitor, PostGame, Shared, Step};
use ls_model::refresh::after_scrape;
use ls_parity::{Case, cases};
use ls_scrape::ScrapeError;
use ls_scrape::source::Source;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::{fixtures, page_html, reference_db};

/// Sonde du rejeu (`scripts/parity/live_replay.py`).
pub const PROBE: &str = "live_replay";
const TICK_MS: i64 = 1000;

/// Nom du fichier de l'enregistrement d'un cas.
pub fn file_of(case: &Case) -> &str {
    case.input["recording"].as_str().unwrap()
}

/// Le cas de l'enregistrement `file`.
pub fn case_of(file: &str) -> Case {
    let mut all = cases(PROBE).into_iter();
    all.find(|case| file_of(case) == file).unwrap()
}

/// Les pages `OneTricks` de l'enregistrement, rendues comme le site les sert.
pub struct Pages {
    lcu: Arc<ReplayLcu>,
    /// Nom du référentiel par nom normalisé pour `OneTricks`.
    names: BTreeMap<String, String>,
}

impl Source for Pages {
    async fn ddragon(&self) -> Result<String, ScrapeError> {
        Err(super::absent())
    }

    async fn build_page(&self, _: &str, _: Option<Role>, _: &str) -> Result<String, ScrapeError> {
        Err(super::absent())
    }

    async fn team(&self, _: &str, _: Role, _: &str) -> Result<String, ScrapeError> {
        Err(super::absent())
    }

    async fn onetricks_page(
        &self,
        champion: &str,
        role: Option<&str>,
        matchup: Option<&str>,
    ) -> Result<String, ScrapeError> {
        let name = |normalized: &str| self.names.get(normalized).map(String::as_str);
        let lane = Role::ALL
            .into_iter()
            .find(|lane| Some(onetricks_role(*lane)) == role)
            .map_or("", Role::as_str);
        let champion = name(champion).ok_or_else(super::absent)?;
        self.lcu
            .onetricks_page(champion, lane, matchup.and_then(name))
            .map(page_html)
            .ok_or_else(super::absent)
    }
}

/// Réglages et pools du cas.
async fn install_user(db: &Db, pools: &Value) {
    let mut tx = db.begin().await.unwrap();
    let settings = SettingsRow {
        id: 1,
        auto_hover: Some(true),
        auto_accept_queue: Some(true),
        auto_ban_hover: Some(false),
        active_pool_id: None,
        motion: None,
        active_strategy: None,
        meta_role: None,
        scrape_tier: None,
    };
    insert_settings(&mut tx, &settings).await.unwrap();
    for (pool, id) in pools.as_array().unwrap().iter().zip(50..) {
        let role = pool["role"].as_str().unwrap().to_owned();
        let row = PoolRow {
            id,
            name: pool["name"].as_str().unwrap().to_owned(),
            role: Some(role.clone()),
            description: None,
        };
        insert_pools(&mut tx, &[row]).await.unwrap();
        let champions: Vec<PoolChampionRow> = pool["champions"]
            .as_array()
            .unwrap()
            .iter()
            .zip(0..)
            .map(|(champion, position)| PoolChampionRow {
                pool_id: id,
                position,
                champion_id: champion.as_i64().unwrap(),
            })
            .collect();
        insert_pool_champions(&mut tx, &champions).await.unwrap();
        insert_role_pools(&mut tx, &[RolePoolRow { role, pool_id: id }])
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}

/// La boucle branchée sur un enregistrement : base du référentiel, réglages et pools du cas, client `L`
/// (l'enregistrement, ou une enveloppe qui tombe en panne), horloge à l'heure de l'enregistrement.
pub struct Recorded<L> {
    pub replay: Arc<ReplayLcu>,
    pub lcu: Arc<L>,
    pub pages: Arc<Pages>,
    pub shared: Arc<Shared>,
    logs: TempDir,
}

impl<L: Lcu + 'static> Recorded<L> {
    pub async fn new(case: &Case, wrap: impl FnOnce(Arc<ReplayLcu>) -> Arc<L>) -> Self {
        let path = fixtures().join("parity/lcu").join(file_of(case));
        let replay = Arc::new(ReplayLcu::load(&path).unwrap());
        let db = reference_db().await;
        // K de shrink et valeurs dérivées : recalculés après un scrape, jamais importés de la base
        // Python.
        after_scrape(&db, None).await;
        install_user(&db, &case.input["pools"]).await;
        let champions = list_champions(&db).await.unwrap();
        let names = champions
            .into_iter()
            .map(|c| (normalize_for_onetricks(&c.name), c.name))
            .collect();
        Self {
            lcu: wrap(Arc::clone(&replay)),
            pages: Arc::new(Pages {
                lcu: Arc::clone(&replay),
                names,
            }),
            shared: Shared::new(db, None, Clock::manual(replay.start_ms())),
            replay,
            logs: tempfile::tempdir().unwrap(),
        }
    }

    pub fn monitor(&self) -> Monitor<L, Pages> {
        Monitor::new(
            Arc::clone(&self.shared),
            Arc::clone(&self.lcu),
            Arc::clone(&self.pages),
            Some(Journal::new(self.logs.path())),
        )
    }

    /// Place l'enregistrement et l'horloge à l'instant `t` (ms).
    pub fn seek(&self, t: i64) {
        self.shared.clock.advance(t - self.replay.now());
        self.replay.set_now(t);
    }

    /// Joue l'enregistrement jusqu'à `end` (ms), un tour par seconde, et rend les décisions horodatées
    /// (`t`). Ni collecte, ni éclaireur, ni partie en cours. `before` est appelé avant chaque tour.
    pub async fn decisions(&self, end: i64, mut before: impl FnMut(i64, &L)) -> Vec<Value> {
        let mut monitor = self.monitor();
        let mut post_game = PostGame::new(
            Arc::clone(&self.shared),
            Arc::clone(&self.lcu),
            Arc::clone(&self.pages),
        );
        let (mut decisions, mut known) = (Vec::new(), Vec::new());
        let (mut seen_lines, mut seen_writes) = (0, 0);
        for t in (0..=end).step_by(usize::try_from(TICK_MS).unwrap()) {
            self.seek(t);
            before(t, &self.lcu);
            monitor.tick().await;
            post_game.step().await;

            let lines = journal_lines(self.logs.path());
            let writes = self.replay.writes();
            let mut fresh: Vec<Value> = lines[seen_lines..].to_vec();
            fresh.extend(writes[seen_writes..].iter().map(|write| {
                json!({
                    "what": "write",
                    "method": write.method.as_str(),
                    "path": write.path,
                    "body": write.body.clone().map(mask_uid),
                })
            }));
            (seen_lines, seen_writes) = (lines.len(), writes.len());
            let rows = stored(&self.shared.db).await;
            let mut rest = known;
            for row in &rows {
                match rest.iter().position(|old| old == row) {
                    Some(index) => drop(rest.swap_remove(index)),
                    None => fresh.push(row.clone()),
                }
            }
            known = rows;
            for mut decision in fresh {
                decision["t"] = json!(t);
                decisions.push(decision);
            }
        }
        decisions
    }
}

/// Le corps d'une écriture, `uid` des sets d'objets du coach masqué (tiré au hasard).
fn mask_uid(mut body: Value) -> Value {
    for set in body
        .get_mut("itemSets")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if set["title"].as_str().is_some_and(|t| t.starts_with("LS ")) {
            set["uid"] = json!("*");
        }
    }
    body
}

/// Tout ce que la boucle a rangé en base : prédictions, issues, captures, photos de rang.
async fn stored(db: &Db) -> Vec<Value> {
    let accounts: BTreeMap<i64, String> = list_accounts(db)
        .await
        .unwrap()
        .into_iter()
        .map(|account| (account.id, account.puuid))
        .collect();
    let account = |id: Option<i64>| id.and_then(|id| accounts.get(&id).cloned());
    let picks = list_prediction_picks(db).await.unwrap();
    let predictions = list_predictions(db).await.unwrap();
    let mut found = Vec::new();
    for row in &predictions {
        let side = |side: &'static str| {
            picks
                .iter()
                .filter(move |p| p.prediction_id == row.id && p.side == side)
        };
        let allies: Vec<Value> = side("ally")
            .map(|p| json!([p.champion_id, p.role]))
            .collect();
        let enemies: Vec<i64> = side("enemy").map(|p| p.champion_id).collect();
        found.push(json!({
            "what": "prediction",
            "created_s": row.created_ms.div_euclid(1000),
            "allies": allies,
            "enemies": enemies,
            "probability": row.probability,
            "model_version": row.model_version,
            "strategy": row.strategy,
            "account": account(row.account_id),
            "recommended": row.recommended_champion_id,
            "picked": row.picked_champion_id,
            "adherence_gap_pts": row.adherence_gap_pts,
        }));
    }
    for row in &predictions {
        if let Some(win) = row.outcome {
            found.push(json!({
                "what": "outcome", "prediction": row.id, "win": win, "game_id": row.game_id,
            }));
        }
    }
    for row in list_games(db).await.unwrap() {
        let raw = db.raw_game(row.id).await.unwrap().unwrap();
        found.push(json!({
            "what": "capture",
            "game_id": row.id,
            "queue_id": row.queue_id,
            "created_s": row.created_ms.div_euclid(1000),
            "duration_s": row.duration_s,
            "participant_id": row.participant_id,
            "account": account(Some(row.account_id)),
            "timeline": raw.timeline.is_some(),
            "eog": raw.eog.is_some(),
        }));
    }
    for row in list_rank_snapshots(db).await.unwrap() {
        found.push(json!({
            "what": "rank",
            "queue": row.queue,
            "tier": row.tier,
            "division": row.division,
            "lp": row.lp,
            "wins": row.wins,
            "losses": row.losses,
            "lp_delta": row.lp_delta,
            "game_id": row.game_id,
            "account": account(Some(row.account_id)),
        }));
    }
    found
}

/// Lignes « draft vue » du journal des tours, sans leur date. Les tours lents sont des durées réelles.
fn journal_lines(dir: &Path) -> Vec<Value> {
    std::fs::read_to_string(dir.join(TICK_LOG_FILENAME))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.get("AAAA-MM-JJ HH:MM:SS ".len()..))
        .filter(|line| line.starts_with("draft vue"))
        .map(|line| json!({"what": "journal", "line": line}))
        .collect()
}
