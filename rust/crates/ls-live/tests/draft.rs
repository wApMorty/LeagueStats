//! Draft dans la boucle (SPEC-66, tâche 354) : survols, build écrite dans le client, analyse et
//! prédiction, rapprochement avec la partie jouée, postes corrigés en partie.
//!
//! Référentiel : l'extrait `tests/fixtures/parity/parity.db`, importé dans une base en mémoire.

#![allow(clippy::unwrap_used)]

mod common;

use std::collections::BTreeMap;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use common::{
    CHAMP_SELECT, FakeLcu, FakePages, START_MS, alerts, drain, fixtures, page_html, reference_db,
};
use futures::FutureExt;
use ls_db::Db;
use ls_db::repo::pools::{
    PoolChampionRow, PoolRow, RolePoolRow, insert_pool_champions, insert_pools, insert_role_pools,
};
use ls_db::repo::predictions::{list_prediction_picks, list_predictions};
use ls_db::repo::reference::list_champions;
use ls_db::repo::settings::{SettingsRow, insert_settings, set_active_strategy};
use ls_domain::config::draft::PICK_SWAP_MIN_GAIN;
use ls_domain::config::lcu::CHAMP_SELECT_EXIT_TICKS;
use ls_domain::{ChampionId, Role};
use ls_draft::final_analysis::FinalAnalysis;
use ls_draft::loadout::build::Build;
use ls_draft::reality::RosterEntry;
use ls_draft::roles::RoleSource;
use ls_draft::snapshot::DraftSnapshot;
use ls_lcu::{Method, Reply};
use ls_live::{
    Clock, Command, Event, InGame, LiveState, Monitor, PostGameEvent, Shared, resolve_pending,
    write_page,
};
use ls_model::MatchupMatrix;
use ls_model::blindability::compute_blindability;
use ls_model::pick_order::{Side, swap_gains};
use serde_json::{Value, json};
use tokio::sync::broadcast;

const OWNED: &str = "/lol-champions/v1/owned-champions-minimal";
const SPELLS: &str = "/lol-champ-select/v1/session/my-selection";
const RUNES: &str = "/lol-perks/v1/pages";
const SUMMONER: &str = "/lol-summoner/v1/current-summoner";
const SETS: &str = "/lol-item-sets/v1/item-sets/77/sets";
const EOG: &str = "/lol-end-of-game/v1/eog-stats-block";

const OLAF: i64 = 2;
const MALPHITE: i64 = 54;
const NASUS: i64 = 75;
const AMBESSA: i64 = 799;
/// Champions par cellule : mon équipe (je suis la cellule 0, en haut) puis l'équipe adverse.
const TEAMS: [(i64, &str, &str); 10] = [
    (MALPHITE, "Malphite", "TOP"),
    (113, "Sejuani", "JUNGLE"),
    (61, "Orianna", "MIDDLE"),
    (51, "Caitlyn", "BOTTOM"),
    (117, "Lulu", "UTILITY"),
    (NASUS, "Nasus", "TOP"),
    (254, "Vi", "JUNGLE"),
    (103, "Ahri", "MIDDLE"),
    (222, "Jinx", "BOTTOM"),
    (412, "Thresh", "UTILITY"),
];

/// Une session de champ select : bans joués, picks verrouillés par cellule, action en cours.
#[derive(Clone, Default)]
struct Session {
    phase: &'static str,
    /// (cellule, champion) des bans faits.
    bans: Vec<(i64, i64)>,
    /// Champion verrouillé par cellule.
    picks: BTreeMap<i64, i64>,
    /// Action de ma cellule en cours : `ban` ou `pick`.
    acting: Option<&'static str>,
    spells: [i64; 2],
}

impl Session {
    fn new(phase: &'static str) -> Self {
        Self {
            phase,
            spells: [4, 12],
            ..Self::default()
        }
    }

    fn picked(mut self, cells: impl IntoIterator<Item = usize>) -> Self {
        for cell in cells {
            let key = i64::try_from(cell).unwrap();
            self.picks.insert(key, TEAMS[cell].0);
        }
        self
    }

