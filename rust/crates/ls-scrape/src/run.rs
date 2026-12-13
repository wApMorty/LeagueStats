//! Orchestrateur du scrape (SPEC-63 §4.5) : `DDragon`, postes, matchups et synergies en mémoire,
//! complétude, puis une seule transaction ; une ligne `scrape_runs` dans tous les cas.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures::{StreamExt, TryStreamExt, stream};
use ls_db::Db;
use ls_db::repo::reference::{
    ChampionRoleRow, ChampionRow, MatchupRow, SynergyRow, replace_scraped,
};
use ls_db::repo::scrape_archives::archive_current;
use ls_db::repo::scrape_runs::{ScrapeRunRow, insert_scrape_run};
use ls_domain::champion_name::normalize_for_url;
use ls_domain::config::{LOLALYTICS_WINDOW, SCRAPE_CONCURRENCY};
use ls_domain::{ChampionId, Role};
use serde_json::{Map, Value, json};

use crate::ddragon::parse_ddragon;
use crate::error::ScrapeError;
use crate::qwik::{Stat, parse_build_page};
use crate::rules::{Thresholds, grade_completeness, matchups_for, select_lanes, synergies_for};
use crate::source::Source;
use crate::team::parse_team;

/// Progression du scrape, pour la console (`ls-update`) et l'écran Données (phase 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrapeEvent {
    /// Début d'une étape (`ddragon`, `postes`, `pages`, `écriture`).
    Step(&'static str),
    /// Nombre de couples (champion, poste) à lire, connu après la découverte des postes.
    Plan {
        /// Couples (champion, poste) retenus.
        pages: usize,
        /// Les mêmes par poste, dans l'ordre de `Role::ALL`.
        lanes: [usize; 5],
    },
    /// Un couple (champion, poste) part en lecture.
    Start {
        /// Champion scrapé.
        champion: ChampionId,
        /// Poste scrapé.
        lane: Role,
    },
    /// Un couple (champion, poste) lu : page de build et équipes.
    Page {
        /// Champion scrapé.
        champion: ChampionId,
        /// Poste scrapé.
        lane: Role,
        /// Les deux requêtes ont réussi et ont été décodées.
        ok: bool,
    },
}

/// Résultat de la découverte des postes d'un champion (GET sans `lane`).
struct Discovery {
    champion: ChampionId,
    slug: String,
    /// `None` : page en échec ou indécodable.
    shares: Option<Vec<(Role, f64)>>,
}

/// Résultat d'un couple (champion, poste).
struct LaneOutcome {
    champion: ChampionId,
    lane: Role,
    matchups: Option<Vec<Stat>>,
    synergies: Option<Vec<Stat>>,
    elapsed: Duration,
}

/// Compteurs de requêtes et de couples, par poste.
#[derive(Default)]
struct Tally {
    pages_ok: i64,
    pages_failed: i64,
    lanes: [LaneTally; 5],
}

#[derive(Default, Clone, Copy)]
struct LaneTally {
    success: i64,
    failed: i64,
    duration: Duration,
}

impl Tally {
    fn page(&mut self, ok: bool) {
        if ok {
            self.pages_ok += 1;
        } else {
            self.pages_failed += 1;
        }
    }

    /// Forme de `db_meta.last_scrape_lanes` du Python : par poste, `success`, `failed`, `total`,
    /// `duration_s` (arrondie au dixième).
    fn lanes_json(&self) -> String {
        let mut out = Map::new();
        for (role, lane) in Role::ALL.into_iter().zip(self.lanes) {
            out.insert(
                role.as_str().to_owned(),
                json!({
                    "success": lane.success,
                    "failed": lane.failed,
                    "total": lane.success + lane.failed,
                    "duration_s": (lane.duration.as_secs_f64() * 10.0).round() / 10.0,
                }),
            );
        }
        Value::Object(out).to_string()
    }
}

