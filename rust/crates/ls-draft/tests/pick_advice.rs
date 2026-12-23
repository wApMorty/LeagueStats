//! Conseil d'échange de place (`specs/echange-de-place-equipe/`) : quel allié, quand garder sa place, et ce
//! que vaut une demande reçue. Matrices du scrape du 18 décembre 2026.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use ls_domain::Role::{self, Bottom, Jungle, Middle, Support, Top};
use ls_draft::pick_advice::{PlaceAdvice, place_advice};
use ls_draft::state::Swap;
use ls_model::blindability::RoleMatrix;

const BLUE: [u32; 5] = [1, 4, 5, 8, 9];
const RED: [u32; 5] = [2, 3, 6, 7, 10];

fn matrices() -> (RoleMatrix, RoleMatrix) {
    let raw = include_str!("../../ls-model/tests/fixtures/role_matrices_2026-12-18.json");
    let value: serde_json::Value = serde_json::from_str(raw).unwrap();
    let read = |key: &str| serde_json::from_value(value[key].clone()).unwrap();
    (read("matchups"), read("synergies"))
}

/// Une équipe : la cellule d'un poste est son rang dans `Role::ALL`, jamais son rang de pick.
struct Team {
    ranks: BTreeMap<i64, u32>,
    lanes: BTreeMap<i64, Role>,
}

fn cell(lane: Role) -> i64 {
    i64::try_from(Role::ALL.iter().position(|&r| r == lane).unwrap()).unwrap()
}

/// `lanes` : les postes dans l'ordre des picks de l'équipe, aux rangs `slots`.
fn team(slots: [u32; 5], lanes: [Role; 5]) -> Team {
    Team {
        ranks: lanes.iter().map(|&l| cell(l)).zip(slots).collect(),
        lanes: lanes.iter().map(|&l| (cell(l), l)).collect(),
    }
}

fn swap(lane: Role, state: &str) -> Swap {
    Swap {
        kind: "pick_order".to_owned(),
        id: Some(cell(lane)),
        cell_id: Some(cell(lane)),
        state: state.to_owned(),
    }
}

fn advise(team: &Team, me: Role, swaps: &[Swap]) -> Option<PlaceAdvice> {
    let (matchups, synergies) = matrices();
    place_advice(
        &matchups,
        &synergies,
        Some(cell(me)),
        &team.lanes,
        &team.ranks,
        swaps,
    )
}

/// Tous les alliés de `me` disponibles.
fn all_open(me: Role) -> Vec<Swap> {
    let others = Role::ALL.into_iter().filter(|&lane| lane != me);
    others.map(|lane| swap(lane, "AVAILABLE")).collect()
}

/// L'allié conseillé, son rang et l'état de l'échange.
fn best(advice: Option<PlaceAdvice>) -> Option<(i64, u32, String)> {
    let best = advice.unwrap().best?;
    Some((best.cell_id, best.rank, best.state))
}

#[test]
fn le_meme_tour_n_est_jamais_conseille() {
    for (slots, pairs) in [(BLUE, [(1, 2), (3, 4)]), (RED, [(0, 1), (2, 3)])] {
        for (a, b) in pairs {
            for shift in 0..5 {
                let mut lanes = Role::ALL;
                lanes.rotate_left(shift);
                let team = team(slots, lanes);
                for (me, ally) in [(a, b), (b, a)] {
                    let swaps = [swap(lanes[ally], "AVAILABLE")];
                    assert_eq!(best(advise(&team, lanes[me], &swaps)), None);
                    // Même parmi tous les alliés, celui du même tour n'est jamais retenu.
                    let chosen = best(advise(&team, lanes[me], &all_open(lanes[me])));
                    assert_ne!(chosen.map(|(id, ..)| id), Some(cell(lanes[ally])));
                }
            }
        }
    }
}