    fn json(&self) -> Value {
        let player = |cell: i64, position: &str| {
            json!({
                "cellId": cell,
                "championId": self.picks.get(&cell).copied().unwrap_or(0),
                "championPickIntent": 0,
                "assignedPosition": position,
                "spell1Id": self.spells[0],
                "spell2Id": self.spells[1],
            })
        };
        let positions = ["top", "jungle", "middle", "bottom", "utility"];
        let mine: Vec<Value> = (0..5).zip(positions).map(|(c, p)| player(c, p)).collect();
        let theirs: Vec<Value> = (5..10).map(|c| player(c, "")).collect();
        let action = |id: i64, cell: i64, kind: &str, champion: Option<i64>| {
            json!({
                "id": id,
                "actorCellId": cell,
                "type": kind,
                "championId": champion.unwrap_or(0),
                "completed": champion.is_some(),
                "isInProgress": match self.acting {
                    Some(acting) => cell == 0 && acting == kind,
                    None => cell == 9 && kind == "pick",
                },
            })
        };
        let bans: Vec<Value> = (0..10)
            .map(|cell| {
                let done = self.bans.iter().find(|(actor, _)| *actor == cell);
                action(cell, cell, "ban", done.map(|(_, champion)| *champion))
            })
            .collect();
        let picks: Vec<Value> = [0, 5, 6, 1, 2, 7, 8, 3, 4, 9]
            .into_iter()
            .map(|cell| {
                json!([action(
                    10 + cell,
                    cell,
                    "pick",
                    self.picks.get(&cell).copied()
                )])
            })
            .collect();
        let actions: Vec<Value> = std::iter::once(json!(bans)).chain(picks).collect();
        json!({
            "localPlayerCellId": 0,
            "timer": {"phase": self.phase, "adjustedTimeLeftInPhase": 20_000, "totalTimeInPhase": 30_000},
            "myTeam": mine,
            "theirTeam": theirs,
            "actions": actions,
        })
    }
}

struct Bench {
    shared: Arc<Shared>,
    lcu: Arc<FakeLcu>,
    pages: Arc<FakePages>,
    monitor: Monitor<FakeLcu, FakePages>,
    events: broadcast::Receiver<Event>,
}

impl Bench {
    /// Base du référentiel, pool TOP de trois champions, survols activés, en champ select.
    async fn new() -> Self {
        let db = reference_db().await;
        let mut tx = db.begin().await.unwrap();
        let settings = SettingsRow {
            id: 1,
            auto_hover: Some(true),
            auto_accept_queue: None,
            auto_ban_hover: Some(true),
            active_pool_id: None,
            motion: None,
            active_strategy: None,
            meta_role: None,
            scrape_tier: None,
        };
        insert_settings(&mut tx, &settings).await.unwrap();
        let pool = PoolRow {
            id: 50,
            name: "Mon top".to_owned(),
            role: Some("top".to_owned()),
            description: None,
        };
        insert_pools(&mut tx, &[pool]).await.unwrap();
        let champions: Vec<PoolChampionRow> = [OLAF, MALPHITE, AMBESSA]
            .into_iter()
            .zip(0..)
            .map(|(champion_id, position)| PoolChampionRow {
                pool_id: 50,
                position,
                champion_id,
            })
            .collect();
        insert_pool_champions(&mut tx, &champions).await.unwrap();
        let role = RolePoolRow {
            role: "top".to_owned(),
            pool_id: 50,
        };
        insert_role_pools(&mut tx, &[role]).await.unwrap();
        tx.commit().await.unwrap();
        let names = owned_champions(&db).await;

        let shared = Shared::new(db, None, Clock::manual(START_MS));
        let lcu = Arc::new(FakeLcu::default());
        lcu.phase("ChampSelect");
        lcu.set(OWNED, names);
        let pages = Arc::new(FakePages::default());
        let read = |name: &str| {
            let text = std::fs::read_to_string(fixtures().join(name)).unwrap();
            page_html(serde_json::from_str(&text).unwrap())
        };
        let general = read("onetricks_tabs_malphite_top.json");
        pages.set("Malphite", None, general);
        let duel = read("onetricks_tabs_malphite_top_vs_nasus.json");
        pages.set("Malphite", Some("Nasus"), duel);
        let events = shared.events();
        let monitor = Monitor::new(
            Arc::clone(&shared),
            Arc::clone(&lcu),
            Arc::clone(&pages),
            None,
        );
        Self {
            shared,
            lcu,
            pages,
            monitor,
            events,
        }
    }

