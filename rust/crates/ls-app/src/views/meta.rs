//! Écran Méta du poste (`meta_view` de `src/client/meta_poste.py`) : les matrices de dépendance entre
//! postes, l'histogramme des tirages du poste, la ligne de pick conseillée. Le panneau latéral est celui de
//! [`super::meta_aside`].
//!
//! Vue pure : elle se teste sans base. Les champions du pool se comparent par identifiant, là où le Python
//! compare les noms sans casse.

use std::collections::HashSet;

use ls_domain::config::analysis::POOL_GEN_DEFAULT_SIZE;
use ls_domain::config::client::{BLINDABILITE_BIN_PP, BLINDABILITE_MAX_PP, ROLE_LABELS};
use ls_domain::view::{
    MetaAside, MetaCell, MetaColumn, MetaDraw, MetaHead, MetaLane, MetaMatrix, MetaPick, MetaRow,
    MetaView,
};
use ls_domain::{ChampionId, Role};
use ls_model::blindability::{Blindability, RoleMatrix, compute_blindability};
use ls_model::matrix::MatchupMatrix;
use ls_model::pick_order::{Pick, pick_order};
use ls_model::stats::py_sum;

use super::Champions;
use super::meta_aside::{GenCache, Inputs, Mode};
use super::text::{fr, signed};

/// Un écart de 100 % à la moyenne de la ligne colore la case au maximum (`_FULL_COLOR_PCT`).
const FULL_COLOR_PCT: f64 = 100.0;

/// Libellé court d'un poste (`ROLE_LABELS` de `draft_view.py`).
fn label(role: Role) -> String {
    ROLE_LABELS
        .iter()
        .find(|(key, _)| *key == role.as_str())
        .map_or_else(
            || role.as_str().to_owned(),
            |(_, label)| (*label).to_owned(),
        )
}

/// `round(x, 2)` du Python : l'arrondi exact du décimal, les égalités au pair.
fn round2(value: f64) -> f64 {
    format!("{value:.2}").parse().unwrap_or(value)
}

/// Case de matrice : écart à la moyenne de la ligne ; ligne sans signal mesurable, « — » (`_cell`).
fn cell(spread: f64, mean: f64, mine: bool) -> MetaCell {
    if mean == 0.0 {
        return MetaCell {
            text: "—".to_owned(),
            tone: String::new(),
            alpha: 0.0,
            title: "Aucun signal mesurable".to_owned(),
            mine,
        };
    }
    let pct = 100.0 * (spread / mean - 1.0);
    MetaCell {
        // `round` du Python donne un entier : jamais « −0 % ».
        text: format!("{} %", signed(pct.round_ties_even(), 0)),
        tone: if pct >= 0.0 { "up" } else { "down" }.to_owned(),
        alpha: round2((pct.abs() / FULL_COLOR_PCT).min(1.0)),
        title: format!("{} pp de dispersion", fr(spread, 2)),
        mine,
    }
}

/// Une matrice pour le gabarit, une ligne et une colonne par poste ; `None` sans données (`_matrix`).
fn matrix(spreads: &RoleMatrix, lane: Role) -> Option<MetaMatrix> {
    if spreads.is_empty() {
        return None;
    }
    let rows = Role::ALL
        .into_iter()
        .map(|row_lane| {
            let row = spreads.get(&row_lane);
            let mean = row.map_or(0.0, |row| {
                #[allow(clippy::cast_precision_loss)]
                let count = row.len() as f64;
                py_sum(row.values().copied()) / count
            });
            MetaRow {
                label: label(row_lane),
                mine: row_lane == lane,
                cells: Role::ALL
                    .into_iter()
                    .map(|other| {
                        let spread = *row?.get(&other)?;
                        Some(cell(spread, mean, lane == row_lane || lane == other))
                    })
                    .collect(),
            }
        })
        .collect();
    Some(MetaMatrix {
        columns: Role::ALL
            .into_iter()
            .map(|column| MetaHead {
                label: label(column),
                mine: column == lane,
            })
            .collect(),
        rows,
    })
}

/// Repère de l'axe d'une colonne : le bord qui reçoit tout ce qui dépasse porte « ≥ » ou « ≤ ».
fn axis(index: i64, reach: i64, clipped: bool, step: f64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let at = index as f64 * step;
    if clipped && index.abs() == reach {
        return format!("{}{}", if index > 0 { "≥ " } else { "≤ " }, signed(at, 2));
    }
    if index.rem_euclid(2) == 0 {
        signed(at, 2)
    } else {
        String::new()
    }
}