/// Lance un scrape complet et l'écrit dans `db` s'il est assez complet.
///
/// Rien n'est écrit au référentiel si `DDragon` échoue, si la complétude est bloquante ou si `stop`
/// est posé ; une ligne `scrape_runs` est écrite dans tous les cas et renvoyée (statut `failed`,
/// `partial` ou `ok`).
///
/// # Errors
///
/// `Stopped` si `stop` est posé avant une requête (la ligne `failed` est écrite) ; `Db` si
/// l'écriture échoue.
pub async fn run(
    db: &Db,
    source: &impl Source,
    tier: &str,
    thresholds: &Thresholds,
    progress: &(dyn Fn(ScrapeEvent) + Sync),
    stop: &AtomicBool,
) -> Result<ScrapeRunRow, ScrapeError> {
    let mut row = ScrapeRunRow {
        id: 0,
        started_ms: now_ms(),
        finished_ms: 0,
        status: "failed".to_owned(),
        window: LOLALYTICS_WINDOW.to_owned(),
        tier: tier.to_owned(),
        pages_ok: 0,
        pages_failed: 0,
        matchups: 0,
        synergies: 0,
        lanes: Tally::default().lanes_json(),
        warnings: "[]".to_owned(),
        error: None,
    };
    let outcome = scrape(db, source, tier, thresholds, progress, stop, &mut row).await;
    if let Err(err) = &outcome {
        "failed".clone_into(&mut row.status);
        row.error = Some(err.to_string());
    }
    row.finished_ms = now_ms();
    let mut tx = db.begin().await?;
    row.id = insert_scrape_run(&mut tx, &row).await?;
    tx.commit().await.map_err(ls_db::DbError::from)?;
    match outcome {
        Err(err @ (ScrapeError::Stopped | ScrapeError::Db(_))) => Err(err),
        _ => Ok(row),
    }
}

/// Corps de [`run`] : remplit `row` au fil de l'eau ; une erreur est consignée par l'appelant.
async fn scrape(
    db: &Db,
    source: &impl Source,
    tier: &str,
    t: &Thresholds,
    progress: &(dyn Fn(ScrapeEvent) + Sync),
    stop: &AtomicBool,
    row: &mut ScrapeRunRow,
) -> Result<(), ScrapeError> {
    progress(ScrapeEvent::Step("ddragon"));
    check(stop)?;
    let champions = parse_ddragon(&source.ddragon().await?)?;
    let known: HashSet<i64> = champions.iter().map(|c| c.id).collect();
    let mut tally = Tally::default();

    progress(ScrapeEvent::Step("postes"));
    let discoveries = discover(source, &champions, tier, stop).await?;

    let mut roles = Vec::new();
    let mut pairs = Vec::new();
    for discovery in &discoveries {
        tally.page(discovery.shares.is_some());
        let Some(shares) = &discovery.shares else {
            continue;
        };
        roles.extend(shares.iter().map(|&(role, share)| ChampionRoleRow {
            champion_id: i64::from(discovery.champion.0),
            role: role.as_str().to_owned(),
            share,
        }));
        for lane in select_lanes(shares, t.lane_share) {
            pairs.push((discovery.champion, discovery.slug.as_str(), lane));
        }
    }

    progress(ScrapeEvent::Step("pages"));
    let mut lanes = [0; 5];
    for (_, _, lane) in &pairs {
        lanes[role_index(*lane)] += 1;
    }
    progress(ScrapeEvent::Plan {
        pages: pairs.len(),
        lanes,
    });
    let outcomes = read_lanes(source, &pairs, tier, t, progress, stop).await?;

    let (matchups, synergies, dropped) = assemble(&outcomes, &known, &mut tally);
    row.pages_ok = tally.pages_ok;
    row.pages_failed = tally.pages_failed;
    row.lanes = tally.lanes_json();

    let ids: Vec<ChampionId> = discoveries.iter().map(|d| d.champion).collect();
    let report = grade_completeness(
        &ids,
        &count_by_champion(matchups.iter().map(|m| m.champion_id)),
        &count_by_champion(synergies.iter().map(|s| s.champion_id)),
        t,
    );
    let messages: Vec<String> = report
        .blocking
        .iter()
        .chain(&report.warnings)
        .cloned()
        .collect();
    if dropped > 0 {
        // Journal seulement : un id inconnu de `DDragon` (champion tout neuf) n'est pas un défaut
        // de complétude, et la ligne ne peut pas entrer (clé étrangère).
        tracing::warn!(
            dropped,
            "lignes écartées : adversaire ou allié absent de DDragon"
        );
    }
    row.warnings = Value::from(messages.clone()).to_string();
    if !report.blocking.is_empty() {
        tracing::error!(?report.blocking, "complétude bloquante : référentiel inchangé");
        return Ok(());
    }

    check(stop)?;
    progress(ScrapeEvent::Step("écriture"));
    let mut tx = db.begin().await?;
    archive_current(&mut tx).await?;
    replace_scraped(&mut tx, &champions, &roles, &matchups, &synergies).await?;
    tx.commit().await.map_err(ls_db::DbError::from)?;
    row.matchups = i64::try_from(matchups.len()).unwrap_or(i64::MAX);
    row.synergies = i64::try_from(synergies.len()).unwrap_or(i64::MAX);
    let status = if messages.is_empty() && tally.pages_failed == 0 {
        "ok"
    } else {
        "partial"
    };
    status.clone_into(&mut row.status);
    Ok(())
}