    /// Un client où la build peut s'écrire : une page et un set du joueur, et d'anciens du coach.
    fn with_loadout_endpoints(self) -> Self {
        let pages = json!([
            {"id": 1, "name": "Ma page", "isDeletable": true},
            {"id": 2, "name": "LS Olaf top", "isDeletable": true},
            {"id": 3, "name": "Page Riot", "isDeletable": false},
        ]);
        self.lcu.set(RUNES, pages);
        let inventory = json!({"ownedPageCount": 2});
        self.lcu.set("/lol-perks/v1/inventory", inventory);
        self.lcu.set(SUMMONER, json!({"summonerId": 77}));
        self.lcu.set(
            SETS,
            json!({"accountId": 9, "itemSets": [my_set(), {"title": "LS Olaf top", "uid": "x"}]}),
        );
        self
    }

    async fn tick(&mut self, session: &Session) -> Vec<Event> {
        self.lcu.set(CHAMP_SELECT, session.json());
        self.monitor.tick().await;
        drain(&mut self.events)
    }

    /// Draft finie (dix picks), l'analyse publiée.
    async fn finished(&mut self) -> FinalAnalysis {
        let before = Session::new("BAN_PICK").picked([5, 6]);
        self.tick(&before).await;
        let done = Session::new("FINALIZATION").picked(0..10);
        finals(&self.tick(&done).await).pop().unwrap()
    }
}

/// Les champions du référentiel, au format du client.
async fn owned_champions(db: &Db) -> Value {
    let champions = list_champions(db).await.unwrap();
    let named = champions
        .iter()
        .map(|c| json!({"id": c.id, "name": c.name}));
    Value::Array(named.collect())
}

fn my_set() -> Value {
    json!({"title": "Mon set", "uid": "a", "blocks": [{"type": "x", "items": []}], "sortrank": 3})
}

fn finals(events: &[Event]) -> Vec<FinalAnalysis> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Final(Some(analysis)) => Some((**analysis).clone()),
            _ => None,
        })
        .collect()
}

/// Survols annoncés : (champion, action, raison).
fn hovers(events: &[Event]) -> Vec<(String, &'static str, String)> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Recommendation {
                champion,
                action,
                reason,
            } => Some((champion.clone(), *action, reason.clone())),
            _ => None,
        })
        .collect()
}

/// Écritures d'un type et d'un chemin donnés.
fn bodies(writes: &[(Method, String, Option<Value>)], method: Method, path: &str) -> Vec<Value> {
    writes
        .iter()
        .filter(|(m, p, _)| *m == method && p == path)
        .map(|(_, _, body)| body.clone().unwrap_or_default())
        .collect()
}

#[tokio::test]
async fn premier_survol_une_seule_fois_puis_pick_ennemi_puis_mon_tour() {
    let mut bench = Bench::new().await;
    let first = hovers(&bench.tick(&Session::new("PLANNING")).await);
    assert_eq!(first.len(), 1);
    assert_eq!((first[0].1, &*first[0].2), ("pick", "Meilleur blind pick"));
    let writes = bench.lcu.take_writes();
    assert_eq!(writes[0].1, "/lol-champ-select/v1/session/actions/10");

    // Nouvelle phase sans pick : ni second premier survol, ni conseil.
    let events = bench.tick(&Session::new("BAN_PICK")).await;
    assert_eq!(hovers(&events), []);

    // Un pick ennemi tombe : le conseil est survolé, une fois.
    let session = Session::new("BAN_PICK").picked([5]);
    let events = bench.tick(&session).await;
    let hovered = hovers(&events);
    assert_eq!(hovered.len(), 1);
    assert_eq!(hovered[0].2, "Mise à jour d'un pick ennemi");
    let mut snapshots = events.iter().filter_map(|e| match e {
        Event::Draft(Some(snapshot)) => Some(snapshot),
        _ => None,
    });
    let snapshot = serde_json::to_value(snapshots.next_back().unwrap()).unwrap();
    assert_eq!(snapshot["recommendations"][0]["champion"], *hovered[0].0);
    assert!(bench.tick(&session).await.is_empty(), "rien n'a changé");

    // À mon tour, avec un nouvel allié : le même n° 1 n'est pas survolé de nouveau.
    let mut turn = session.clone().picked([1]);
    turn.acting = Some("pick");
    let again = hovers(&bench.tick(&turn).await);
    assert!(again.iter().all(|h| h.0 != hovered[0].0), "{again:?}");
    assert!(again.iter().all(|h| h.2 == "À vous de jouer"));
}

