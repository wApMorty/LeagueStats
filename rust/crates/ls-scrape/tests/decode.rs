//! Décodage des pages de build (bloc `qwik/json`) et du référentiel `DDragon`, sur les fixtures
//! relevées le 2026-12-10 et sur des pages synthétiques.

#![allow(clippy::unwrap_used)]

use ls_domain::{ChampionId, Role};
use ls_scrape::ScrapeError;
use ls_scrape::ddragon::parse_ddragon;
use ls_scrape::qwik::{Stat, parse_build_page, parse_build_stats};
use serde_json::{Value, json};

const MALPHITE_HTML: &str = include_str!("fixtures/malphite_top.html");
const DDRAGON_CHAMPIONS: &str = include_str!("fixtures/ddragon_champion.json");
const YORICK_HTML: &str = include_str!("fixtures/lolalytics_yorick.html");
const YORICK_VS_AATROX_HTML: &str = include_str!("fixtures/lolalytics_yorick_vs_aatrox.html");

const YORICK: ChampionId = ChampionId(83);
const AATROX: ChampionId = ChampionId(266);

/// Référence Qwik (index base 36) vers l'entrée `index` de `objs`.
fn b36(mut index: usize) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(DIGITS[index % 36]);
        index /= 36;
        if index == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

/// Constructeur de `objs` : chaque ajout renvoie la référence de la nouvelle entrée.
#[derive(Default)]
struct Objs(Vec<Value>);

impl Objs {
    fn add(&mut self, value: Value) -> Value {
        self.0.push(value);
        json!(b36(self.0.len() - 1))
    }
}

