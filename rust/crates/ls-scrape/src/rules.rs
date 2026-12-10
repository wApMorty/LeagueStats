//! Règles pures du scrape, portées du Python : postes retenus, un matchup par adversaire, et
//! notation de complétude de la base.

use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;

use ls_domain::config::{
    LANE_SHARE_THRESHOLD, MAX_INCOMPLETE_CHAMPIONS_RATIO, MIN_MATCHUPS_PER_CHAMPION, MIN_PICKRATE,
    MIN_SYNERGIES_PER_CHAMPION, MIN_TOTAL_MATCHUPS, MIN_TOTAL_SYNERGIES,
};
use ls_domain::{ChampionId, Role};

use crate::qwik::{BuildPage, Stat};

/// Seuils des règles de scrape et de complétude (`ls-domain::config` par défaut).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thresholds {
    /// Part minimale (en %) d'un poste pour qu'il soit scrapé.
    pub lane_share: f64,
    /// Taux de pick minimal (en %) d'un matchup ou d'une synergie retenus.
    pub min_pickrate: f64,
    /// Nombre minimal de matchups dans la base.
    pub min_total_matchups: usize,
    /// Nombre minimal de synergies dans la base.
    pub min_total_synergies: usize,
    /// Nombre minimal de matchups par champion.
    pub min_matchups_per_champion: usize,
    /// Nombre minimal de synergies par champion.
    pub min_synergies_per_champion: usize,
    /// Part maximale (ratio) de champions incomplets tolérée.
    pub max_incomplete_ratio: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            lane_share: LANE_SHARE_THRESHOLD,
            min_pickrate: MIN_PICKRATE,
            min_total_matchups: MIN_TOTAL_MATCHUPS,
            min_total_synergies: MIN_TOTAL_SYNERGIES,
            min_matchups_per_champion: MIN_MATCHUPS_PER_CHAMPION,
            min_synergies_per_champion: MIN_SYNERGIES_PER_CHAMPION,
            max_incomplete_ratio: MAX_INCOMPLETE_CHAMPIONS_RATIO,
        }
    }
}

/// Résultat de la notation de complétude : messages bloquants, avertissements et champions
/// incomplets (union triée par id).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Completeness {
    /// Messages bloquants : la base ne doit pas être écrite.
    pub blocking: Vec<String>,
    /// Avertissements : la base est écrite, statut `partial`.
    pub warnings: Vec<String>,
    /// Champions avec matchups ou synergies manquants ou sous le seuil.
    pub incomplete: Vec<ChampionId>,
}

/// Postes retenus : part strictement supérieure au seuil, par part décroissante (ordre d'entrée
/// départage). Si aucun ne dépasse, le premier poste au maximum. Entrée vide : rien.
#[must_use]
pub fn select_lanes(shares: &[(Role, f64)], threshold: f64) -> Vec<Role> {
    let mut selected: Vec<(Role, f64)> = shares
        .iter()
        .copied()
        .filter(|(_, share)| *share > threshold)
        .collect();
    if selected.is_empty() {
        // `max` Python : le premier maximum, en cas d'égalité.
        selected.extend(
            shares
                .iter()
                .copied()
                .reduce(|best, cur| if cur.1 > best.1 { cur } else { best }),
        );
    }
    selected.sort_by(|a, b| b.1.total_cmp(&a.1));
    selected.into_iter().map(|(role, _)| role).collect()
}

/// Un seul matchup par adversaire : le duel direct s'il existe, sinon le plus joué.
///
/// Même ordre de sortie qu'un dictionnaire Python mis à jour : les indirects d'abord, les
/// nouveaux directs en fin.
#[must_use]
pub fn one_per_opponent(direct: &[Stat], indirect: &[Stat]) -> Vec<Stat> {
    let mut out: Vec<Stat> = Vec::new();
    let mut index: HashMap<ChampionId, usize> = HashMap::new();
    for row in indirect {
        match index.get(&row.id) {
            None => {
                index.insert(row.id, out.len());
                out.push(row.clone());
            }
            Some(&at) if row.games > out[at].games => out[at] = row.clone(),
            Some(_) => {}
        }
    }
    for row in direct {
        if let Some(&at) = index.get(&row.id) {
            out[at] = row.clone();
        } else {
            index.insert(row.id, out.len());
            out.push(row.clone());
        }
    }
    out
}

/// Matchups d'une page : filtre `pickrate >= min_pickrate` sur chaque poste adverse, puis un
/// matchup par adversaire, le duel du poste de la page en priorité.
#[must_use]
pub fn matchups_for(page: &BuildPage, min_pickrate: f64) -> Vec<Stat> {
    let filtered: Vec<Vec<Stat>> = page
        .enemies
        .iter()
        .map(|rows| {
            rows.iter()
                .filter(|stat| stat.pickrate >= min_pickrate)
                .cloned()
                .collect()
        })
        .collect();
    let lane = role_index(page.lane);
    let indirect: Vec<Stat> = filtered
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != lane)
        .flat_map(|(_, rows)| rows.iter().cloned())
        .collect();
    one_per_opponent(&filtered[lane], &indirect)
}