#[test]
fn top_premier_pick_demande_a_l_adc_puis_a_la_jungle() {
    let team = team(BLUE, [Top, Bottom, Support, Jungle, Middle]);
    let advice = advise(&team, Top, &all_open(Top)).unwrap();
    assert_eq!(
        (&*advice.lane, &*advice.side, advice.current),
        ("top", "blue", 1)
    );
    assert_eq!(advice.best.as_ref().unwrap().lane, "bottom");
    let available = "AVAILABLE".to_owned();
    assert_eq!(
        best(Some(advice)),
        Some((cell(Bottom), 4, available.clone()))
    );

    let mut swaps = all_open(Top);
    swaps.retain(|s| s.cell_id != Some(cell(Bottom)));
    swaps.push(swap(Bottom, "INVALID"));
    assert_eq!(
        best(advise(&team, Top, &swaps)),
        Some((cell(Jungle), 8, available))
    );
    // Le mid (+0,02) reste sous le seuil, même seul.
    assert_eq!(best(advise(&team, Top, &[swap(Middle, "AVAILABLE")])), None);
}

#[test]
fn top_en_8_garde_sa_place() {
    let team = team(BLUE, [Bottom, Support, Jungle, Top, Middle]);
    let advice = advise(&team, Top, &all_open(Top)).unwrap();
    assert_eq!((advice.current, advice.best), (8, None));
}

#[test]
fn un_echange_en_cours_reste_le_conseil() {
    let team = team(BLUE, [Top, Bottom, Support, Jungle, Middle]);
    for state in ["SENT", "RECEIVED"] {
        let mut swaps = all_open(Top);
        swaps.retain(|s| s.cell_id != Some(cell(Bottom)));
        swaps.push(swap(Bottom, state));
        let chosen = best(advise(&team, Top, &swaps));
        assert_eq!(chosen, Some((cell(Bottom), 4, state.to_owned())));
    }
}

#[test]
fn une_demande_recue_dit_ce_qu_elle_change_pour_l_equipe() {
    let received = |team: &Team, me, ally| {
        let advice = advise(team, me, &[swap(ally, "RECEIVED")]).unwrap();
        advice.request_effects.get(&cell(ally)).cloned()
    };
    let first = team(BLUE, [Top, Bottom, Support, Jungle, Middle]);
    assert_eq!(received(&first, Top, Bottom).as_deref(), Some("gain"));
    assert_eq!(received(&first, Top, Middle), None);
    let late = team(BLUE, [Bottom, Support, Jungle, Top, Middle]);
    assert_eq!(received(&late, Top, Bottom).as_deref(), Some("loss"));
    assert_eq!(received(&late, Top, Middle).as_deref(), Some("same_turn"));
    // Une demande que j'envoie n'est pas une demande reçue.
    let sent = advise(&late, Top, &[swap(Bottom, "SENT")]).unwrap();
    assert!(sent.request_effects.is_empty());
}

#[test]
fn sans_de_quoi_calculer_pas_de_conseil() {
    let swaps = all_open(Top);
    let full = || team(BLUE, [Top, Bottom, Support, Jungle, Middle]);
    let empty = RoleMatrix::new();
    let team = full();
    let none = place_advice(&empty, &empty, Some(0), &team.lanes, &team.ranks, &swaps);
    assert_eq!(none, None);

    // Mon poste, ou celui d'un allié, inconnu.
    for lane in [Top, Support] {
        let mut team = full();
        team.lanes.remove(&cell(lane));
        assert_eq!(advise(&team, Top, &swaps), None);
    }
    // Deux alliés au même poste.
    let mut team = full();
    team.lanes.insert(cell(Middle), Jungle);
    assert_eq!(advise(&team, Top, &swaps), None);
    // Rangs incomplets, ou qui ne sont pas ceux d'un camp.
    let mut team = full();
    team.ranks.remove(&cell(Support));
    assert_eq!(advise(&team, Top, &swaps), None);
    let mut team = full();
    team.ranks.insert(cell(Middle), 10);
    assert_eq!(advise(&team, Top, &swaps), None);
    // Une cellule inconnue ou absente dans les échanges ne gêne pas.
    let mut odd = swap(Bottom, "AVAILABLE");
    odd.cell_id = None;
    let mut lost = swap(Bottom, "RECEIVED");
    lost.cell_id = Some(99);
    assert_eq!(best(advise(&full(), Top, &[odd, lost])), None);
}