/// Découverte des postes : un GET sans `lane` par champion, au plus `SCRAPE_CONCURRENCY` en vol.
async fn discover(
    source: &impl Source,
    champions: &[ChampionRow],
    tier: &str,
    stop: &AtomicBool,
) -> Result<Vec<Discovery>, ScrapeError> {
    stream::iter(champions.iter().map(|champion| async move {
        let slug = normalize_for_url(&champion.slug);
        check(stop)?;
        let shares = match source.build_page(&slug, None, tier).await {
            Ok(html) => parse_build_page(&html)
                .map(|page| page.lane_shares)
                .inspect_err(|err| tracing::warn!(%slug, %err, "page sans poste indécodable"))
                .ok(),
            Err(err) => {
                tracing::warn!(%slug, %err, "page sans poste en échec");
                None
            }
        };
        Ok::<_, ScrapeError>(Discovery {
            champion: ChampionId(u32::try_from(champion.id).unwrap_or(u32::MAX)),
            slug,
            shares,
        })
    }))
    .buffer_unordered(SCRAPE_CONCURRENCY)
    .try_collect()
    .await
}

/// Lecture des couples (champion, poste) : page de build avec `lane`, puis équipes.
async fn read_lanes(
    source: &impl Source,
    pairs: &[(ChampionId, &str, Role)],
    tier: &str,
    t: &Thresholds,
    progress: &(dyn Fn(ScrapeEvent) + Sync),
    stop: &AtomicBool,
) -> Result<Vec<LaneOutcome>, ScrapeError> {
    stream::iter(pairs.iter().map(|&(champion, slug, lane)| async move {
        let started = Instant::now();
        check(stop)?;
        progress(ScrapeEvent::Start { champion, lane });
        let matchups = match source.build_page(slug, Some(lane), tier).await {
            Ok(html) => parse_build_page(&html)
                .and_then(|page| {
                    // Une page d'un autre poste (repli de Lolalytics) rangerait ses duels sous
                    // le poste demandé : elle compte comme une page en échec.
                    if page.lane == lane {
                        Ok(matchups_for(&page, t.min_pickrate))
                    } else {
                        Err(ScrapeError::Decode(format!(
                            "page du poste {} au lieu de {lane}",
                            page.lane
                        )))
                    }
                })
                .inspect_err(|err| tracing::warn!(%slug, %lane, %err, "page indécodable"))
                .ok(),
            Err(err) => {
                tracing::warn!(%slug, %lane, %err, "page en échec");
                None
            }
        };
        check(stop)?;
        let synergies = match source.team(slug, lane, tier).await {
            Ok(json) => parse_team(&json)
                .map(|team| synergies_for(&team, t.min_pickrate))
                .inspect_err(|err| tracing::warn!(%slug, %lane, %err, "équipes indécodables"))
                .ok(),
            Err(err) => {
                tracing::warn!(%slug, %lane, %err, "équipes en échec");
                None
            }
        };
        let ok = matchups.is_some() && synergies.is_some();
        progress(ScrapeEvent::Page { champion, lane, ok });
        Ok::<_, ScrapeError>(LaneOutcome {
            champion,
            lane,
            matchups,
            synergies,
            elapsed: started.elapsed(),
        })
    }))
    .buffer_unordered(SCRAPE_CONCURRENCY)
    .try_collect()
    .await
}

