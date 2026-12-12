//! Après-partie (SPEC-66, tâche 355) : écran de fin, capture, photo de LP, analyse, impact.
//!
//! Parties lues dans les fixtures `tests/fixtures/spike_gameplay` (relevé du 2026-09-28, anonymisé).

#![allow(clippy::unwrap_used)]

mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use common::{FakeLcu, FakePages, START_MS, alerts, drain};
use futures::FutureExt;
use ls_db::Db;
use ls_db::repo::artifacts::{ArtifactRow, insert_artifacts};
use ls_db::repo::games::{list_accounts, list_game_metrics, list_games};
use ls_db::repo::ranks::list_rank_snapshots;
use ls_db::repo::reference::{ChampionRow, insert_champions};
use ls_lcu::Reply;
use ls_live::{Clock, Event, PhaseInfo, PhaseKind, PostGame, PostGameEvent, Shared, Step};
use serde_json::{Value, json};
use tokio::sync::broadcast;

const GAME_ID: i64 = 7_998_195_590;
/// `gameCreation` de la partie des fixtures, puis sa durée en secondes.
const CREATED_MS: i64 = 1_790_630_598_170;
const DURATION_S: i64 = 1488;
const ENDED_MS: i64 = CREATED_MS + DURATION_S * 1000;
/// Participant du joueur : celui du `puuid` de l'écran de fin.
const PLAYER: i64 = 1;

const HISTORY: &str =
    "/lol-match-history/v1/products/lol/current-summoner/matches?begIndex=0&endIndex=19";
const GAME: &str = "/lol-match-history/v1/games/7998195590";
const TIMELINE: &str = "/lol-match-history/v1/game-timelines/7998195590";
const EOG: &str = "/lol-end-of-game/v1/eog-stats-block";
const LP: &str = "/lol-ranked/v1/current-lp-change-notification";
const RANKED: &str = "/lol-ranked/v1/current-ranked-stats";
const SUMMONER: &str = "/lol-summoner/v1/current-summoner";

fn fixture(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/fixtures/spike_gameplay")
        .join(name);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// L'écran de fin de la fixture, avec les jetons du chat que le client y ajoute.
fn eog_with_secrets() -> Value {
    let mut eog = fixture("eog_stats_block.json");
    eog["mucJwtDto"] = json!({"jwt": "secret-jwt"});
    eog["multiUserChatPassword"] = json!("secret-password");
    eog
}

/// L'historique du client réduit à la partie des fixtures, vue du joueur.
fn history(queue_id: i64) -> Value {
    json!({"games": {"games": [{
        "gameId": GAME_ID, "gameCreation": CREATED_MS, "queueId": queue_id,
        "participants": [{"championId": 2, "teamId": 100, "participantId": PLAYER,
                          "stats": {"win": true}}],
    }]}})
}

struct Bench {
    shared: Arc<Shared>,
    lcu: Arc<FakeLcu>,
    pages: Arc<FakePages>,
    post: PostGame<FakeLcu, FakePages>,
    events: broadcast::Receiver<Event>,
}

impl Bench {
    /// Banc à l'heure `now_ms` : base vide en mémoire, client qui sert la partie des fixtures.
    async fn at(now_ms: i64) -> Self {
        let db = Db::open_in_memory().await.unwrap();
        let shared = Shared::new(db, None, Clock::manual(now_ms));
        let lcu = Arc::new(FakeLcu::default());
        lcu.set(SUMMONER, json!({"puuid": "anon-4"}));
        lcu.set(GAME, fixture("7998195590_game.json"));
        lcu.set(TIMELINE, fixture("7998195590_timeline.json"));
        let pages = Arc::new(FakePages::default());
        Self {
            events: shared.events(),
            post: PostGame::new(Arc::clone(&shared), Arc::clone(&lcu), Arc::clone(&pages)),
            shared,
            lcu,
            pages,
        }
    }

    /// Banc à une heure où la timeline de la partie est servie depuis longtemps.
    async fn new() -> Self {
        Self::at(START_MS).await
    }

    fn events(&mut self) -> Vec<Event> {
        drain(&mut self.events)
    }

    /// Identifiants des parties rangées.
    async fn stored(&self) -> Vec<i64> {
        let games = list_games(&self.shared.db).await.unwrap();
        games.iter().map(|game| game.id).collect()
    }
}

fn captured(events: &[Event]) -> Vec<i64> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::PostGame(PostGameEvent::Captured { game_id }) => Some(*game_id),
            _ => None,
        })
        .collect()
}

