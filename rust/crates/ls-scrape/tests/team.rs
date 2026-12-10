//! Décodage de `build-team` et synergies, sur la fixture relevée le 2026-12-10 et sur des
//! réponses synthétiques.

#![allow(clippy::unwrap_used)]

use std::collections::HashSet;

use ls_domain::ChampionId;
use ls_scrape::ScrapeError;
use ls_scrape::qwik::Stat;
use ls_scrape::rules::synergies_for;
use ls_scrape::team::parse_team;
use serde_json::Value;

const TEAM_JSON: &str = include_str!("fixtures/malphite_top_team.json");

fn stat(id: u32, pickrate: f64, games: i64) -> Stat {
    Stat {
        id: ChampionId(id),
        winrate: 50.0,
        delta1: 0.0,
        delta2: 0.0,
        pickrate,
        games,
    }
}

fn decode_err(result: Result<[Vec<Stat>; 5], ScrapeError>) -> String {
    match result {
        Err(ScrapeError::Decode(message)) => message,
        other => panic!("erreur de décodage attendue, reçu {other:?}"),
    }
}

#[test]
fn parse_team_fixture_postes_et_lignes() {
    let team = parse_team(TEAM_JSON).unwrap();
    let counts: Vec<usize> = team.iter().map(Vec::len).collect();
    assert_eq!(
        counts,
        vec![0, 111, 160, 134, 152],
        "top absent de la fixture"
    );
    assert_eq!(
        team[1][0],
        Stat {
            id: ChampionId(64),
            winrate: 52.38,
            delta1: 0.02,
            delta2: -0.01,
            pickrate: 7.15,
            games: 2293,
        }
    );
}

#[test]
fn parse_team_valid_faux_ou_absent_refuse() {
    let faux = TEAM_JSON.replace(r#""valid":true"#, r#""valid":false"#);
    assert!(decode_err(parse_team(&faux)).contains("response.valid"));
    let absent = TEAM_JSON.replace(r#""valid":true,"#, "");
    assert!(decode_err(parse_team(&absent)).contains("response.valid"));
}

#[test]
fn parse_team_poste_inconnu_nomme() {
    let json = r#"{"response":{"valid":true},"team_h":["id","wr","d1","d2","pr","n"],
        "team":{"flex":[[1,50,0,0,1,10]]}}"#;
    assert!(decode_err(parse_team(json)).contains("flex"));
}

#[test]
fn parse_team_colonnes_permutees() {
    let json = r#"{"response":{"valid":true},"team_h":["n","pr","d2","d1","wr","id"],
        "team":{"jungle":[[10,1.5,-0.5,0.25,2.0,64]]}}"#;
    let team = parse_team(json).unwrap();
    assert_eq!(
        team[1],
        vec![Stat {
            id: ChampionId(64),
            winrate: 2.0,
            delta1: 0.25,
            delta2: -0.5,
            pickrate: 1.5,
            games: 10,
        }]
    );
}

#[test]
fn parse_team_colonne_pr_absente_nommee() {
    let json = r#"{"response":{"valid":true},"team_h":["id","wr","d1","d2","n"],
        "team":{"jungle":[]}}"#;
    assert!(decode_err(parse_team(json)).contains("pr"));
}

#[test]
fn synergies_for_fixture_un_par_allie_au_seuil() {
    let team = parse_team(TEAM_JSON).unwrap();
    let raw: Value = serde_json::from_str(TEAM_JSON).unwrap();
    let mut expected = HashSet::new();
    for rows in raw["team"].as_object().unwrap().values() {
        for row in rows.as_array().unwrap() {
            if row[4].as_f64().unwrap() >= 0.5 {
                expected.insert(u32::try_from(row[0].as_u64().unwrap()).unwrap());
            }
        }
    }
    assert!(!expected.is_empty());

    let synergies = synergies_for(&team, 0.5);
    let ids: HashSet<u32> = synergies.iter().map(|s| s.id.0).collect();
    assert_eq!(synergies.len(), ids.len(), "aucun doublon d'id");
    assert_eq!(ids, expected);
}

#[test]
fn synergies_for_doublon_entre_postes_garde_le_plus_joue() {
    let team: [Vec<Stat>; 5] = [
        Vec::new(),
        vec![stat(5, 1.0, 10)],
        vec![stat(5, 1.0, 20)],
        Vec::new(),
        Vec::new(),
    ];
    assert_eq!(synergies_for(&team, 0.5), vec![stat(5, 1.0, 20)]);
}

#[test]
fn synergies_for_filtre_le_pickrate_avant_la_regle() {
    let team: [Vec<Stat>; 5] = [
        vec![stat(5, 0.2, 900)],
        vec![stat(5, 3.0, 50), stat(6, 0.1, 80)],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    ];
    assert_eq!(synergies_for(&team, 0.5), vec![stat(5, 3.0, 50)]);
}
