//! Décodage des pages de build (bloc `qwik/json`) et du référentiel `DDragon`, sur les fixtures
//! relevées le 2026-12-10 et sur des pages synthétiques.

#![allow(clippy::unwrap_used)]

use ls_domain::{ChampionId, Role};
use ls_scrape::ScrapeError;
use ls_scrape::ddragon::parse_ddragon;
use ls_scrape::qwik::{Stat, parse_build_page};
use serde_json::{Value, json};

const MALPHITE_HTML: &str = include_str!("fixtures/malphite_top.html");
const DDRAGON_CHAMPIONS: &str = include_str!("fixtures/ddragon_champion.json");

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