/// Page synthétique : champion 54 au poste top, colonnes `headers`, `top_rows` au poste top
/// (une cellule par colonne, en nombres), autres postes absents.
fn synthetic_html(headers: &[&str], top_rows: &[Vec<Value>]) -> String {
    let mut o = Objs::default();
    let cid = o.add(json!(54));
    let lane = o.add(json!("top"));
    let header = o.add(json!({"cid": cid, "lane": lane, "defaultLane": lane}));
    let mut shares = serde_json::Map::new();
    for (role, share) in ["top", "jungle", "middle", "bottom", "support"]
        .into_iter()
        .zip([85.5, 6.2, 6.7, 0.2, 1.4])
    {
        shares.insert(role.to_string(), o.add(json!(share)));
    }
    let lanes = o.add(Value::Object(shares));
    let nav = o.add(json!({"lanes": lanes}));
    let mut names = Vec::new();
    for header_name in headers {
        names.push(o.add(json!(header_name)));
    }
    let enemy_h = o.add(Value::Array(names));
    let mut rows = Vec::new();
    for cells in top_rows {
        let mut refs = Vec::new();
        for cell in cells {
            refs.push(o.add(cell.clone()));
        }
        rows.push(o.add(Value::Array(refs)));
    }
    let top = o.add(Value::Array(rows));
    let enemy = o.add(json!({"top": top}));
    o.0.push(json!({
        "header": header,
        "nav": nav,
        "enemy_h": enemy_h,
        "enemy": enemy,
    }));
    let state = json!({"refs": {}, "objs": o.0});
    format!(r#"<html><body><script type="qwik/json">{state}</script></body></html>"#)
}

#[test]
fn fixture_malphite_top_decode_la_page() {
    let page = parse_build_page(MALPHITE_HTML).unwrap();
    assert_eq!(page.champion_id, ChampionId(54));
    assert_eq!(page.lane, Role::Top);
    assert_eq!(page.default_lane, Role::Top);
    assert_eq!(
        page.lane_shares,
        vec![
            (Role::Top, 85.5),
            (Role::Jungle, 6.2),
            (Role::Middle, 6.7),
            (Role::Bottom, 0.2),
            (Role::Support, 1.4),
        ]
    );
    let lengths = page.enemies.each_ref().map(Vec::len);
    assert_eq!(lengths, [164, 115, 161, 133, 150]);
    assert_eq!(
        page.enemies[0][0],
        Stat {
            id: ChampionId(126),
            winrate: 57.58,
            delta1: 7.59,
            delta2: 1.77,
            pickrate: 7.67,
            games: 2459,
        }
    );
}

#[test]
fn colonnes_permutees_dans_enemy_h() {
    let headers = ["wr", "id", "n", "pr", "d1", "d2"];
    let rows = [vec![
        json!(57.58),
        json!(126),
        json!(2459),
        json!(7.67),
        json!(7.59),
        json!(1.77),
    ]];
    let page = parse_build_page(&synthetic_html(&headers, &rows)).unwrap();
    assert_eq!(
        page.enemies[0],
        vec![Stat {
            id: ChampionId(126),
            winrate: 57.58,
            delta1: 7.59,
            delta2: 1.77,
            pickrate: 7.67,
            games: 2459,
        }]
    );
    assert!(page.enemies[1].is_empty(), "poste absent : liste vide");
}

#[test]
fn colonne_pr_absente_est_nommee() {
    let headers = ["id", "wr", "d1", "d2", "n"];
    let rows = [vec![
        json!(126),
        json!(57.58),
        json!(7.59),
        json!(1.77),
        json!(2459),
    ]];
    let err = parse_build_page(&synthetic_html(&headers, &rows)).unwrap_err();
    assert!(
        matches!(err, ScrapeError::Decode(ref m) if m.contains("pr")),
        "{err}"
    );
}

#[test]
fn bloc_qwik_absent_est_une_erreur_de_decodage() {
    let err = parse_build_page("<html><body></body></html>").unwrap_err();
    assert!(
        matches!(err, ScrapeError::Decode(ref m) if m.contains("qwik/json absent")),
        "{err}"
    );
}

#[test]
fn ddragon_fixture_donne_wukong_a_62() {
    let rows = parse_ddragon(DDRAGON_CHAMPIONS).unwrap();
    assert_eq!(rows.len(), 3);
    let wukong = rows.iter().find(|row| row.slug == "MonkeyKing").unwrap();
    assert_eq!(wukong.id, 62);
}

// ---------- pick rates de la build (repli du Live Coach) ----------

/// Parties d'une option ; panique si elle n'est pas publiée.
fn count<K: PartialEq>(options: &[(K, i64)], wanted: &K) -> i64 {
    options.iter().find(|(known, _)| known == wanted).unwrap().1
}

#[test]
fn pick_rates_de_la_page_generale() {
    let stats = parse_build_stats(YORICK_HTML, YORICK, Role::Top, None).unwrap();
    assert_eq!((stats.champion, stats.lane), (YORICK, Role::Top));
    assert_eq!((stats.versus, stats.games), (None, 77_893));
    // Grasp, puis une même rune en arbre principal et en arbre secondaire.
    assert_eq!(count(&stats.primary, &8437), 37_252);
    assert_eq!(count(&stats.primary, &8009), 8_203);
    assert_eq!(count(&stats.secondary, &8009), 25_600);
    // Un même fragment selon sa rangée : offensive ou flexible.
    assert_eq!(count(&stats.shards, &5008), 9_807);
    assert_eq!(count(&stats.flex_shards, &5008), 69_007);
    assert_eq!(count(&stats.shards, &5001), 58_917);
    // Les fragments ne se mêlent pas aux runes, une option jamais prise n'est pas gardée.
    assert!(
        stats
            .primary
            .iter()
            .all(|(id, games)| *id >= 8000 && *games > 0)
    );
    assert_eq!(count(&stats.spells, &[4, 12]), 40_067);
    assert_eq!(count(&stats.skills, &"QEW".to_owned()), 64_582);
    assert_eq!(count(&stats.levels, &"132114131343322".to_owned()), 37_265);
    assert_eq!(count(&stats.starts, &vec![1054, 2003]), 38_931);
    assert_eq!(count(&stats.boots, &3047), 42_069);
    assert_eq!(count(&stats.items[0], &3078), 42_642);
    assert_eq!(count(&stats.items[2], &6694), 6_148);
    assert_eq!(count(&stats.cores, &vec![3078, 3047, 3161]), 3_930);
}

#[test]
fn pick_rates_de_la_page_du_duel() {
    let stats = parse_build_stats(YORICK_VS_AATROX_HTML, YORICK, Role::Top, Some(AATROX)).unwrap();
    assert_eq!((stats.versus, stats.games), (Some(AATROX), 2_534));
    assert_eq!(count(&stats.primary, &8010), 852);
    assert_eq!(count(&stats.spells, &[4, 14]), 1_028);
    // Les combinaisons de core ne sont pas publiées au duel.
    assert!(stats.cores.is_empty());
}

#[test]
fn une_page_qui_n_est_pas_celle_demandee_est_refusee() {
    let refused = |html, champion, lane, versus| {
        let error = parse_build_stats(html, champion, lane, versus).unwrap_err();
        assert!(matches!(error, ScrapeError::Decode(_)), "{error}");
    };
    refused(YORICK_HTML, AATROX, Role::Top, None);
    refused(YORICK_HTML, YORICK, Role::Jungle, None);
    // La page générale à la place du duel, et l'inverse ; puis un autre adversaire.
    refused(YORICK_HTML, YORICK, Role::Top, Some(AATROX));
    refused(YORICK_VS_AATROX_HTML, YORICK, Role::Top, None);
    refused(
        YORICK_VS_AATROX_HTML,
        YORICK,
        Role::Top,
        Some(ChampionId(54)),
    );
    refused("<html></html>", YORICK, Role::Top, None);
}

#[test]
fn les_six_pages_de_reference_se_lisent() {
    let pages = [
        (YORICK_HTML, 83, None, 77_893),
        (YORICK_VS_AATROX_HTML, 83, Some(266), 2_534),
        (
            include_str!("fixtures/lolalytics_ambessa.html"),
            799,
            None,
            105_667,
        ),
        (
            include_str!("fixtures/lolalytics_ambessa_vs_renekton.html"),
            799,
            Some(58),
            7_384,
        ),
        (
            include_str!("fixtures/lolalytics_olaf.html"),
            2,
            None,
            85_756,
        ),
        (
            include_str!("fixtures/lolalytics_olaf_vs_malphite.html"),
            2,
            Some(54),
            1_922,
        ),
    ];
    for (html, champion, versus, games) in pages {
        let versus = versus.map(ChampionId);
        let stats = parse_build_stats(html, ChampionId(champion), Role::Top, versus).unwrap();
        assert_eq!(stats.games, games, "{champion} {versus:?}");
        assert!(!stats.secondary.is_empty() && !stats.starts.is_empty());
    }
}