#[tokio::test]
async fn survol_refuse_par_le_client_jamais_annonce() {
    let mut bench = Bench::new().await;
    let refused = "/lol-champ-select/v1/session/actions/10";
    bench.lcu.reply(refused, Reply::Status(500));
    let events = bench.tick(&Session::new("PLANNING")).await;
    assert_eq!(hovers(&events), []);
}

#[tokio::test]
async fn ban_conseille_survole_a_mon_tour_jamais_s_il_est_deja_pris() {
    let mut bench = Bench::new().await;
    let mut session = Session::new("BAN_PICK");
    let only_bans = |events: &[Event]| -> Vec<String> {
        let bans = hovers(events).into_iter().filter(|h| h.1 == "ban");
        bans.map(|h| h.0).collect()
    };
    assert!(only_bans(&bench.tick(&session).await).is_empty());

    session.acting = Some("ban");
    let first = only_bans(&bench.tick(&session).await);
    assert_eq!(first.len(), 1);
    let path = "/lol-champ-select/v1/session/actions/0";
    let sent = bodies(&bench.lcu.take_writes(), Method::Patch, path);
    let banned = sent[0]["championId"].as_i64().unwrap();
    assert_eq!(sent[0]["completed"], false, "survolé, jamais verrouillé");
    assert!(only_bans(&bench.tick(&session).await).is_empty());

    // Un autre joueur bannit ce champion : le suivant est survolé.
    session.bans.push((6, banned));
    let second = only_bans(&bench.tick(&session).await);
    assert_eq!(second.len(), 1);
    assert_ne!(second, first);
}

#[tokio::test]
async fn build_ecrite_au_lock_sans_toucher_a_ce_qui_est_au_joueur() {
    let mut bench = Bench::new().await.with_loadout_endpoints();
    let locked = Session::new("BAN_PICK").picked([0]);
    let events = bench.tick(&locked).await;
    assert_eq!(alerts(&events), Vec::<&str>::new());
    assert_eq!(
        bench.pages.take_asked(),
        [("Malphite".to_owned(), None)],
        "pas d'adversaire : page générale seule"
    );
    let writes = bench.lcu.take_writes();
    let deleted: Vec<&str> = writes
        .iter()
        .filter(|w| w.0 == Method::Delete)
        .map(|w| w.1.as_str())
        .collect();
    assert_eq!(deleted, ["/lol-perks/v1/pages/2"]);
    let page = &bodies(&writes, Method::Post, RUNES)[0];
    assert_eq!(page["name"], "LS Malphite top");
    assert_eq!(
        (&page["primaryStyleId"], &page["current"]),
        (&json!(8200), &json!(true))
    );
    assert_eq!(
        page["selectedPerkIds"],
        json!([8210, 8226, 8229, 8237, 8444, 8451, 5005, 5001, 5001])
    );
    let sets = &bodies(&writes, Method::Put, SETS)[0];
    assert_eq!(sets["accountId"], 9, "le reste est renvoyé tel quel");
    let sets = sets["itemSets"].as_array().unwrap();
    assert_eq!(sets[0], my_set());
    let titles: Vec<&str> = sets.iter().map(|s| s["title"].as_str().unwrap()).collect();
    assert_eq!(titles.len(), 4);
    assert!(titles[1].starts_with("LS Malphite top 1 "), "{titles:?}");
    assert_eq!(sets[3]["sortrank"], 2);
    assert_eq!(
        sets[1]["blocks"][0]["items"],
        json!([
            {"id": "1056", "count": 1}, {"id": "2003", "count": 2}, {"id": "3340", "count": 1}
        ])
    );
    // La page dit (12, 4), le joueur a Flash sur la première touche : elle y reste.
    let spells = json!({"spell1Id": 4, "spell2Id": 12});
    assert_eq!(bodies(&writes, Method::Patch, SPELLS), [spells]);

    // Rien de neuf : rien de réécrit. Le build apparaît dans l'instantané.
    let events = bench.tick(&locked).await;
    assert!(bench.lcu.take_writes().is_empty());
    let shown = events.iter().find_map(|e| match e {
        Event::Draft(Some(snapshot)) => Some(serde_json::to_value(snapshot).unwrap()),
        _ => None,
    });
    assert_eq!(shown.unwrap()["loadout"]["label"], "Malphite top");

    // Le vis-à-vis arrive : sa page est lue, la générale n'est pas relue.
    bench.tick(&locked.clone().picked([5])).await;
    let duel = ("Malphite".to_owned(), Some("Nasus".to_owned()));
    assert_eq!(bench.pages.take_asked(), [duel]);

    // Échange de champion, page absente : une alerte, une seule tentative, rien d'écrit.
    bench.lcu.take_writes();
    let mut traded = locked.clone().picked([5]);
    traded.picks.insert(0, OLAF);
    let events = bench.tick(&traded).await;
    let expected =
        "Build non importée pour Olaf top : rien d'utilisable sur OneTricks ni LoLalytics";
    assert_eq!(alerts(&events), [expected]);
    bench.pages.take_asked();
    assert!(alerts(&bench.tick(&traded).await).is_empty());
    assert!(bench.pages.take_asked().is_empty());
    let writes = bench.lcu.take_writes();
    assert!(
        writes.iter().all(|w| w.1.contains("/actions/")),
        "{writes:?}"
    );
}

