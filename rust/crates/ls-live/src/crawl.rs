//! Collecte de parties tierces (`winprob/crawl.py`, SPEC-20 §3.1) : une file de joueurs, amorcée par
//! ceux de mes parties, dont l'historique alimente une file de parties à lire. Un pas fait au plus une
//! unité de travail. Cache recalculable (`crawl.db`), best-effort : rien ici n'interrompt la boucle.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use futures::FutureExt;
use ls_db::repo::crawl::{
    Purge, add_player, discover_game, has_history, mark_self, mark_unavailable, mark_visited,
    next_game, next_player, purge, store_game, store_history, version_counts,
};
use ls_db::repo::games::recent_games;
use ls_db::{CrawlDb, DbError};
use ls_domain::config::coaching::QUEUE_NAMES;
use ls_domain::config::lcu::CREDENTIALS_RETRY_S;
use ls_domain::config::winprob::{
    CRAWL_BACKOFF_S, CRAWL_COVER_MAX_AGE_DAYS, CRAWL_MAX_AGE_DAYS, CRAWL_MAX_DEPTH,
    CRAWL_MAX_GAMES, CRAWL_PURGE_EVERY, CRAWL_REQUEST_INTERVAL_S, CRAWL_SEED_GAMES,
    WINPROB_MIN_PATCH_GAMES, WINPROB_PATCH_WINDOW,
};
use ls_lcu::Lcu;
use ls_model::winprob::crawl::{history_rows, patch, prepare_game};
use ls_model::winprob::form::{RankedGame, ranked_games};
use serde_json::Value;

use crate::shared::Shared;
use crate::supervise::Step;

const MS_PER_DAY: i64 = 86_400_000;

/// Un instant (ms) tronqué à la seconde : `crawl.db` ne garde pas les millisecondes.
pub(crate) fn second(ms: i64) -> i64 {
    ms - ms.rem_euclid(1000)
}

/// Parties classées d'une réponse d'historique (`games.games`) ; vide si la réponse manque ou est
/// mal formée.
pub(crate) fn ranked_history(payload: Option<&Value>) -> Vec<RankedGame> {
    let history = payload
        .and_then(|payload| payload.pointer("/games/games"))
        .unwrap_or(&Value::Null);
    let queues: Vec<i64> = QUEUE_NAMES.iter().map(|(id, _)| *id).collect();
    ranked_games(history, &queues)
}

/// Un JSON vide (`null`, `{}`, `[]`) : le client n'a rien à servir, comme un `None` du Python.
pub(crate) fn is_blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(items) => items.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        _ => false,
    }
}

/// Les `puuid` des identités d'une partie.
fn identities(game: &Value) -> Vec<String> {
    game.get("participantIdentities")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|identity| identity.pointer("/player/puuid")?.as_str())
        .filter(|puuid| !puuid.is_empty())
        .map(str::to_owned)
        .collect()
}