/// Lignes de matchups et de synergies, compteurs par poste ; écarte les ids absents de `DDragon`
/// (clé étrangère) et renvoie leur nombre.
fn assemble(
    outcomes: &[LaneOutcome],
    known: &HashSet<i64>,
    tally: &mut Tally,
) -> (Vec<MatchupRow>, Vec<SynergyRow>, usize) {
    let mut matchups = Vec::new();
    let mut synergies = Vec::new();
    let mut dropped = 0usize;
    for outcome in outcomes {
        tally.page(outcome.matchups.is_some());
        tally.page(outcome.synergies.is_some());
        let lane = &mut tally.lanes[role_index(outcome.lane)];
        if outcome.matchups.is_some() && outcome.synergies.is_some() {
            lane.success += 1;
        } else {
            lane.failed += 1;
        }
        lane.duration += outcome.elapsed;
        let champion_id = i64::from(outcome.champion.0);
        let role = outcome.lane.as_str();
        for stat in outcome.matchups.iter().flatten() {
            if known.contains(&i64::from(stat.id.0)) {
                matchups.push(matchup_row(champion_id, role, stat));
            } else {
                dropped += 1;
            }
        }
        for stat in outcome.synergies.iter().flatten() {
            if known.contains(&i64::from(stat.id.0)) {
                synergies.push(synergy_row(champion_id, role, stat));
            } else {
                dropped += 1;
            }
        }
    }
    (matchups, synergies, dropped)
}

/// Erreur `Stopped` si le drapeau d'arrêt est posé.
fn check(stop: &AtomicBool) -> Result<(), ScrapeError> {
    if stop.load(Ordering::Relaxed) {
        Err(ScrapeError::Stopped)
    } else {
        Ok(())
    }
}

fn matchup_row(champion_id: i64, role: &str, stat: &Stat) -> MatchupRow {
    MatchupRow {
        champion_id,
        enemy_id: i64::from(stat.id.0),
        role: role.to_owned(),
        winrate: stat.winrate,
        delta1: stat.delta1,
        delta2: stat.delta2,
        pickrate: stat.pickrate,
        games: stat.games,
    }
}

fn synergy_row(champion_id: i64, role: &str, stat: &Stat) -> SynergyRow {
    SynergyRow {
        champion_id,
        ally_id: i64::from(stat.id.0),
        role: role.to_owned(),
        winrate: stat.winrate,
        delta1: stat.delta1,
        delta2: stat.delta2,
        pickrate: stat.pickrate,
        games: stat.games,
    }
}

fn count_by_champion(ids: impl Iterator<Item = i64>) -> HashMap<ChampionId, usize> {
    let mut counts = HashMap::new();
    for id in ids {
        *counts
            .entry(ChampionId(u32::try_from(id).unwrap_or(u32::MAX)))
            .or_insert(0) += 1;
    }
    counts
}

/// Indice du poste dans `Role::ALL`.
fn role_index(role: Role) -> usize {
    Role::ALL.iter().position(|r| *r == role).unwrap_or(0)
}

/// Maintenant, en ms depuis l'époque Unix (UTC).
fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}
