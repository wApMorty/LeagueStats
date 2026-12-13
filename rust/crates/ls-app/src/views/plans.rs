//! L'écran Plans de jeu (`page_view`, `_card`, `_shaped` et `_clean` de `src/client/game_plans.py` et
//! `src/repositories/game_plans.py`) : une carte par fiche, pour chaque champion du pool du poste.
//!
//! Fonctions pures : les fiches lues en base, les noms, les indices et les adversaires entrent, la vue de
//! [`ls_domain::view`] sort (sonde de parité `client_plans`). La fiche à montrer est celle de
//! [`super::plan::resolve`] ; les indices ceux de `ls_model::lane_indices::expected`.

use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;

use ls_db::repo::plans::GamePlanRow;
use ls_domain::Role;
use ls_domain::config::client::{PLAN_PRIOS, PLAN_WAVES, POOL_ROLE_LABELS};
use ls_domain::view::{PlanAddable, PlanCard, PlanChampion, PlanLane, PlanSheet, PlansView};
use ls_model::lane_indices::{Expected, LaneIndices, expected};

use super::plan::{GamePlan, plan_view, resolve};

/// Les champions de la base, par identifiant.
pub type Names = HashMap<i64, String>;

/// La saisie en fiche pour `plan_view` : pas de rubrique héritée, la saisie telle quelle.
fn game_plan(sheet: &PlanSheet) -> GamePlan {
    GamePlan {
        champion: sheet.champion,
        role: sheet.role.clone(),
        opponent: sheet.opponent,
        fields: [
            sheet.identity.clone(),
            sheet.power_spikes.clone(),
            sheet.prio_1.clone(),
            sheet.prio_2.clone(),
            sheet.prio_3.clone(),
            sheet.prio_note.clone(),
            sheet.wave_plan.clone(),
            sheet.wave_note.clone(),
            sheet.threats.clone(),
            sheet.mid_game.clone(),
            sheet.source.clone(),
        ],
        inherited: Vec::new(),
    }
}

/// La fiche enregistrée, au format du formulaire.
#[must_use]
pub fn sheet_of(row: &GamePlanRow) -> PlanSheet {
    PlanSheet {
        champion: row.champion_id,
        role: row.role.clone(),
        opponent: row.opponent_id,
        identity: row.identity.clone(),
        power_spikes: row.power_spikes.clone(),
        prio_1: row.prio_1.clone(),
        prio_2: row.prio_2.clone(),
        prio_3: row.prio_3.clone(),
        prio_note: row.prio_note.clone(),
        wave_plan: row.wave_plan.clone(),
        wave_note: row.wave_note.clone(),
        threats: row.threats.clone(),
        mid_game: row.mid_game.clone(),
        source: row.source.clone(),
    }
}

/// La fiche à écrire : champion, poste, adversaire et rubriques, sans identifiant ni date.
#[must_use]
pub fn row_of(sheet: &PlanSheet, updated_ms: i64) -> GamePlanRow {
    GamePlanRow {
        id: 0,
        champion_id: sheet.champion,
        role: sheet.role.clone(),
        opponent_id: sheet.opponent,
        identity: sheet.identity.clone(),
        power_spikes: sheet.power_spikes.clone(),
        prio_1: sheet.prio_1.clone(),
        prio_2: sheet.prio_2.clone(),
        prio_3: sheet.prio_3.clone(),
        prio_note: sheet.prio_note.clone(),
        wave_plan: sheet.wave_plan.clone(),
        wave_note: sheet.wave_note.clone(),
        threats: sheet.threats.clone(),
        mid_game: sheet.mid_game.clone(),
        source: sheet.source.clone(),
        updated_ms,
    }
}

/// Les indices mesurés de ce matchup ; aucun pour un poste inconnu.
fn measured(indices: &LaneIndices, role: &str, champion: i64, opponent: i64) -> Vec<Expected> {
    role.parse::<Role>().map_or_else(
        |_| Vec::new(),
        |role| expected(indices, role, champion, opponent),
    )
}

/// La carte d'une fiche enregistrée (ou vide) : fiche résolue avec héritage, fiche saisie (`_card`).
#[must_use]
pub fn card_of<S: BuildHasher>(
    rows: &[GamePlanRow],
    names: &HashMap<i64, String, S>,
    indices: &LaneIndices,
    champion: i64,
    role: &str,
    opponent: i64,
) -> PlanCard {
    let own = rows
        .iter()
        .find(|row| row.champion_id == champion && row.role == role && row.opponent_id == opponent)
        .map_or_else(
            || PlanSheet {
                champion,
                role: role.to_owned(),
                opponent,
                ..PlanSheet::default()
            },
            sheet_of,
        );
    let shown = resolve(rows, champion, role, Some(opponent)).unwrap_or_else(|| game_plan(&own));
    let pair = measured(indices, role, champion, opponent);
    PlanCard {
        v: plan_view(Some(&shown), &pair, names, None, None, None),
        own,
        notice: None,
    }
}