fn creation_ms(game: &Value) -> i64 {
    game.get("gameCreation")
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

/// Collecte (`Crawler`, SPEC-20 §3.1).
pub struct Crawler<L> {
    shared: Arc<Shared>,
    lcu: Arc<L>,
    /// L'amorçage du départ est fait.
    started: bool,
    /// Parties de mes parties dont les joueurs sont déjà dans la file.
    seeded: BTreeSet<i64>,
    /// Création (ms) en dessous de laquelle les parties sont déjà purgées : inutile de les redécouvrir,
    /// lire et purger en boucle. En mémoire : un redémarrage relit au plus `CRAWL_PURGE_EVERY` parties
    /// périmées.
    floor_ms: i64,
    /// Parties lues depuis le départ.
    reads: u32,
    /// Visites de couverture : `(puuid, partie)` dont lire l'historique avant tout autre travail, pour
    /// que la mesure du terme de forme connaisse les dix joueurs des parties lues. En mémoire : un
    /// redémarrage perd au plus les joueurs d'une partie.
    cover: VecDeque<(String, i64)>,
}

impl<L: Lcu> Crawler<L> {
    /// Collecte neuve ; `lcu` se tait tant que [`Shared::crawl_paused`].
    #[must_use]
    pub fn new(shared: Arc<Shared>, lcu: Arc<L>) -> Self {
        Self {
            shared,
            lcu,
            started: false,
            seeded: BTreeSet::new(),
            floor_ms: 0,
            reads: 0,
            cover: VecDeque::new(),
        }
    }

    /// Une unité de travail : couverture, puis partie à lire, puis joueur à visiter.
    async fn work(&mut self, crawl: &CrawlDb) -> Result<(), DbError> {
        while let Some((puuid, game_id)) = self.cover.pop_front() {
            if !has_history(crawl, &puuid, game_id).await? {
                return self.cover_visit(crawl, puuid, game_id).await;
            }
        }
        if let Some((game_id, depth)) = next_game(crawl).await? {
            return self.read_game(crawl, game_id, depth).await;
        }
        if let Some((puuid, depth)) = next_player(crawl).await? {
            return self.visit(crawl, &puuid, depth).await;
        }
        Ok(())
    }

    /// Recul après un 429 : le client demande de ralentir, ni la collecte ni l'éclaireur n'insistent.
    fn back_off(&self) {
        self.shared.hold_crawl(CRAWL_BACKOFF_S);
        self.shared.alert(format!(
            "Collecte : 429 du client, pause de {:.0} min",
            CRAWL_BACKOFF_S / 60.0
        ));
    }

    /// Historique d'un joueur : ses parties classées à lire, son historique rangé, joueur visité.
    async fn visit(&self, crawl: &CrawlDb, puuid: &str, depth: i64) -> Result<(), DbError> {
        let reply = self.lcu.player_history(puuid).await;
        if reply.throttled() {
            self.back_off();
            return Ok(());
        }
        if reply.unanswered() {
            return Ok(()); // client injoignable, ou draft en cours : on réessaiera
        }
        let games = ranked_history(reply.value().as_ref());
        let now = self.shared.clock.now_ms();
        let oldest = second(now - CRAWL_MAX_AGE_DAYS * MS_PER_DAY).max(self.floor_ms);
        let mut tx = crawl.begin().await?;
        for game in games.iter().filter(|g| second(g.creation_ms) >= oldest) {
            let created = game.creation_ms;
            discover_game(&mut tx, game.game_id, game.queue_id, created, depth).await?;
        }
        store_history(&mut tx, puuid, &history_rows(&games)).await?;
        mark_visited(&mut tx, puuid, 0, now).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Historique seul d'un joueur d'une partie lue : rangé, sans partie ajoutée à lire ni joueur marqué
    /// visité.
    async fn cover_visit(
        &mut self,
        crawl: &CrawlDb,
        puuid: String,
        game_id: i64,
    ) -> Result<(), DbError> {
        let reply = self.lcu.player_history(&puuid).await;
        if reply.throttled() {
            self.back_off();
        }
        if reply.throttled() || reply.unanswered() {
            self.cover.push_front((puuid, game_id)); // plus tard
            return Ok(());
        }
        let games = ranked_history(reply.value().as_ref());
        let mut tx = crawl.begin().await?;
        store_history(&mut tx, &puuid, &history_rows(&games)).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Lit une partie et sa timeline, les range, met ses joueurs en file.
    async fn read_game(
        &mut self,
        crawl: &CrawlDb,
        game_id: i64,
        depth: i64,
    ) -> Result<(), DbError> {
        let reply = self.lcu.game(game_id).await;
        if reply.throttled() {
            self.back_off();
            return Ok(());
        }
        if reply.unanswered() {
            return Ok(());
        }
        let game = reply.value().filter(|game| {
            game.get("participants")
                .and_then(Value::as_array)
                .is_some_and(|participants| !participants.is_empty())
        });
        let Some(mut game) = game else {
            return mark_unavailable(crawl, game_id).await;
        };
        let reply = self.lcu.timeline(game_id).await;
        if reply.throttled() {
            self.back_off();
            return Ok(());
        }
        if reply.unanswered() {
            return Ok(()); // limite de débit, ou requête abandonnée (draft en cours) : plus tard
        }
        let timeline = reply.value().filter(|timeline| !is_blank(timeline));
        if let Some(fields) = game.as_object_mut() {
            fields.insert("gameId".to_owned(), game_id.into());
        }
        let prepared = game
            .as_object()
            .and_then(|fields| prepare_game(fields, timeline.as_ref()));
        let Some((_, meta, packed)) = prepared else {
            return mark_unavailable(crawl, game_id).await;
        };
        let now = self.shared.clock.now_ms();
        let puuids = identities(&game);
        let created = creation_ms(&game);
        let mut tx = crawl.begin().await?;
        store_game(&mut tx, game_id, &meta, &packed, depth, now).await?;
        if depth < CRAWL_MAX_DEPTH {
            for puuid in &puuids {
                add_player(&mut tx, puuid, depth + 1, created, false, now).await?;
            }
        }
        tx.commit().await?;
        #[allow(clippy::cast_precision_loss)]
        let age_days = (now - created) as f64 / MS_PER_DAY as f64;
        if age_days <= CRAWL_COVER_MAX_AGE_DAYS {
            self.cover
                .extend(puuids.into_iter().map(|puuid| (puuid, game_id)));
        }
        self.reads += 1;
        if self.reads.is_multiple_of(CRAWL_PURGE_EVERY) {
            self.purge(crawl).await?;
        }
        Ok(())
    }

    /// Met en file les joueurs de mes dernières parties (moi : profondeur 0, jamais visité ; les autres :
    /// à revisiter si la partie est plus récente que leur dernière visite), puis purge.
    async fn seed(&mut self, crawl: &CrawlDb) -> Result<(), DbError> {
        let db = &self.shared.db;
        let now = self.shared.clock.now_ms();
        let mut fresh = Vec::new();
        let mut tx = crawl.begin().await?;
        for game in recent_games(db, CRAWL_SEED_GAMES).await? {
            if self.seeded.contains(&game.id) {
                continue;
            }
            fresh.push(game.id);
            let raw = db.raw_game(game.id).await?;
            let parsed = raw.and_then(|raw| serde_json::from_str::<Value>(&raw.game).ok());
            let parsed = parsed.unwrap_or(Value::Null);
            let priority = creation_ms(&parsed);
            let identities = parsed
                .get("participantIdentities")
                .and_then(Value::as_array)
                .into_iter()
                .flatten();
            for identity in identities {
                let Some(puuid) = identity
                    .pointer("/player/puuid")
                    .and_then(Value::as_str)
                    .filter(|puuid| !puuid.is_empty())
                else {
                    continue;
                };
                let mine = game.participant_id.is_some()
                    && identity.get("participantId").and_then(Value::as_i64) == game.participant_id;
                if mine {
                    mark_self(&mut tx, puuid, priority, now).await?;
                } else {
                    add_player(&mut tx, puuid, 1, priority, true, now).await?;
                }
            }
        }
        tx.commit().await?;
        // `seed` repasse toutes les 5 s en après-partie : la purge n'a rien de neuf à voir sans partie neuve.
        let purge_due = !fresh.is_empty();
        self.seeded.extend(fresh);
        if purge_due {
            self.purge(crawl).await?;
        }
        Ok(())
    }

    /// Supprime les parties trop vieilles, hors des patchs conservés, puis au-delà du plafond (les plus
    /// anciennes d'abord).
    async fn purge(&mut self, crawl: &CrawlDb) -> Result<(), DbError> {
        let now = self.shared.clock.now_ms();
        let oldest_ms = second(now - CRAWL_MAX_AGE_DAYS * MS_PER_DAY);
        let counts = version_counts(crawl, oldest_ms).await?;
        let mut per_patch: BTreeMap<(i64, i64), i64> = BTreeMap::new();
        for (version, n) in &counts {
            if let Some(patch) = patch(Some(version)) {
                *per_patch.entry(patch).or_default() += n;
            }
        }
        let (mut keep, mut total) = (BTreeSet::new(), 0);
        for (patch, n) in per_patch.iter().rev() {
            if keep.len() >= WINPROB_PATCH_WINDOW && total >= WINPROB_MIN_PATCH_GAMES {
                break;
            }
            keep.insert(*patch);
            total += n;
        }
        let versions: Vec<String> = counts
            .into_iter()
            .map(|(version, _)| version)
            .filter(|version| patch(Some(version)).is_some_and(|patch| !keep.contains(&patch)))
            .collect();
        let what = Purge {
            oldest_ms,
            versions: &versions,
            max_games: CRAWL_MAX_GAMES,
            floor_ms: self.floor_ms,
        };
        self.floor_ms = purge(crawl, what).await?;
        Ok(())
    }
}

impl<L: Lcu + 'static> Step for Crawler<L> {
    fn name(&self) -> &'static str {
        "collecte"
    }

    async fn step(&mut self) -> Duration {
        let interval = Duration::from_secs_f64(CRAWL_REQUEST_INTERVAL_S);
        let retry = Duration::from_secs_f64(CREDENTIALS_RETRY_S);
        let Some(crawl) = self.shared.crawl.clone() else {
            return retry;
        };
        // L'amorçage ne touche pas au client : il passe même quand la collecte se tait.
        let asked = self.shared.seed.notified().now_or_never().is_some();
        if asked || !self.started {
            self.started = true;
            if let Err(error) = self.seed(&crawl).await {
                self.shared.alert_once(
                    "collecte-amorçage",
                    format!("Collecte : amorçage impossible ({error})"),
                );
            }
        }
        if self.shared.phase.borrow().phase.is_none() {
            return retry; // client fermé : ses identifiants sont à relire
        }
        let held =
            self.shared.clock.now_ms() < self.shared.crawl_hold_until_ms.load(Ordering::Relaxed);
        if self.shared.crawl_paused() || held {
            return interval;
        }
        if let Err(error) = self.work(&crawl).await {
            self.shared.alert_once(
                "collecte",
                format!("Collecte : travail impossible ({error})"),
            );
        }
        interval
    }
}