/// Colonnes de l'histogramme, symétriques autour de 0 (`_histogram`). Chaque champion du pool porte `mine`.
fn histogram(
    draws: Option<&std::collections::HashMap<ChampionId, f64>>,
    names: &MatchupMatrix,
    champions: &Champions,
    pool: &HashSet<ChampionId>,
) -> Vec<MetaColumn> {
    let Some(draws) = draws.filter(|draws| !draws.is_empty()) else {
        return Vec::new();
    };
    let step = BLINDABILITE_BIN_PP;
    // Entiers : bornes et colonnes sont de petits comptes de pas.
    #[allow(clippy::cast_possible_truncation)]
    let bound = (BLINDABILITE_MAX_PP / step).round_ties_even() as i64;
    let widest = draws
        .values()
        .fold(0.0_f64, |top, value| top.max(value.abs()));
    #[allow(clippy::cast_possible_truncation)]
    let wanted = (widest / step - 0.5).ceil() as i64;
    let clipped = wanted.max(1) > bound;
    let reach = wanted.max(1).min(bound);
    let mut bins: Vec<Vec<MetaDraw>> = (-reach..=reach).map(|_| Vec::new()).collect();
    // Tri stable sur |tirage| ; les égalités exactes suivent l'identifiant (le Python, l'ordre du dict).
    let mut ordered: Vec<(ChampionId, f64)> = draws.iter().map(|(&c, &v)| (c, v)).collect();
    ordered.sort_by(|a, b| {
        a.1.abs()
            .partial_cmp(&b.1.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.0.cmp(&b.0))
    });
    for (champion, value) in ordered {
        let name = names.name(champion).unwrap_or_default();
        let (name, img) = champions
            .by_name(name)
            .map_or((name.to_owned(), None), |(shown, img)| {
                (shown.to_owned(), Some(img))
            });
        #[allow(clippy::cast_possible_truncation)]
        let index = ((value / step).round_ties_even() as i64).clamp(-reach, reach);
        if let Some(bin) = usize::try_from(index + reach)
            .ok()
            .and_then(|at| bins.get_mut(at))
        {
            bin.push(MetaDraw {
                name,
                img,
                value: signed(value, 2),
                mine: pool.contains(&champion),
            });
        }
    }
    (-reach..=reach)
        .zip(bins)
        .map(|(index, champions)| MetaColumn {
            label: axis(index, reach, clipped, step),
            tone: match index.signum() {
                1 => "up",
                -1 => "down",
                _ => "",
            }
            .to_owned(),
            champions,
        })
        .collect()
}

/// Ce que affiche la page (`meta_view`) : `lane` est le poste choisi, `pool` les champions du pool résolu
/// du poste, `picks` la ligne de `pick_order`, `aside` le panneau latéral.
#[must_use]
#[allow(
    clippy::implicit_hasher,
    reason = "l'appelant construit un `HashSet` standard"
)]
pub fn meta_view(
    data: &Blindability,
    names: &MatchupMatrix,
    champions: &Champions,
    lane: Role,
    pool: &HashSet<ChampionId>,
    picks: &[Pick],
    aside: MetaAside,
) -> MetaView {
    let matchups = matrix(&data.matchups, lane);
    MetaView {
        empty: matchups.is_none(),
        matchups,
        synergies: matrix(&data.synergies, lane),
        lanes: Role::ALL
            .into_iter()
            .map(|key| MetaLane {
                key: key.as_str().to_owned(),
                label: label(key),
                on: key == lane,
            })
            .collect(),
        histogram: histogram(data.draws.get(&lane), names, champions, pool),
        picks: picks
            .iter()
            .map(|pick| MetaPick {
                slot: pick.slot,
                side: pick.side.as_str().to_owned(),
                label: label(pick.lane),
                mine: pick.lane == lane,
            })
            .collect(),
        aside,
    }
}

/// La page du poste `lane` sur ce qui a été lu : matrices et tirages calculés sur le scrape actuel (vides si
/// la base est illisible), pool du poste, et le panneau à sa taille et son mode par défaut (`meta`).
#[must_use]
pub fn screen(inputs: &Inputs, champions: &Champions, lane: Role, cache: &GenCache) -> MetaView {
    let aside = inputs.aside(
        champions,
        lane,
        None,
        POOL_GEN_DEFAULT_SIZE,
        Mode::Average,
        cache,
    );
    let pool: HashSet<ChampionId> = inputs
        .pool(lane)
        .map(|pool| pool.champions.iter().copied().collect())
        .unwrap_or_default();
    let none = MatchupMatrix::from_rows(Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (data, names) = match &inputs.base {
        Some(base) => (compute_blindability(&base.matrix), &base.matrix),
        None => (Blindability::default(), &none),
    };
    let picks = pick_order(&data.matchups, &data.synergies);
    meta_view(&data, names, champions, lane, &pool, &picks, aside)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_case_dit_l_ecart_a_la_moyenne_et_jamais_moins_zero() {
        let up = cell(1.5, 1.0, true);
        assert_eq!(
            (up.text.as_str(), up.tone.as_str(), up.alpha),
            ("+50 %", "up", 0.5)
        );
        assert_eq!(up.title, "1,50 pp de dispersion");
        let flat = cell(0.998, 1.0, false);
        assert_eq!((flat.text.as_str(), flat.tone.as_str()), ("+0 %", "down"));
        // Une couleur ne dépasse pas le maximum.
        assert!((cell(5.0, 1.0, false).alpha - 1.0).abs() < f64::EPSILON);
        let none = cell(0.7, 0.0, false);
        assert_eq!((none.text.as_str(), none.tone.as_str()), ("—", ""));
        assert_eq!(none.title, "Aucun signal mesurable");
    }

    #[test]
    fn l_axe_ne_nomme_qu_une_colonne_sur_deux_et_le_bord_qui_deborde() {
        assert_eq!(axis(0, 10, false, 0.1), "+0,00");
        assert_eq!(axis(1, 10, false, 0.1), "");
        assert_eq!(axis(-2, 10, false, 0.1), "−0,20");
        assert_eq!(axis(-3, 10, false, 0.1), "");
        assert_eq!(axis(10, 10, true, 0.1), "≥ +1,00");
        assert_eq!(axis(-10, 10, true, 0.1), "≤ −1,00");
        assert_eq!(axis(10, 10, false, 0.1), "+1,00");
    }

    #[test]
    fn sans_donnees_la_page_est_vide() {
        let aside = crate::views::meta_aside::empty_aside(Role::Top);
        let view = meta_view(
            &Blindability::default(),
            &MatchupMatrix::from_rows(Vec::new(), Vec::new(), Vec::new(), Vec::new()),
            &Champions::default(),
            Role::Top,
            &HashSet::new(),
            &[],
            aside,
        );
        assert!(view.empty && view.matchups.is_none() && view.histogram.is_empty());
        assert_eq!(view.lanes.iter().filter(|lane| lane.on).count(), 1);
    }
}