#[tokio::test]
async fn ecritures_independantes_et_sorts_ignores_signales() {
    let mut bench = Bench::new().await.with_loadout_endpoints();
    let full = json!({"ownedPageCount": 1});
    bench.lcu.set("/lol-perks/v1/inventory", full);
    let mut session = Session::new("BAN_PICK").picked([0]);
    session.spells = [14, 4];
    let events = bench.tick(&session).await;
    assert_eq!(
        alerts(&events),
        [
            "Build Malphite top, runes : aucun emplacement de page de runes libre",
            "Build Malphite top, sorts : sorts ignorés par le client",
        ]
    );
    let writes = bench.lcu.take_writes();
    assert!(bodies(&writes, Method::Post, RUNES).is_empty());
    assert_eq!(bodies(&writes, Method::Put, SETS).len(), 1);
    let spells = json!({"spell1Id": 12, "spell2Id": 4});
    assert_eq!(bodies(&writes, Method::Patch, SPELLS), [spells]);
}

/// L'écran de fin de la partie de [`TEAMS`], commencée une minute après [`START_MS`].
fn end_of_game(same_enemies: bool) -> Value {
    let team = |id: i64, mine: bool, cells: std::ops::Range<usize>| {
        let players = TEAMS[cells].iter();
        let players: Vec<Value> = players
            .map(|(champion, ..)| {
                if mine || same_enemies {
                    *champion
                } else {
                    OLAF
                }
            })
            .map(|champion| json!({"championId": champion}))
            .collect();
        json!({"teamId": id, "isPlayerTeam": mine, "isWinningTeam": mine, "players": players})
    };
    json!({
        "gameId": 4242,
        "endOfGameTimestamp": START_MS + 1_860_000,
        "gameLength": 1800,
        "teams": [team(100, true, 0..5), team(200, false, 5..10)],
    })
}

#[tokio::test]
async fn prediction_ecrite_une_fois_puis_rapprochee_par_l_ecran_de_fin() {
    let mut bench = Bench::new().await;
    let analysis = bench.finished().await;
    let saved = list_predictions(&bench.shared.db).await.unwrap();
    assert_eq!(saved.len(), 1);
    let expected = analysis
        .draft_probability
        .unwrap_or(analysis.win_probability);
    assert!((saved[0].probability - expected).abs() < 1e-12);
    assert_eq!(saved[0].created_ms, START_MS);
    assert_eq!(saved[0].picked_champion_id, Some(MALPHITE));
    assert!(saved[0].recommended_champion_id.is_some());
    assert!(saved[0].adherence_gap_pts.unwrap() >= 0.0);
    let picks = list_prediction_picks(&bench.shared.db).await.unwrap();
    assert_eq!(picks.len(), 10);
    assert_eq!(picks[0].role.as_deref(), Some("top"));

    let again = bench
        .tick(&Session::new("GAME_STARTING").picked(0..10))
        .await;
    assert!(finals(&again).is_empty());
    let saved = list_predictions(&bench.shared.db).await.unwrap();
    assert_eq!(saved.len(), 1);

    // Une autre composition ne confirme rien.
    let resolve = || resolve_pending(&bench.shared, &*bench.lcu, 20);
    bench.lcu.set(EOG, end_of_game(false));
    assert_eq!(resolve().await, 0);
    bench.lcu.set(EOG, end_of_game(true));
    assert_eq!(resolve().await, 1);
    assert_eq!(resolve().await, 0, "déjà résolue");
    let saved = list_predictions(&bench.shared.db).await.unwrap();
    assert_eq!(
        (saved[0].outcome, saved[0].game_id),
        (Some(true), Some(4242))
    );
    let outcomes = drain(&mut bench.events)
        .into_iter()
        .filter(|e| {
            let outcome = |e: &PostGameEvent| {
                matches!(
                    e,
                    PostGameEvent::Outcome {
                        game_id: 4242,
                        win: true,
                        ..
                    }
                )
            };
            matches!(e, Event::PostGame(e) if outcome(e))
        })
        .count();
    assert_eq!(outcomes, 1);
}

