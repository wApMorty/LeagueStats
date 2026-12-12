//! Inférence des postes d'une équipe (`role_inference.py`, SPEC-04 B4).
//!
//! Un poste distinct à chacun des 1 à 5 champions, qui maximise la vraisemblance jointe des parts
//! de poste. Énumération exhaustive des permutations (au plus 5! = 120), dans l'ordre de
//! `itertools.permutations` : à score égal, la première gagne, comme en Python.

use std::collections::{BTreeMap, BTreeSet};

use ls_domain::config::analysis::EPSILON;
use ls_domain::{ChampionId, Role};
use ls_model::stats::py_sum;
use serde::{Deserialize, Serialize};

/// Part de chaque poste (en %) par champion (`lane_distributions`).
pub type LaneDistributions = BTreeMap<ChampionId, BTreeMap<Role, f64>>;

/// Origine du poste d'un champion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoleSource {
    /// Poste assigné par la file (`assignedPosition`).
    Lcu,
    /// Poste inféré.
    Inferred,
    /// Poste corrigé à la main.
    User,
}

/// Résultat d'[`infer_team_roles`] : une entrée par champion de l'équipe.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RoleAssignment {
    /// Poste par champion.
    pub roles: BTreeMap<ChampionId, Role>,
    /// Confiance dans [0, 1] par champion.
    pub confidence: BTreeMap<ChampionId, f64>,
    /// Origine du poste par champion.
    pub source: BTreeMap<ChampionId, RoleSource>,
}

fn log_share(champion: ChampionId, role: Role, distributions: &LaneDistributions) -> f64 {
    let share = distributions
        .get(&champion)
        .and_then(|lanes| lanes.get(&role))
        .copied()
        .unwrap_or(0.0);
    share.max(EPSILON).ln()
}

fn assignment_score(
    champions: &[ChampionId],
    assignment: &[Role],
    distributions: &LaneDistributions,
) -> f64 {
    py_sum(
        champions
            .iter()
            .zip(assignment)
            .map(|(&champion, &role)| log_share(champion, role, distributions)),
    )
}

/// Les arrangements de `k` postes parmi `lanes`, dans l'ordre de `itertools.permutations`.
fn permutations(lanes: &[Role], k: usize) -> Vec<Vec<Role>> {
    fn extend(lanes: &[Role], k: usize, current: &mut Vec<usize>, out: &mut Vec<Vec<Role>>) {
        if current.len() == k {
            out.push(current.iter().map(|&i| lanes[i]).collect());
            return;
        }
        for index in 0..lanes.len() {
            if !current.contains(&index) {
                current.push(index);
                extend(lanes, k, current, out);
                current.pop();
            }
        }
    }
    let mut out = Vec::new();
    extend(lanes, k, &mut Vec::new(), &mut out);
    out
}

/// Assigne un poste distinct à chaque champion d'une équipe, partielle ou complète.
///
/// Un champion absent de `distributions` a une distribution uniforme au plancher
/// [`EPSILON`]. Les champions de `known_positions` (postes certains, `assignedPosition`) gardent
/// leur poste, confiance 1 ; leurs postes sont retirés avant d'inférer le reste. Plus de champions
/// libres que de postes libres (hors du cadre d'une équipe de 5) : les champions libres sont omis.
#[must_use]
pub fn infer_team_roles(
    champions: &[ChampionId],
    distributions: &LaneDistributions,
    known_positions: &BTreeMap<ChampionId, Role>,
) -> RoleAssignment {
    let mut result = RoleAssignment::default();
    let mut free = Vec::new();
    for &champion in champions {
        if let Some(&role) = known_positions.get(&champion) {
            result.roles.insert(champion, role);
            result.confidence.insert(champion, 1.0);
            result.source.insert(champion, RoleSource::Lcu);
        } else {
            free.push(champion);
        }
    }
    if free.is_empty() {
        return result;
    }

    let used: BTreeSet<Role> = known_positions.values().copied().collect();
    let available: Vec<Role> = Role::ALL
        .into_iter()
        .filter(|role| !used.contains(role))
        .collect();
    let arrangements = permutations(&available, free.len());
    let mut best: Option<(&[Role], f64)> = None;
    for arrangement in &arrangements {
        let score = assignment_score(&free, arrangement, distributions);
        if best.is_none_or(|(_, best_score)| score > best_score) {
            best = Some((arrangement, score));
        }
    }
    let Some((best_assignment, best_score)) = best else {
        tracing::warn!(
            "[ALERTE] {} champions libres pour {} postes : postes non inférés",
            free.len(),
            available.len()
        );
        return result;
    };

    for (&champion, &role) in free.iter().zip(best_assignment) {
        result.roles.insert(champion, role);
        result.source.insert(champion, RoleSource::Inferred);
    }
    // Confiance : l'écart entre la meilleure affectation et la meilleure qui donne un autre poste
    // à ce champion.
    for (i, &champion) in free.iter().enumerate() {
        let best_alt = arrangements
            .iter()
            .filter(|alt| alt[i] != best_assignment[i])
            .map(|alt| assignment_score(&free, alt, distributions))
            .fold(f64::NEG_INFINITY, f64::max);
        let confidence = if best_alt == f64::NEG_INFINITY {
            1.0
        } else {
            1.0 - (best_alt - best_score).exp()
        };
        result.confidence.insert(champion, confidence);
    }
    result
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;

    fn dist(entries: &[(u32, &[(Role, f64)])]) -> LaneDistributions {
        entries
            .iter()
            .map(|&(id, lanes)| (ChampionId(id), lanes.iter().copied().collect()))
            .collect()
    }

    #[test]
    fn permutations_dans_l_ordre_de_itertools() {
        let perms = permutations(&[Role::Top, Role::Jungle, Role::Middle], 2);
        assert_eq!(perms.len(), 6);
        assert_eq!(perms[0], [Role::Top, Role::Jungle]);
        assert_eq!(perms[1], [Role::Top, Role::Middle]);
        assert_eq!(perms[2], [Role::Jungle, Role::Top]);
    }

    #[test]
    fn un_poste_connu_est_retire_et_garde_sa_confiance() {
        let d = dist(&[
            (1, &[(Role::Top, 90.0), (Role::Middle, 10.0)]),
            (2, &[(Role::Top, 50.0), (Role::Middle, 50.0)]),
        ]);
        let known = BTreeMap::from([(ChampionId(1), Role::Top)]);
        let a = infer_team_roles(&[ChampionId(1), ChampionId(2)], &d, &known);
        assert_eq!(a.roles[&ChampionId(1)], Role::Top);
        assert_eq!(a.source[&ChampionId(1)], RoleSource::Lcu);
        assert_eq!(a.confidence[&ChampionId(1)], 1.0);
        assert_ne!(a.roles[&ChampionId(2)], Role::Top);
        assert_eq!(a.source[&ChampionId(2)], RoleSource::Inferred);
    }

    #[test]
    fn six_champions_libres_ne_plantent_pas() {
        let ids: Vec<ChampionId> = (1..=6).map(ChampionId).collect();
        let a = infer_team_roles(&ids, &LaneDistributions::new(), &BTreeMap::new());
        assert!(a.roles.is_empty());
    }
}
