//! Régressions de la boucle du Live Coach.

#![allow(clippy::unwrap_used)]

mod common;

use std::sync::Arc;

use common::{
    CHAMP_SELECT, FakeLcu, FakePages, START_MS, alerts, drain, lolalytics_page, reference_db,
    rune_styles,
};
use ls_db::repo::settings::{SettingsRow, insert_settings};
use ls_domain::{ChampionId, Role};
use ls_draft::loadout::lolalytics::{pick_build, rune_trees};
use ls_lcu::Method;
use ls_live::{Clock, Event, Monitor, Shared};
use ls_scrape::qwik::parse_build_stats;
use serde_json::{Value, json};

const YORICK: i64 = 83;
const AATROX: i64 = 266;

/// Champ select où j'ai verrouillé Yorick en haut, face à `enemy`.
fn session(enemy: i64) -> Value {
    let positions = ["top", "jungle", "middle", "bottom", "utility"];
    let player = |cell: i64, champion: i64, position: &str| {
        json!({
            "cellId": cell, "championId": champion, "championPickIntent": 0,
            "assignedPosition": position, "spell1Id": 4, "spell2Id": 14,
        })
    };
    let mine = (0..5).zip(positions);
    let mine: Vec<Value> = mine
        .map(|(cell, position)| player(cell, if cell == 0 { YORICK } else { 0 }, position))
        .collect();
    let theirs = (5..10).map(|cell| player(cell, if cell == 5 { enemy } else { 0 }, ""));
    let pick = |cell: i64, champion: i64| {
        json!({
            "id": cell, "actorCellId": cell, "type": "pick", "championId": champion,
            "completed": champion != 0, "isInProgress": cell == 9,
        })
    };
    json!({
        "localPlayerCellId": 0,
        "timer": {"phase": "BAN_PICK", "adjustedTimeLeftInPhase": 20_000, "totalTimeInPhase": 30_000},
        "myTeam": mine,
        "theirTeam": theirs.collect::<Vec<_>>(),
        "actions": [[pick(0, YORICK)], [pick(5, enemy)], [pick(9, 0)]],
    })
}

/// 2026-12-18 : `OneTricks` a répondu 429 au verrouillage de Yorick. Rien n'a été écrit dans le client et
/// la partie s'est jouée avec une page de runes quelconque.
#[tokio::test]
async fn onetricks_refuse_la_build_vient_de_lolalytics() {
    let shared = Shared::new(reference_db().await, None, Clock::manual(START_MS));
    let mut events = shared.events();
    let lcu = Arc::new(FakeLcu::default());
    lcu.phase("ChampSelect");
    lcu.set("/lol-perks/v1/pages", json!([]));
    lcu.set("/lol-perks/v1/inventory", json!({"ownedPageCount": 2}));
    lcu.set("/lol-perks/v1/styles", rune_styles());
    let summoner = json!({"summonerId": 77});
    lcu.set("/lol-summoner/v1/current-summoner", summoner);
    let sets = "/lol-item-sets/v1/item-sets/77/sets";
    lcu.set(sets, json!({"itemSets": []}));
    let names = json!([{"id": 3078, "name": "Force de la trinité"}]);
    lcu.set("/lol-game-data/assets/v1/items.json", names);
    let source = Arc::new(FakePages::default());
    source.set_stats("yorick", None, &lolalytics_page("yorick"));
    let duel = lolalytics_page("yorick_vs_aatrox");
    source.set_stats("yorick", Some("aatrox"), &duel);
    let mut monitor = Monitor::new(shared, Arc::clone(&lcu), source, None);

    lcu.set(CHAMP_SELECT, session(AATROX));
    monitor.tick().await;

    let first = drain(&mut events);
    assert_eq!(alerts(&first), Vec::<&str>::new());
    let writes = lcu.take_writes();
    let body = |method: Method, path: &str| -> Value {
        let found = writes.iter().find(|w| w.0 == method && w.1 == path);
        found
            .unwrap_or_else(|| panic!("rien d'écrit sur {path}"))
            .2
            .clone()
            .unwrap()
    };
    let page = body(Method::Post, "/lol-perks/v1/pages");
    assert_eq!(page["name"], "LS Yorick top");
    // Conqueror : la rune du duel, pas celle de la page générale (Grasp).
    assert_eq!(page["selectedPerkIds"][0], 8010);
    assert_eq!(page["selectedPerkIds"].as_array().unwrap().len(), 9);
    let spells = body(Method::Patch, "/lol-champ-select/v1/session/my-selection");
    assert_eq!(spells, json!({"spell1Id": 4, "spell2Id": 14}));
    let sets = body(Method::Put, sets);
    assert_eq!(sets["itemSets"].as_array().unwrap().len(), 3);
    assert_eq!(
        sets["itemSets"][0]["title"],
        "LS Yorick top 1 Force de la trinité"
    );
    // L'écran la montre au tour suivant, avec sa source.
    monitor.tick().await;
    let shown = drain(&mut events).iter().find_map(|event| match event {
        Event::Draft(Some(snapshot)) => snapshot.loadout.clone(),
        _ => None,
    });
    assert_eq!(shown.unwrap()["source"], "lolalytics");
}