#[tokio::test]
async fn analyse_qui_panique_refaite_au_tour_suivant() {
    let mut bench = Bench::new().await;
    // La page du duel manque : l'import de build la demande une fois, puis l'analyse.
    bench.pages.remove("Malphite", Some("Nasus"));
    let nearly = Session::new("BAN_PICK").picked((0..10).filter(|&cell| cell != 9));
    bench.tick(&nearly).await;
    // Le refus est gardé pour la draft : oublié, l'analyse redemande la page.
    bench.shared.builds.forget_refusals();
    bench.pages.trapped.store(true, Ordering::SeqCst);
    let done = Session::new("FINALIZATION").picked(0..10);
    let tick = AssertUnwindSafe(bench.tick(&done)).catch_unwind().await;
    assert!(tick.is_err(), "l'analyse devait paniquer");
    assert!(list_predictions(&bench.shared.db).await.unwrap().is_empty());

    assert_eq!(finals(&bench.tick(&done).await).len(), 1);
    assert_eq!(list_predictions(&bench.shared.db).await.unwrap().len(), 1);
}

#[tokio::test]
async fn l_echange_de_place_conseille_suit_la_session_puis_disparait() {
    let mut bench = Bench::new().await;
    let matrix = MatchupMatrix::load(&bench.shared.db).await.unwrap();
    let roles = compute_blindability(&matrix);
    // Top n° 1 ; jungle 4, mid 5, ADC 8, support 9 (ordre des actions de `Session::json`).
    let lanes = [
        Role::Top,
        Role::Jungle,
        Role::Middle,
        Role::Bottom,
        Role::Support,
    ];
    let gains = swap_gains(&roles.matchups, &roles.synergies, Side::Blue, lanes, 0);
    let top = (1..5)
        .max_by(|&a, &b| gains[a].total_cmp(&gains[b]))
        .unwrap();
    assert!(gains[top] > PICK_SWAP_MIN_GAIN, "{gains:?}");

    let swaps =
        json!([1, 2, 3, 4].map(|cell| json!({"id": cell, "cellId": cell, "state": "AVAILABLE"})));
    let mut advice = async |session: Session, swaps: &Value| {
        let mut json = session.json();
        json["pickOrderSwaps"] = swaps.clone();
        bench.lcu.set(CHAMP_SELECT, json);
        bench.monitor.tick().await;
        let events = drain(&mut bench.events);
        let last = events.into_iter().rev().find_map(|event| match event {
            Event::Draft(Some(snapshot)) => Some(snapshot.pick_advice.clone()),
            _ => None,
        });
        last.expect("un instantané publié")
    };
    let shown = advice(Session::new("BAN_PICK"), &swaps).await.unwrap();
    assert_eq!((&*shown.side, shown.current), ("blue", 1));
    let best = shown.best.unwrap();
    assert_eq!(best.cell_id, i64::try_from(top).unwrap());
    // Plus d'échange d'ordre listé, puis mon pick verrouillé : plus de conseil.
    assert_eq!(advice(Session::new("BAN_PICK"), &json!([])).await, None);
    let locked = Session::new("BAN_PICK").picked([0]);
    assert_eq!(advice(locked, &swaps).await, None);
}

/// La partie en cours à `time` ; `swapped` échange les postes de deux cellules.
fn playing(time: f64, swapped: Option<(usize, usize)>) -> InGame {
    let roster = TEAMS.iter().enumerate().map(|(cell, (_, name, position))| {
        let position = match swapped {
            Some((a, b)) if cell == a => TEAMS[b].2,
            Some((a, b)) if cell == b => TEAMS[a].2,
            _ => position,
        };
        RosterEntry {
            champion: (*name).to_owned(),
            raw: (*name).to_owned(),
            team: if cell < 5 { "ORDER" } else { "CHAOS" }.to_owned(),
            position: position.to_owned(),
        }
    });
    InGame {
        state: LiveState::Live,
        game_time: time,
        p: None,
        delta: None,
        series: Vec::new(),
        objectives: Vec::new(),
        me: None,
        roster: roster.collect(),
    }
}