fn ranked_events(events: &[Event]) -> usize {
    let is_rank = |e: &&Event| matches!(e, Event::PostGame(PostGameEvent::Rank { .. }));
    events.iter().filter(is_rank).count()
}

#[tokio::test]
async fn partie_de_l_ecran_de_fin_capturee_avant_l_historique() {
    let mut bench = Bench::new().await;
    bench.lcu.set(EOG, eog_with_secrets());
    // L'historique n'a pas encore la partie.
    bench.lcu.set(HISTORY, json!({"games": {"games": []}}));
    bench.post.pass().await;

    let games = list_games(&bench.shared.db).await.unwrap();
    assert_eq!(games.len(), 1);
    let game = &games[0];
    assert_eq!(
        (game.id, game.queue_id, game.participant_id),
        (GAME_ID, 420, Some(PLAYER))
    );
    assert_eq!(game.created_ms, CREATED_MS);
    assert_eq!(game.duration_s, Some(DURATION_S));
    assert_eq!(game.captured_ms, START_MS);
    let accounts = list_accounts(&bench.shared.db).await.unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].puuid, "anon-4");
    assert_eq!(game.account_id, accounts[0].id);

    let raw = bench.shared.db.raw_game(GAME_ID).await.unwrap().unwrap();
    assert!(raw.timeline.is_some());
    assert_eq!(
        serde_json::from_str::<Value>(&raw.eog.unwrap()).unwrap()["gameId"],
        GAME_ID
    );
    let events = bench.events();
    assert_eq!(captured(&events), vec![GAME_ID]);
    assert!(alerts(&events).is_empty(), "{:?}", alerts(&events));
    assert!(
        bench.shared.seed.notified().now_or_never().is_some(),
        "la collecte est amorcée"
    );

    // Une fois rangée, la partie n'est ni relue ni annoncée de nouveau.
    bench.lcu.take_reads();
    bench.post.pass().await;
    assert!(!bench.lcu.take_reads().contains(&GAME.to_owned()));
    assert!(captured(&bench.events()).is_empty());
}

#[tokio::test]
async fn partie_de_l_historique_capturee_sans_ecran_de_fin() {
    let mut bench = Bench::new().await;
    bench.lcu.set(HISTORY, history(420));
    bench.post.pass().await;
    assert_eq!(bench.stored().await, vec![GAME_ID]);
    let game = &list_games(&bench.shared.db).await.unwrap()[0];
    assert_eq!(game.participant_id, Some(PLAYER));
    let raw = bench.shared.db.raw_game(GAME_ID).await.unwrap().unwrap();
    assert_eq!(raw.eog, None);
    assert_eq!(captured(&bench.events()), vec![GAME_ID]);
}

#[tokio::test]
async fn timeline_absente_attend_le_delai_de_grace_puis_la_partie_est_rangee_sans() {
    // 59 min 59 s après la fin de la partie.
    let mut bench = Bench::at(ENDED_MS + 3_599_000).await;
    bench.lcu.set(EOG, eog_with_secrets());
    bench.lcu.reply(TIMELINE, Reply::Status(404));
    bench.post.pass().await;
    assert!(bench.stored().await.is_empty(), "la timeline peut venir");
    assert!(captured(&bench.events()).is_empty());

    bench.shared.clock.advance(1000);
    bench.post.pass().await;
    assert_eq!(bench.stored().await, vec![GAME_ID]);
    let raw = bench.shared.db.raw_game(GAME_ID).await.unwrap().unwrap();
    assert_eq!(raw.timeline, None);
    assert_eq!(captured(&bench.events()), vec![GAME_ID]);
}

#[tokio::test]
async fn timeline_vide_vaut_timeline_absente() {
    let mut bench = Bench::at(ENDED_MS + 60_000).await;
    bench.lcu.set(EOG, eog_with_secrets());
    bench.lcu.set(TIMELINE, json!({"frames": []}));
    bench.post.pass().await;
    assert!(bench.stored().await.is_empty());
    bench.shared.clock.advance(3_600_000);
    bench.post.pass().await;
    assert_eq!(bench.stored().await, vec![GAME_ID]);
}

