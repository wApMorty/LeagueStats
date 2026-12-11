//! Ordre de pick conseillé sur les matrices de blindabilité (SPEC-51, `analysis/pick_order.py`).
//!
//! Un pick du poste `r` rapporte `sqrt(Σ M[r][e]² pour les postes e déjà pickés par l'adversaire +
//! Σ S[r][a]² pour les postes a déjà pickés par son propre camp)`, `M` et `S` étant les matrices de
//! [`compute_blindability`](crate::blindability::compute_blindability) en points de winrate. Blue
//! maximise la somme des gains de son camp moins celle de red, red la minimise ; la séquence de pick
//! est fixée par la draft classée.
//!
//! Programmation dynamique sur les postes déjà pickés de chaque côté (32 × 32 états). Égalité de
//! valeur : le premier poste de [`Role::ALL`] gagne.

use std::collections::HashMap;

use ls_domain::Role;
use serde_json::Value;

use crate::blindability::RoleMatrix;
use crate::stats::py_sum;

/// Règle de la draft classée (`B` = blue, `R` = red) : 5 picks par côté, pas de bans pris en compte.
pub const PICK_SEQUENCE: &str = "BRRBBRRBBR";

/// Camp d'un pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Camp bleu.
    Blue,
    /// Camp rouge.
    Red,
}

impl Side {
    /// Chaîne du camp, telle que stockée (`"blue"` ou `"red"`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Side::Blue => "blue",
            Side::Red => "red",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "blue" => Some(Side::Blue),
            "red" => Some(Side::Red),
            _ => None,
        }
    }
}

/// Un pick de la ligne principale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    /// Rang du pick, de 1 à 10.
    pub slot: usize,
    /// Camp qui pick.
    pub side: Side,
    /// Poste pické.
    pub lane: Role,
}

/// Postes déjà pickés d'un camp, en masque de bits (bit `i` = `Role::ALL[i]`).
type Mask = u8;

/// État de la programmation dynamique : tour, postes de blue, postes de red.
type State = (usize, Mask, Mask);

/// Valeur future depuis un état, poste du meilleur coup et masques suivants.
type Best = (f64, Option<usize>, Mask, Mask);

fn is_blue(turn: usize) -> bool {
    PICK_SEQUENCE.as_bytes()[turn] == b'B'
}

/// `M[lane][other]`, 0 si la case est absente.
fn cell(matrix: &RoleMatrix, lane: Role, other: Role) -> f64 {
    matrix
        .get(&lane)
        .and_then(|row| row.get(&other))
        .copied()
        .unwrap_or(0.0)
}

/// Gain d'un pick du poste `lane` : racine de la somme des carrés des cases des postes adverses
/// (matchups) et alliés (synergies) déjà pickés.
fn gain(
    matchups: &RoleMatrix,
    synergies: &RoleMatrix,
    lane: usize,
    mine: Mask,
    theirs: Mask,
) -> f64 {
    let roles = |mask: Mask| {
        Role::ALL
            .into_iter()
            .enumerate()
            .filter(move |&(i, _)| mask & (1 << i) != 0)
            .map(|(_, role)| role)
    };
    let lane = Role::ALL[lane];
    let mut total = py_sum(roles(theirs).map(|e| cell(matchups, lane, e).powf(2.0)));
    total += py_sum(roles(mine).map(|a| cell(synergies, lane, a).powf(2.0)));
    total.sqrt()
}

fn best(
    memo: &mut HashMap<State, Best>,
    matchups: &RoleMatrix,
    synergies: &RoleMatrix,
    state: State,
) -> Best {
    let (turn, blue, red) = state;
    if turn == PICK_SEQUENCE.len() {
        return (0.0, None, blue, red);
    }
    if let Some(&known) = memo.get(&state) {
        return known;
    }
    let blue_turn = is_blue(turn);
    let (mine, theirs) = if blue_turn { (blue, red) } else { (red, blue) };
    let sign = if blue_turn { 1.0 } else { -1.0 };
    let mut chosen: Option<Best> = None;
    for lane in 0..Role::ALL.len() {
        if mine & (1 << lane) != 0 {
            continue;
        }
        let taken = mine | (1 << lane);
        let (next_blue, next_red) = if blue_turn {
            (taken, theirs)
        } else {
            (theirs, taken)
        };
        let signed = sign * gain(matchups, synergies, lane, mine, theirs);
        let value = signed + best(memo, matchups, synergies, (turn + 1, next_blue, next_red)).0;
        // Égalité : le premier poste rencontré reste (`max`/`min` du Python).
        let better = chosen.is_none_or(|(current, ..)| {
            if blue_turn {
                value > current
            } else {
                value < current
            }
        });
        if better {
            chosen = Some((value, Some(lane), next_blue, next_red));
        }
    }
    let result = chosen.unwrap_or((0.0, None, blue, red));
    memo.insert(state, result);
    result
}

/// Ligne principale de pick (10 picks) qui maximise l'avantage de blue (`pick_order`).
///
/// `matchups` : matrice des postes adverses ; `synergies` : celle des postes alliés, case absente
/// = 0. Vide si `matchups` est vide.
#[must_use]
pub fn pick_order(matchups: &RoleMatrix, synergies: &RoleMatrix) -> Vec<Pick> {
    if matchups.is_empty() {
        return Vec::new();
    }
    let mut memo = HashMap::new();
    let (mut blue, mut red): (Mask, Mask) = (0, 0);
    let mut picks = Vec::with_capacity(PICK_SEQUENCE.len());
    for turn in 0..PICK_SEQUENCE.len() {
        let (_, lane, next_blue, next_red) =
            best(&mut memo, matchups, synergies, (turn, blue, red));
        let Some(lane) = lane else {
            return Vec::new();
        };
        (blue, red) = (next_blue, next_red);
        picks.push(Pick {
            slot: turn + 1,
            side: if is_blue(turn) { Side::Blue } else { Side::Red },
            lane: Role::ALL[lane],
        });
    }
    picks
}

/// Sérialise une ligne de picks pour `derived_values` : `[["blue", "jungle"], …]`, séparateurs de
/// `json.dumps` (`to_meta`).
#[must_use]
pub fn to_meta(line: &[Pick]) -> String {
    let pairs: Vec<String> = line
        .iter()
        .map(|p| format!("[\"{}\", \"{}\"]", p.side.as_str(), p.lane.as_str()))
        .collect();
    format!("[{}]", pairs.join(", "))
}

/// Relit une ligne écrite par [`to_meta`] (`from_meta`). Vide si la valeur est absente, illisible,
/// ne compte pas 10 paires, ou contient un côté hors `blue`/`red` ou un poste inconnu.
#[must_use]
pub fn from_meta(value: Option<&str>) -> Vec<Pick> {
    let Some(text) = value else {
        return Vec::new();
    };
    let Ok(Value::Array(pairs)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    if pairs.len() != PICK_SEQUENCE.len() {
        return Vec::new();
    }
    let mut picks = Vec::with_capacity(pairs.len());
    for (index, pair) in pairs.iter().enumerate() {
        let parsed = match pair.as_array().map(Vec::as_slice) {
            Some([Value::String(side), Value::String(lane)]) => {
                Side::parse(side).zip(lane.parse::<Role>().ok())
            }
            _ => None,
        };
        let Some((side, lane)) = parsed else {
            return Vec::new();
        };
        picks.push(Pick {
            slot: index + 1,
            side,
            lane,
        });
    }
    picks
}