/// Note la complétude de la base en mémoire, port de `check_completeness` (synergies incluses).
///
/// Un champion absent de `matchups` ou de `synergies` compte 0. Les totaux sont la somme des
/// comptes. Les problèmes par champion sont bloquants au-delà du ratio maximal, sinon des
/// avertissements.
#[must_use]
pub fn grade_completeness<S: BuildHasher>(
    champions: &[ChampionId],
    matchups: &HashMap<ChampionId, usize, S>,
    synergies: &HashMap<ChampionId, usize, S>,
    t: &Thresholds,
) -> Completeness {
    if champions.is_empty() {
        return Completeness {
            blocking: vec!["la table des champions est vide".to_string()],
            ..Completeness::default()
        };
    }

    let mut blocking = Vec::new();
    let total_matchups: usize = matchups.values().sum();
    if total_matchups < t.min_total_matchups {
        blocking.push(format!(
            "matchups total {total_matchups} < {}",
            t.min_total_matchups
        ));
    }
    let total_synergies: usize = synergies.values().sum();
    if total_synergies < t.min_total_synergies {
        blocking.push(format!(
            "synergies total {total_synergies} < {}",
            t.min_total_synergies
        ));
    }

    let mut no_matchups = Vec::new();
    let mut low_matchups = Vec::new();
    let mut low_synergies = Vec::new();
    for &champion in champions {
        let count = matchups.get(&champion).copied().unwrap_or(0);
        if count == 0 {
            no_matchups.push(champion);
        } else if count < t.min_matchups_per_champion {
            low_matchups.push(champion);
        }
        if synergies.get(&champion).copied().unwrap_or(0) < t.min_synergies_per_champion {
            low_synergies.push(champion);
        }
    }

    let mut issues = Vec::new();
    if !no_matchups.is_empty() {
        issues.push(format!(
            "{} champion(s) sans matchups : {}",
            no_matchups.len(),
            ids(&no_matchups)
        ));
    }
    if !low_matchups.is_empty() {
        issues.push(format!(
            "{} champion(s) sous {} matchups : {}",
            low_matchups.len(),
            t.min_matchups_per_champion,
            ids(&low_matchups)
        ));
    }
    if !low_synergies.is_empty() {
        issues.push(format!(
            "{} champion(s) sous {} synergies : {}",
            low_synergies.len(),
            t.min_synergies_per_champion,
            ids(&low_synergies)
        ));
    }

    let mut seen = HashSet::new();
    let mut incomplete: Vec<ChampionId> = no_matchups
        .iter()
        .chain(&low_matchups)
        .chain(&low_synergies)
        .copied()
        .filter(|champion| seen.insert(*champion))
        .collect();
    incomplete.sort();

    let mut warnings = Vec::new();
    if !issues.is_empty() {
        let ratio = ratio(incomplete.len(), champions.len());
        if ratio > t.max_incomplete_ratio {
            blocking.push(format!(
                "{}/{} champions incomplets ({:.1} %) > {:.0} %",
                incomplete.len(),
                champions.len(),
                ratio * 100.0,
                t.max_incomplete_ratio * 100.0
            ));
            blocking.extend(issues);
        } else {
            warnings.extend(issues);
        }
    }

    Completeness {
        blocking,
        warnings,
        incomplete,
    }
}

/// Synergies d'une équipe : filtre `pickrate >= min_pickrate` sur chaque poste allié, puis un
/// coéquipier par id (sans duel direct, donc le plus joué).
#[must_use]
pub fn synergies_for(team: &[Vec<Stat>; 5], min_pickrate: f64) -> Vec<Stat> {
    let kept: Vec<Stat> = team
        .iter()
        .flatten()
        .filter(|stat| stat.pickrate >= min_pickrate)
        .cloned()
        .collect();
    one_per_opponent(&[], &kept)
}

/// Indice du poste dans `Role::ALL` (l'ordre des tableaux `enemies`).
const fn role_index(role: Role) -> usize {
    match role {
        Role::Top => 0,
        Role::Jungle => 1,
        Role::Middle => 2,
        Role::Bottom => 3,
        Role::Support => 4,
    }
}

/// Liste d'identifiants séparés par des virgules, pour les messages.
fn ids(champions: &[ChampionId]) -> String {
    champions
        .iter()
        .map(|c| c.0.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Ratio `part / total` ; `total` non nul par construction. Passe par `u32` pour éviter la perte
/// de précision implicite de `usize` vers `f64`.
fn ratio(part: usize, total: usize) -> f64 {
    let to_f64 = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    to_f64(part) / to_f64(total)
}