#[tokio::test]
async fn postes_corriges_en_partie_puis_revenus() {
    let mut bench = Bench::new().await.with_loadout_endpoints();
    let original = bench.finished().await;
    assert!(original.loadout.is_some());
    bench.lcu.take_writes();
    bench.lcu.phase("InProgress");
    let mut read = async |game: InGame| {
        bench.shared.ingame.send_replace(Some(game));
        bench.monitor.tick().await;
        drain(&mut bench.events)
    };

    // Nasus et Ahri ont échangé leurs postes : rien tant que le relevé n'est pas stable dix secondes.
    let swapped = Some((5, 7));
    for time in [1.0, 6.0] {
        assert!(finals(&read(playing(time, swapped)).await).is_empty());
    }
    let events = read(playing(11.0, swapped)).await;
    let alert = "Postes corrigés en partie : Nasus haut -> milieu, Ahri milieu -> haut";
    assert!(alerts(&events).contains(&alert), "{:?}", alerts(&events));
    let corrected = finals(&events).pop().unwrap();
    let reality = corrected.reality.clone().unwrap();
    assert_eq!(reality["state"], "corrected");
    assert_eq!(reality["checked"], 10);
    assert_eq!(
        reality["mismatches"][0],
        json!({"champion": "Nasus", "predicted": "haut", "real": "milieu"})
    );
    assert_eq!(reality["build"], true);
    assert_ne!(corrected.lines, original.lines);
    assert!(
        finals(&read(playing(30.0, swapped)).await).is_empty(),
        "une seule fois"
    );

    // Le relevé redevient celui de la draft : l'analyse d'origine revient.
    read(playing(31.0, None)).await;
    let mut back = finals(&read(playing(41.0, None)).await).pop().unwrap();
    assert_eq!(back.reality.take().unwrap()["state"], "ok");
    assert_eq!(back, original);
    assert!(bench.lcu.take_writes().is_empty(), "rien d'écrit en partie");
}

/// L'instantané publié par ce tour, s'il y en a un.
fn shown(events: &[Event]) -> Option<DraftSnapshot> {
    let mut drafts = events.iter().filter_map(|e| match e {
        Event::Draft(Some(snapshot)) => Some((**snapshot).clone()),
        _ => None,
    });
    drafts.next_back()
}

/// Poste et origine du poste d'un champion à l'écran.
fn lane_of(snapshot: &DraftSnapshot, champion: i64) -> (Option<Role>, Option<RoleSource>) {
    let mut players = snapshot.allies.iter().chain(&snapshot.enemies);
    let player = players.find(|p| i64::from(p.champion_id) == champion);
    let player = player.unwrap();
    (player.role, player.role_source)
}

fn id(champion: i64) -> ChampionId {
    ChampionId(u32::try_from(champion).unwrap())
}

#[tokio::test]
async fn poste_corrige_par_l_interface_applique_et_garde_jusqu_a_la_draft_suivante() {
    let mut bench = Bench::new().await;
    let session = Session::new("BAN_PICK").picked([5, 7]);
    let before = shown(&bench.tick(&session).await).unwrap();
    assert_eq!(
        lane_of(&before, NASUS),
        (Some(Role::Top), Some(RoleSource::Inferred))
    );

    let correction = Command::Role {
        champion: id(NASUS),
        lane: Role::Middle,
    };
    bench.shared.command(correction);
    let after = shown(&bench.tick(&session).await).expect("republié sans changement de draft");
    assert_eq!(
        lane_of(&after, NASUS),
        (Some(Role::Middle), Some(RoleSource::User))
    );
    assert_ne!(before.recommendations, after.recommendations, "reclassé");
    assert!(shown(&bench.tick(&session).await).is_none(), "une fois");

    // Un pick plus tard, la correction tient toujours.
    let later = shown(&bench.tick(&session.clone().picked([8])).await).unwrap();
    assert_eq!(lane_of(&later, NASUS).1, Some(RoleSource::User));

    // Un champion absent de la draft : ni effet, ni erreur.
    bench.shared.command(Command::Role {
        champion: id(OLAF),
        lane: Role::Top,
    });
    let events = bench.tick(&session.clone().picked([8])).await;
    assert!(events.is_empty(), "{events:?}");

    // Esquive : la correction, et un ordre déposé entre les deux drafts, sont oubliés.
    bench.lcu.phase("Lobby");
    bench.monitor.tick().await;
    bench.shared.command(correction);
    bench.lcu.phase("ChampSelect");
    let next = shown(&bench.tick(&session).await).unwrap();
    assert_eq!(lane_of(&next, NASUS).1, Some(RoleSource::Inferred));
}