#[tokio::test]
async fn requete_cedee_a_la_draft_remise_au_passage_suivant() {
    let mut bench = Bench::new().await;
    bench.lcu.set(EOG, eog_with_secrets());

    // Le détail de la partie n'est pas lu : la draft a la priorité.
    bench.lcu.reply(GAME, Reply::Yielded);
    bench.post.pass().await;
    assert!(bench.stored().await.is_empty());

    // La timeline non plus, même si la partie est vieille : ce n'est pas une timeline absente.
    bench.lcu.set(GAME, fixture("7998195590_game.json"));
    bench.lcu.reply(TIMELINE, Reply::Yielded);
    bench.post.pass().await;
    assert!(bench.stored().await.is_empty());

    bench.lcu.set(TIMELINE, fixture("7998195590_timeline.json"));
    bench.post.pass().await;
    assert_eq!(bench.stored().await, vec![GAME_ID]);
    // L'écran de fin est resté en mémoire pendant les passages cédés.
    let raw = bench.shared.db.raw_game(GAME_ID).await.unwrap().unwrap();
    assert!(raw.eog.is_some());
    let events = bench.events();
    assert!(alerts(&events).is_empty(), "{:?}", alerts(&events));
    assert_eq!(captured(&events), vec![GAME_ID]);
}

#[tokio::test]
async fn file_non_classee_ignoree() {
    let mut bench = Bench::new().await;
    let mut eog = eog_with_secrets();
    eog["queueType"] = json!("NORMAL");
    bench.lcu.set(EOG, eog);
    let mut note = fixture("current-lp-change-notification.json");
    note["queueType"] = json!("CHERRY");
    bench.lcu.set(LP, note);
    // Une partie d'une file non capturée dans l'historique : son détail n'est même pas lu.
    bench.lcu.set(HISTORY, history(450));
    bench.lcu.take_reads();
    bench.post.pass().await;

    assert!(bench.stored().await.is_empty());
    assert!(
        list_rank_snapshots(&bench.shared.db)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(!bench.lcu.take_reads().contains(&GAME.to_owned()));
    assert!(captured(&bench.events()).is_empty());
}

#[tokio::test]
async fn secrets_de_l_ecran_de_fin_absents_de_la_base() {
    let mut bench = Bench::new().await;
    let eog = eog_with_secrets();
    assert!(eog.get("mucJwtDto").is_some() && eog.get("multiUserChatPassword").is_some());
    bench.lcu.set(EOG, eog.clone());
    bench.post.pass().await;

    let stored = bench
        .shared
        .db
        .raw_game(GAME_ID)
        .await
        .unwrap()
        .unwrap()
        .eog
        .unwrap();
    assert!(!stored.contains("secret-jwt") && !stored.contains("secret-password"));
    let stored: Value = serde_json::from_str(&stored).unwrap();
    assert!(stored.get("mucJwtDto").is_none());
    assert!(stored.get("multiUserChatPassword").is_none());
    // Le reste de l'écran de fin est gardé : c'est la source des postes.
    let mut expected = eog;
    expected.as_object_mut().unwrap().remove("mucJwtDto");
    expected
        .as_object_mut()
        .unwrap()
        .remove("multiUserChatPassword");
    assert_eq!(stored, expected);
}

#[tokio::test]
async fn photo_de_lp_unique_par_partie() {
    let mut bench = Bench::new().await;
    bench.lcu.set(EOG, eog_with_secrets());
    bench
        .lcu
        .set(LP, fixture("current-lp-change-notification.json"));
    bench.post.pass().await;
    // Le client sert encore la notification au passage suivant.
    bench.post.watch_transients().await;
    bench.post.pass().await;

    let shots = list_rank_snapshots(&bench.shared.db).await.unwrap();
    assert_eq!(shots.len(), 1);
    let shot = &shots[0];
    assert_eq!(shot.game_id, Some(GAME_ID));
    assert_eq!(shot.queue, "RANKED_SOLO_5x5");
    assert_eq!(
        (shot.tier.as_str(), shot.division.as_deref(), shot.lp),
        ("DIAMOND", Some("II"), 38)
    );
    assert_eq!(shot.lp_delta, Some(19));
    assert_eq!((shot.wins, shot.losses), (Some(351), Some(353)));
    let accounts = list_accounts(&bench.shared.db).await.unwrap();
    assert_eq!(shot.account_id, accounts[0].id);
    assert_eq!(ranked_events(&bench.events()), 1);
}

#[tokio::test]
async fn photo_de_lp_gardee_tant_que_le_compte_est_inconnu() {
    let mut bench = Bench::new().await;
    // Ni écran de fin ni client connecté : aucun compte pour la photo.
    bench.lcu.reply(SUMMONER, Reply::Unreachable);
    bench
        .lcu
        .set(LP, fixture("current-lp-change-notification.json"));
    bench.post.pass().await;
    bench.post.pass().await;
    assert!(
        list_rank_snapshots(&bench.shared.db)
            .await
            .unwrap()
            .is_empty()
    );
    let events = bench.events();
    assert_eq!(
        alerts(&events).len(),
        1,
        "une seule alerte pour deux passages"
    );

    bench.lcu.set(SUMMONER, json!({"puuid": "anon-4"}));
    bench.lcu.reply(LP, Reply::Status(404));
    bench.post.pass().await;
    let shots = list_rank_snapshots(&bench.shared.db).await.unwrap();
    assert_eq!(shots.len(), 1, "la notification gardée est rangée");
    assert_eq!(ranked_events(&bench.events()), 1);
}

#[tokio::test]
async fn photo_du_rang_au_demarrage() {
    let mut bench = Bench::new().await;
    bench.lcu.set(RANKED, fixture("current-ranked-stats.json"));
    bench.post.on_startup().await;

    let expected: Vec<(String, String, i64)> = fixture("current-ranked-stats.json")["queues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|q| {
            ["RANKED_SOLO_5x5", "RANKED_FLEX_SR"].contains(&q["queueType"].as_str().unwrap())
                && !q["tier"].as_str().unwrap().is_empty()
        })
        .map(|q| {
            (
                q["queueType"].as_str().unwrap().to_owned(),
                q["tier"].as_str().unwrap().to_owned(),
                q["leaguePoints"].as_i64().unwrap(),
            )
        })
        .collect();
    assert!(!expected.is_empty());
    let shots = list_rank_snapshots(&bench.shared.db).await.unwrap();
    let got: Vec<(String, String, i64)> = shots
        .iter()
        .map(|s| (s.queue.clone(), s.tier.clone(), s.lp))
        .collect();
    assert_eq!(got, expected);
    assert!(
        shots
            .iter()
            .all(|s| s.game_id.is_none() && s.lp_delta.is_none())
    );
}