/// Relecture du 2026-12-19 : une page sans bottes terminées ni départ faisait perdre toute la build,
/// runes et sorts compris.
#[test]
fn sans_bottes_ni_depart_le_reste_de_la_build_est_garde() {
    let trees = rune_trees(rune_styles().as_array().unwrap());
    let html = lolalytics_page("yorick");
    let full = parse_build_stats(&html, ChampionId(83), Role::Top, None).unwrap();
    let mut bare = full.clone();
    bare.boots = vec![(1001, 900), (9999, 100)];
    bare.starts.clear();
    bare.cores.clear();

    let full = pick_build(&full, &trees).unwrap();
    let build = pick_build(&bare, &trees).unwrap();
    assert_eq!((&build.perks, build.spells), (&full.perks, full.spells));
    assert_eq!(build.item_sets.len(), full.item_sets.len());
    let titles: Vec<&str> = build
        .item_blocks
        .iter()
        .map(|(title, _)| title.as_str())
        .collect();
    assert_eq!(titles, ["Core", "Situationnels"]);
    assert_eq!(build.item_blocks[0].1, [build.item_sets[0].first_item]);
}

/// Relecture du 2026-12-19 : l'écran gardait « Build non importée » après un essai réussi.
#[tokio::test]
async fn une_build_ecrite_apres_un_echec_remplace_l_alerte() {
    let shared = Shared::new(reference_db().await, None, Clock::manual(START_MS));
    let mut events = shared.events();
    let lcu = Arc::new(FakeLcu::default());
    lcu.phase("ChampSelect");
    lcu.set("/lol-perks/v1/pages", json!([]));
    lcu.set("/lol-perks/v1/inventory", json!({"ownedPageCount": 2}));
    lcu.set("/lol-perks/v1/styles", rune_styles());
    let summoner = json!({"summonerId": 77});
    lcu.set("/lol-summoner/v1/current-summoner", summoner);
    let sets = "/lol-item-sets/v1/item-sets/77/sets";
    lcu.set(sets, json!({"itemSets": []}));
    let source = Arc::new(FakePages::default());
    let mut monitor = Monitor::new(shared, Arc::clone(&lcu), Arc::clone(&source), None);

    // Aucun site ne répond au verrouillage.
    lcu.set(CHAMP_SELECT, session(0));
    monitor.tick().await;
    let first = drain(&mut events);
    assert!(alerts(&first)[0].starts_with("Build non importée pour Yorick top"));

    // Le vis-à-vis arrive, LoLalytics répond.
    source.set_stats("yorick", None, &lolalytics_page("yorick"));
    let duel = lolalytics_page("yorick_vs_aatrox");
    source.set_stats("yorick", Some("aatrox"), &duel);
    lcu.set(CHAMP_SELECT, session(AATROX));
    monitor.tick().await;
    let second = drain(&mut events);
    assert_eq!(
        alerts(&second),
        ["Build finalement importée pour Yorick top"]
    );
}

/// 2026-12-19 : les builds du repli se lisent en Maître+, quel que soit le palier des données de draft.
#[tokio::test]
async fn le_palier_des_donnees_ne_change_pas_celui_des_builds() {
    let db = reference_db().await;
    let mut tx = db.begin().await.unwrap();
    let settings = SettingsRow {
        id: 1,
        auto_hover: None,
        auto_accept_queue: None,
        auto_ban_hover: None,
        active_pool_id: None,
        motion: None,
        active_strategy: None,
        meta_role: None,
        scrape_tier: Some("diamond_plus".to_owned()),
    };
    insert_settings(&mut tx, &settings).await.unwrap();
    tx.commit().await.unwrap();
    let shared = Shared::new(db, None, Clock::manual(START_MS));
    let lcu = Arc::new(FakeLcu::default());
    lcu.phase("ChampSelect");
    lcu.set("/lol-perks/v1/styles", rune_styles());
    lcu.set(CHAMP_SELECT, session(AATROX));
    let source = Arc::new(FakePages::default());
    let mut monitor = Monitor::new(shared, lcu, Arc::clone(&source), None);

    monitor.tick().await;

    assert_eq!(*source.tier.lock().unwrap(), "master_plus");
}