/// La carte d'une saisie refusée : la saisie telle quelle (sans héritage), et le motif.
#[must_use]
pub fn refused_card<S: BuildHasher>(
    sheet: PlanSheet,
    names: &HashMap<i64, String, S>,
    indices: &LaneIndices,
    notice: String,
) -> PlanCard {
    let pair = measured(indices, &sheet.role, sheet.champion, sheet.opponent);
    PlanCard {
        v: plan_view(Some(&game_plan(&sheet)), &pair, names, None, None, None),
        own: sheet,
        notice: Some(notice),
    }
}

/// Texte vidé de ses espaces ; `None` s'il est vide (`_clean`).
fn trimmed(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// La fiche prête à écrire : textes nettoyés (vide vaut `None`), poste, prios et plan de vagues contrôlés.
///
/// # Errors
///
/// Le motif du refus : poste, prio ou plan de vagues hors des valeurs admises.
pub fn cleaned(sheet: &PlanSheet) -> Result<PlanSheet, String> {
    let clean = PlanSheet {
        champion: sheet.champion,
        role: sheet.role.clone(),
        opponent: sheet.opponent,
        identity: trimmed(sheet.identity.as_deref()),
        power_spikes: trimmed(sheet.power_spikes.as_deref()),
        prio_1: trimmed(sheet.prio_1.as_deref()),
        prio_2: trimmed(sheet.prio_2.as_deref()),
        prio_3: trimmed(sheet.prio_3.as_deref()),
        prio_note: trimmed(sheet.prio_note.as_deref()),
        wave_plan: trimmed(sheet.wave_plan.as_deref()),
        wave_note: trimmed(sheet.wave_note.as_deref()),
        threats: trimmed(sheet.threats.as_deref()),
        mid_game: trimmed(sheet.mid_game.as_deref()),
        source: trimmed(sheet.source.as_deref()),
    };
    if clean.role.parse::<Role>().is_err() {
        return Err(format!("Poste inconnu : '{}'", clean.role));
    }
    for prio in [&clean.prio_1, &clean.prio_2, &clean.prio_3]
        .into_iter()
        .flatten()
    {
        if !PLAN_PRIOS.iter().any(|(known, _)| known == prio) {
            return Err(format!("Prio inconnue : '{prio}'"));
        }
    }
    if let Some(wave) = &clean.wave_plan
        && !PLAN_WAVES.iter().any(|(known, _)| known == wave)
    {
        return Err(format!("Plan de vagues inconnu : '{wave}'"));
    }
    Ok(clean)
}

/// Les adversaires proposés pour un nouveau matchup : `enemies` (du plus joué au moins joué) sans ceux qui
/// ont déjà une fiche ni ceux que la base ne connaît pas (`_addable`).
fn addable<S: BuildHasher>(
    enemies: &[i64],
    taken: &[i64],
    names: &HashMap<i64, String, S>,
) -> Vec<PlanAddable> {
    let mut seen: HashSet<i64> = taken.iter().copied().collect();
    enemies
        .iter()
        .filter_map(|&enemy| {
            let name = names.get(&enemy)?;
            seen.insert(enemy).then(|| PlanAddable {
                id: enemy,
                name: name.clone(),
            })
        })
        .collect()
}

/// Ce qu'il faut lire en base pour dessiner l'écran d'un poste.
pub struct PageInputs<'a, S: BuildHasher> {
    /// Les champions du pool du poste, sans doublon.
    pub pool: &'a [i64],
    /// Toutes les fiches.
    pub rows: &'a [GamePlanRow],
    /// Les champions de la base.
    pub names: &'a HashMap<i64, String, S>,
    /// Les indices mesurés.
    pub indices: &'a LaneIndices,
    /// Les adversaires de chaque champion à ce poste, du plus joué au moins joué.
    pub enemies: &'a HashMap<i64, Vec<i64>, S>,
}

/// L'écran du poste `role` : une carte par champion du pool, ses matchups et les adversaires à ajouter
/// (`page_view`). Un champion que la base ne connaît pas n'a pas de carte.
#[must_use]
pub fn page<S: BuildHasher>(role: Role, inputs: &PageInputs<'_, S>) -> PlansView {
    let lane = role.as_str();
    let cards = inputs
        .pool
        .iter()
        .filter(|id| inputs.names.contains_key(id))
        .map(|&id| {
            let mine: Vec<i64> = inputs
                .rows
                .iter()
                .filter(|row| row.champion_id == id && row.role == lane && row.opponent_id != 0)
                .map(|row| row.opponent_id)
                .collect();
            let card = |opponent| {
                card_of(
                    inputs.rows,
                    inputs.names,
                    inputs.indices,
                    id,
                    lane,
                    opponent,
                )
            };
            PlanChampion {
                id,
                name: inputs.names.get(&id).cloned().unwrap_or_default(),
                card: card(0),
                matchups: mine.iter().map(|&opponent| card(opponent)).collect(),
                addable: addable(
                    inputs.enemies.get(&id).map_or(&[], Vec::as_slice),
                    &mine,
                    inputs.names,
                ),
            }
        })
        .collect();
    PlansView {
        role: lane.to_owned(),
        lanes: POOL_ROLE_LABELS
            .iter()
            .map(|&(key, label)| PlanLane {
                key: key.to_owned(),
                label: label.to_owned(),
                on: key == lane,
            })
            .collect(),
        cards,
    }
}