#[tokio::test]
async fn rattrapage_sans_client_ne_range_rien() {
    let mut bench = Bench::new().await;
    bench.lcu.close();
    bench.lcu.reply(RANKED, Reply::Unreachable);
    bench.post.on_startup().await;
    assert!(
        list_rank_snapshots(&bench.shared.db)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(bench.stored().await.is_empty());
    assert!(alerts(&bench.events()).is_empty());
}

#[tokio::test]
async fn base_en_erreur_n_arrete_pas_la_suite_et_s_annonce_une_fois() {
    let mut bench = Bench::new().await;
    bench.lcu.set(EOG, eog_with_secrets());
    bench.shared.db.pool().close().await;

    bench.post.pass().await;
    let first = alerts(&bench.events())
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    // Chaque étape a tenté sa chance malgré l'échec de la précédente.
    for step in ["capture", "analyse", "impact"] {
        let wanted = format!("Après-partie, {step}");
        assert!(
            first.iter().any(|m| m.starts_with(&wanted)),
            "{step} : {first:?}"
        );
    }
    let mut unique = first.clone();
    unique.dedup();
    assert_eq!(unique, first);

    bench.post.pass().await;
    assert!(
        alerts(&bench.events()).is_empty(),
        "même erreur, pas de nouvelle alerte"
    );
}

#[tokio::test]
async fn modele_illisible_n_empeche_pas_la_capture_et_s_annonce_une_fois() {
    let mut bench = Bench::new().await;
    bench.lcu.set(EOG, eog_with_secrets());
    let model = ArtifactRow {
        name: "winprob".to_owned(),
        version: "v0".to_owned(),
        content: "{}".to_owned(),
        created_ms: START_MS,
    };
    let mut tx = bench.shared.db.begin().await.unwrap();
    insert_artifacts(&mut tx, &[model]).await.unwrap();
    tx.commit().await.unwrap();

    bench.post.pass().await;
    assert_eq!(bench.stored().await, vec![GAME_ID]);
    let events = bench.events();
    let seen = alerts(&events);
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert!(seen[0].starts_with("Après-partie, impact"));

    bench.post.pass().await;
    assert!(alerts(&bench.events()).is_empty());
}

#[tokio::test]
async fn objectifs_lus_avant_l_analyse_sans_nom_de_champion_rien_n_est_lu() {
    let mut bench = Bench::new().await;
    bench.lcu.set(EOG, eog_with_secrets());
    bench.post.pass().await;
    assert!(
        bench.pages.take_asked().is_empty(),
        "champion inconnu de la base"
    );

    // Même partie sur une base qui connaît le champion du joueur (Olaf, 2).
    let mut bench = Bench::new().await;
    bench.lcu.set(EOG, eog_with_secrets());
    let olaf = ChampionRow {
        id: 2,
        slug: "olaf".to_owned(),
        name: "Olaf".to_owned(),
        title: None,
    };
    let mut tx = bench.shared.db.begin().await.unwrap();
    insert_champions(&mut tx, &[olaf]).await.unwrap();
    tx.commit().await.unwrap();
    bench.post.pass().await;
    assert_eq!(bench.pages.take_asked(), vec![("Olaf".to_owned(), None)]);
    assert!(
        !list_game_metrics(&bench.shared.db)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn step_ouvre_la_fenetre_capture_et_analyse_la_partie() {
    let mut bench = Bench::new().await;
    bench.lcu.set(EOG, eog_with_secrets());
    bench.lcu.set(HISTORY, json!({"games": {"games": []}}));
    let post = |kind, since_ms| PhaseInfo {
        phase: Some("PreEndOfGame".to_owned()),
        kind,
        since_ms,
    };
    let history_reads = |reads: Vec<String>| reads.iter().filter(|p| *p == HISTORY).count();

    // Hors fin de partie : rattrapage seul, la fenêtre reste fermée.
    let pause = bench.post.step().await;
    assert_eq!(pause, Duration::from_secs(1));
    assert_eq!(history_reads(bench.lcu.take_reads()), 1);
    assert!(bench.stored().await.is_empty());

    bench
        .shared
        .phase
        .send_replace(post(PhaseKind::Post, START_MS));
    assert_eq!(bench.post.step().await, Duration::from_secs(1));
    assert_eq!(
        history_reads(bench.lcu.take_reads()),
        1,
        "un passage à l'ouverture"
    );
    assert_eq!(bench.stored().await, vec![GAME_ID]);
    let metrics = list_game_metrics(&bench.shared.db).await.unwrap();
    assert!(metrics.iter().any(|m| m.game_id == GAME_ID && m.is_player));
    assert_eq!(captured(&bench.events()), vec![GAME_ID]);

    // Un passage toutes les 5 s, pas plus.
    bench.shared.clock.advance(4_999);
    bench.post.step().await;
    assert_eq!(history_reads(bench.lcu.take_reads()), 0);
    bench.shared.clock.advance(1);
    bench.post.step().await;
    assert_eq!(history_reads(bench.lcu.take_reads()), 1);

    // La sortie de `post` reçoit une dernière lecture de l'écran de fin, puis plus rien.
    let eog_reads = |reads: Vec<String>| reads.iter().filter(|p| *p == EOG).count();
    bench.shared.phase.send_replace(PhaseInfo {
        phase: Some("Lobby".to_owned()),
        kind: PhaseKind::Idle,
        since_ms: START_MS,
    });
    bench.shared.clock.advance(1000);
    bench.post.step().await;
    assert_eq!(eog_reads(bench.lcu.take_reads()), 1);
    bench.shared.clock.advance(1000);
    bench.post.step().await;
    assert_eq!(eog_reads(bench.lcu.take_reads()), 0);

    // La fenêtre se ferme après 10 min.
    bench.shared.clock.advance(600_000);
    bench.post.step().await;
    assert_eq!(history_reads(bench.lcu.take_reads()), 0);
}