#[tokio::test]
async fn page_choisie_a_la_main_jamais_ecrasee_puis_rendue_a_l_import() {
    let mut bench = Bench::new().await.with_loadout_endpoints();
    let locked = Session::new("BAN_PICK").picked([0]);
    bench.tick(&Session::new("BAN_PICK")).await;
    bench.shared.command(Command::ManualLoadout(true));
    bench.lcu.take_writes();
    bench.tick(&locked).await;
    bench.tick(&locked.clone().picked([5])).await;
    let runes = |writes: &[_]| bodies(writes, Method::Post, RUNES).len();
    assert_eq!(runes(&bench.lcu.take_writes()), 0);

    bench.shared.command(Command::ManualLoadout(false));
    bench.tick(&locked).await;
    assert_eq!(runes(&bench.lcu.take_writes()), 1, "l'import la refait");

    // L'envoi manuel : la page et les sorts seulement, celles du joueur intactes.
    let build = Build {
        primary_style: 8200,
        sub_style: 8400,
        perks: vec![8229, 8226, 8210, 8237, 8444, 8451],
        shards: vec![5005, 5001, 5001],
        item_blocks: Vec::new(),
        spells: [12, 4],
        games: 0,
        path_games: 0,
        skills: None,
        boots: Vec::new(),
        item_sets: Vec::new(),
    };
    let failures = write_page(&*bench.lcu, &build, "Malphite top").await;
    let writes = bench.lcu.take_writes();
    assert_eq!(
        bodies(&writes, Method::Post, RUNES)[0]["name"],
        "LS Malphite top"
    );
    assert!(bodies(&writes, Method::Put, SETS).is_empty());
    assert_eq!(
        failures,
        [],
        "Flash reste sur sa touche : déjà les sorts du joueur"
    );
}

#[tokio::test]
async fn strategie_changee_en_pleine_draft_reclasse_tout_de_suite() {
    let mut bench = Bench::new().await;
    let session = Session::new("BAN_PICK").picked([5]);
    let before = shown(&bench.tick(&session).await).unwrap();
    assert_eq!(before.strategy.as_deref(), Some("Arbre"));

    set_active_strategy(&bench.shared.db, "Simple")
        .await
        .unwrap();
    assert!(bench.tick(&session).await.is_empty(), "lue sur ordre");
    bench.shared.command(Command::Reload);
    let after = shown(&bench.tick(&session).await).unwrap();
    assert_eq!(after.strategy.as_deref(), Some("Simple"));

    // Le dernier état reste lisible par un écran ouvert après coup.
    let latest = bench.shared.latest();
    assert_eq!(latest.draft.as_deref(), Some(&after));
    bench.finished().await;
    assert!(bench.shared.latest().analysis.is_some());
    bench.lcu.phase("Lobby");
    for _ in 0..CHAMP_SELECT_EXIT_TICKS {
        bench.monitor.tick().await;
    }
    let latest = bench.shared.latest();
    assert!(latest.draft.is_none() && latest.analysis.is_none());
}

/// Les sondes des écrans relisent ces charges depuis le JSON du Python.
#[tokio::test]
async fn l_instantane_et_l_analyse_font_l_aller_retour_json() {
    let mut bench = Bench::new().await.with_loadout_endpoints();
    let session = Session::new("BAN_PICK").picked([0, 5, 6]);
    let snapshot = shown(&bench.tick(&session).await).unwrap();
    let json = serde_json::to_string(&snapshot).unwrap();
    assert_eq!(
        serde_json::from_str::<DraftSnapshot>(&json).unwrap(),
        snapshot
    );
    let analysis = bench.finished().await;
    let json = serde_json::to_string(&analysis).unwrap();
    assert_eq!(
        serde_json::from_str::<FinalAnalysis>(&json).unwrap(),
        analysis
    );
    let game = playing(12.5, None);
    let json = serde_json::to_string(&game).unwrap();
    assert_eq!(serde_json::from_str::<InGame>(&json).unwrap(), game);
}
