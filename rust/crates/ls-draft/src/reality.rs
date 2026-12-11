//! Comparaison des postes prédits et des postes réels en partie (`draft/reality_check.py`, SPEC-27
//! §4.3) : relevé `allPlayers` de la Live Client API, noms d'affichage de la draft, comparaison. Pur :
//! ni base, ni LCU, ni bus. La boucle de vérification (`RealityCheck.step`), sa correction et sa
//! republication sont de la phase 5.
//!
//! Une vérification absente vaut mieux qu'une fausse : un champion dont le nom n'est pas retrouvé de
//! façon univoque, ou dont l'équipe n'a pas ses cinq postes valides et distincts, n'entre dans aucun
//! résultat.

use std::collections::{BTreeMap, BTreeSet};

use ls_domain::{ChampionId, Role};
use ls_model::coaching::metrics::eog_position;
use serde::{Deserialize, Serialize};

/// Un joueur du relevé (`roster_of`, `client/ingame.py`) ; `""` quand une valeur manque.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RosterEntry {
    /// Nom du champion en jeu (`Nunu`).
    pub champion: String,
    /// Nom brut, sans préfixe (`MonkeyKing`).
    pub raw: String,
    /// `ORDER` ou `CHAOS`.
    pub team: String,
    /// Poste de la Live Client API (`TOP`, `UTILITY`…).
    pub position: String,
}

/// Un écart entre le poste prédit et le poste réel d'un champion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mismatch {
    /// Le champion.
    pub champion_id: ChampionId,
    /// Poste prédit en draft.
    pub predicted: Role,
    /// Poste lu en partie.
    pub real: Role,
}

/// Ce que `compare` constate.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comparison {
    /// Champions présents des deux côtés.
    pub checked: usize,
    /// Les écarts, dans l'ordre des prédictions.
    pub mismatches: Vec<Mismatch>,
    /// Champions prédits absents du relevé, dans l'ordre des prédictions.
    pub unverified: Vec<ChampionId>,
}

/// Clé de comparaison d'un nom : minuscules, sans caractère non alphanumérique (`_key`).
fn key(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

/// championId -> entrée du relevé, pour les seuls noms retrouvés de façon univoque.
///
/// `names` : championId -> nom d'affichage de la draft. La clé est essayée d'abord sur `raw`
/// (Wukong / `MonkeyKing`), puis sur `champion` (Nunu & Willump / Nunu). Zéro ou plusieurs entrées :
/// le champion est absent, jamais deviné.
#[must_use]
pub fn resolve_champions<'a>(
    roster: &'a [RosterEntry],
    names: &[(ChampionId, String)],
) -> BTreeMap<ChampionId, &'a RosterEntry> {
    let mut resolved = BTreeMap::new();
    for (champion_id, name) in names {
        let wanted = key(name);
        if wanted.is_empty() {
            continue;
        }
        let by = |field: fn(&RosterEntry) -> &str| -> Vec<&'a RosterEntry> {
            roster
                .iter()
                .filter(|entry| key(field(entry)) == wanted)
                .collect()
        };
        let mut matches = by(|entry| &entry.raw);
        if matches.is_empty() {
            matches = by(|entry| &entry.champion);
        }
        if let [only] = matches[..] {
            resolved.insert(*champion_id, only);
        }
    }
    resolved
}

/// championId -> lane réelle, pour les seules équipes dont les cinq postes sont valides.
///
/// Une équipe n'est retenue que si elle a cinq champions résolus, tous avec un poste de
/// `EOG_POSITIONS`, et cinq postes distincts. Sinon aucun de ses champions n'apparaît.
#[must_use]
pub fn real_lanes(resolved: &BTreeMap<ChampionId, &RosterEntry>) -> BTreeMap<ChampionId, Role> {
    let mut by_team: BTreeMap<&str, Vec<(ChampionId, &str)>> = BTreeMap::new();
    for (&champion_id, entry) in resolved {
        by_team
            .entry(&entry.team)
            .or_default()
            .push((champion_id, &entry.position));
    }
    let mut lanes = BTreeMap::new();
    for members in by_team.values() {
        let roles: Vec<Option<Role>> = members.iter().map(|&(_, p)| eog_position(p)).collect();
        let distinct: BTreeSet<&str> = members.iter().map(|&(_, p)| p).collect();
        if members.len() != 5 || roles.iter().any(Option::is_none) || distinct.len() != 5 {
            continue;
        }
        for (&(champion_id, _), role) in members.iter().zip(roles) {
            if let Some(role) = role {
                lanes.insert(champion_id, role);
            }
        }
    }
    lanes
}

/// Confronte les lanes prédites aux lanes réelles (`compare`). Un id de `real` absent de `predicted`
/// est ignoré.
#[must_use]
pub fn compare(predicted: &[(ChampionId, Role)], real: &BTreeMap<ChampionId, Role>) -> Comparison {
    let mut comparison = Comparison::default();
    for &(champion_id, lane) in predicted {
        match real.get(&champion_id) {
            None => comparison.unverified.push(champion_id),
            Some(&actual) => {
                comparison.checked += 1;
                if actual != lane {
                    comparison.mismatches.push(Mismatch {
                        champion_id,
                        predicted: lane,
                        real: actual,
                    });
                }
            }
        }
    }
    comparison
}
