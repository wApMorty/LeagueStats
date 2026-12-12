//! Analyse de fin de draft (`draft/final_analysis.py`, partie calcul : `build_final_analysis` et ce
//! qu'il appelle).
//!
//! Ni console, ni bus, ni écriture de la prédiction : l'affichage est de la phase 6a, la journalisation
//! et le survol de la phase 5. Les entrées qui viennent d'ailleurs sont des paramètres : la build
//! écrite dans le client (`loadout`), la fiche du plan de jeu et la page du duel (lues en base et sur
//! `OneTricks` par l'appelant), les indices de poste (`LaneIndices`). Le Python les lit dans `monitor` et
//! attrape toute erreur ; ici rien ne peut échouer, l'absence est un `None`. Le rappel des axes de
//! travail, la prédiction journalisée et ses colonnes d'adhérence relèvent de la phase 5.

use std::borrow::Cow;
use std::collections::BTreeMap;

use ls_db::repo::plans::GamePlanRow;
use ls_domain::config::draft::{DUEL_ARROW_THRESHOLDS, MIN_CHAMPION_GAMES};
use ls_domain::{ChampionId, Role};
use ls_model::MatchupMatrix;
use ls_model::game_eval::{GameEvaluator, Placed};
use ls_model::lane_indices::{Expected, LaneIndices, expected};
use ls_model::mastery::{MasteryTerm, to_win_points, with_term};
use ls_model::stats::py_sum;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::snapshot::display_name;
use crate::state::DraftState;

/// Une ligne du tableau face-à-face : `(allié, ennemi)` en indices dans leur équipe, `None` pour un
/// côté vide, et `true` si les deux se font face dans la même lane (sinon aucun duel n'est affiché).
pub type FaceOff = (Option<usize>, Option<usize>, bool);

/// Ce que l'analyse lit : l'évaluateur de la draft, la matrice (noms et volumes de parties) et ma
/// maîtrise. Ce sont les champs de `Context` (`recommend.rs`).
#[derive(Debug, Clone, Copy)]
pub struct Models<'a> {
    /// Évaluateur de la draft, construit sur les K de shrink.
    pub evaluator: &'a GameEvaluator,
    /// Matrice du référentiel.
    pub matrix: &'a MatchupMatrix,
    /// Ma maîtrise par champion.
    pub mastery: &'a MasteryTerm,
}

/// Un champion du tableau ; `matchup` à `None` quand ses données sont trop minces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoreLine {
    /// Nom affiché.
    pub name: String,
    /// Matchups contre l'équipe adverse, en points de victoire.
    pub matchup: Option<f64>,
    /// Synergies avec les coéquipiers, en points de victoire.
    pub synergy: f64,
    /// Matchups et synergies ensemble, en points de victoire.
    pub total: f64,
}

/// Une ligne du face-à-face : un côté peut être vide, `duel` est `None` s'il n'est pas mesuré.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaceOffLine {
    /// Le champion allié de la ligne.
    pub ally: Option<ScoreLine>,
    /// Le champion ennemi de la ligne.
    pub enemy: Option<ScoreLine>,
    /// Duel direct, en points de victoire.
    pub duel: Option<f64>,
}

/// Le plan de jeu de mon champion contre mon vis-à-vis de lane (`_plan_of`, SPEC-58 §4.7). Les
/// identifiants et le poste sont écrits comme dans la charge utile du Python.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanReport {
    /// Mon champion.
    pub champion: u32,
    /// Mon vis-à-vis, s'il est unique à ce poste.
    pub opponent: Option<u32>,
    /// Mon poste.
    pub role: Cow<'static, str>,
    /// Nom de chaque champion, par identifiant en texte.
    pub names: BTreeMap<String, String>,
    /// Fiche résolue (`inherited` en liste triée), lue par l'appelant.
    pub plan: Option<Value>,
    /// Indices de poste attendus contre le vis-à-vis.
    pub indices: Vec<Expected>,
    /// Duel `OneTricks` (`asdict(DuelSummary)`), lu par l'appelant.
    pub duel: Option<Value>,
}

/// L'analyse de fin de draft, en données (`FinalAnalysis`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FinalAnalysis {
    /// Le face-à-face, lane par lane.
    pub lines: Vec<FaceOffLine>,
    /// Victoire affichée : la draft et ma maîtrise de mon champion (SPEC-41).
    pub win_probability: f64,
    /// Écart entre les deux camps, en points.
    pub draft_diff: f64,
    /// Libellé de l'évaluation.
    pub evaluation: String,
    /// Build écrite dans le client, `None` avant le lock-in.
    pub loadout: Option<Value>,
    /// Vérification des postes en partie (SPEC-27), `None` tant que rien n'est vérifié.
    pub reality: Option<Value>,
    /// La draft seule, celle qu'on journalise (SPEC-41).
    pub draft_probability: Option<f64>,
    /// Plan de jeu (SPEC-58), `None` sans fiche, ni indice, ni duel.
    pub plan: Option<PlanReport>,
}

/// Ce que `build_final_analysis` lit de la draft terminée.
#[derive(Debug, Clone, Default)]
pub struct FinalInput {
    /// Picks alliés.
    pub ally_picks: Vec<ChampionId>,
    /// Picks ennemis.
    pub enemy_picks: Vec<ChampionId>,
    /// Poste de chaque champion des deux camps (`state.inferred_roles`, corrigé en partie).
    pub lanes: BTreeMap<ChampionId, Role>,
    /// Mon champion verrouillé (`my_champion`).
    pub my_champion: Option<ChampionId>,
    /// Build écrite dans le client ; ignorée si ce n'est pas un objet JSON.
    pub loadout: Option<Value>,
    /// Plan de jeu (`build_plan`).
    pub plan: Option<PlanReport>,
}

/// Flèche vers le gagnant du duel direct, suivie de sa valeur (`duel_cell`, SPEC-14 §2.2) : `<` =
/// avantage allié, `>` = avantage ennemi, un chevron par palier franchi ; `=` sous le premier palier ;
/// `?` sans valeur.
#[must_use]
pub fn duel_cell(points: Option<f64>) -> String {
    let Some(points) = points else {
        return "?".to_owned();
    };
    let level = DUEL_ARROW_THRESHOLDS
        .iter()
        .filter(|&&step| points.abs() >= step)
        .count();
    let arrow = if level == 0 {
        "=".to_owned()
    } else {
        (if points > 0.0 { "<" } else { ">" }).repeat(level)
    };
    format!("{arrow:<3} {points:+5.1}")
}

/// Apparie les deux équipes lane par lane, dans l'ordre des postes (`face_offs`, SPEC-14 §2.1).
///
/// Un champion sans lane, ou qui partage sa lane avec un coéquipier, n'est apparié à personne : il
/// va en fin de tableau. Mieux vaut un appariement absent qu'un appariement faux.
#[must_use]
pub fn face_offs(allies: &[Placed], enemies: &[Placed]) -> Vec<FaceOff> {
    /// Index de chaque champion dont la lane est la sienne seule dans l'équipe.
    fn by_lane(team: &[Placed]) -> BTreeMap<Role, usize> {
        team.iter()
            .enumerate()
            .filter_map(|(index, &(_, lane))| {
                let lane = lane?;
                let alone = team.iter().filter(|p| p.1 == Some(lane)).count() == 1;
                alone.then_some((lane, index))
            })
            .collect()
    }

    let (ally_lanes, enemy_lanes) = (by_lane(allies), by_lane(enemies));
    let mut rows = Vec::new();
    for lane in Role::ALL {
        let (ally, enemy) = (ally_lanes.get(&lane), enemy_lanes.get(&lane));
        if ally.is_some() || enemy.is_some() {
            rows.push((
                ally.copied(),
                enemy.copied(),
                ally.is_some() && enemy.is_some(),
            ));
        }
    }
    let lone = |team: &[Placed], lanes: &BTreeMap<Role, usize>| -> Vec<usize> {
        (0..team.len())
            .filter(|index| !lanes.values().any(|i| i == index))
            .collect()
    };
    let (lone_allies, lone_enemies) = (lone(allies, &ally_lanes), lone(enemies, &enemy_lanes));
    for index in 0..lone_allies.len().max(lone_enemies.len()) {
        rows.push((
            lone_allies.get(index).copied(),
            lone_enemies.get(index).copied(),
            false,
        ));
    }
    rows
}

/// Libellé de l'évaluation et sa ligne console, d'après l'écart de draft en points
/// (`evaluation_of`).
#[must_use]
pub fn evaluation_of(draft_diff: f64) -> (&'static str, String) {
    let (label, detail) = if draft_diff >= 5.0 {
        (
            "Avantage de draft majeur",
            format!("{draft_diff:+.2}% d'écart total"),
        )
    } else if draft_diff >= 2.5 {
        (
            "Bon avantage de draft",
            format!("{draft_diff:+.2}% d'écart total"),
        )
    } else if draft_diff >= -2.5 {
        (
            "Draft équilibré",
            format!("{draft_diff:+.2}% de différence"),
        )
    } else if draft_diff >= -5.0 {
        (
            "Désavantage de draft",
            format!("{draft_diff:.2}% de retard"),
        )
    } else {
        (
            "Désavantage de draft majeur",
            format!("{draft_diff:.2}% de retard"),
        )
    };
    (label, format!("{label} ({detail})"))
}

/// SPEC-06 E7 : sous `MIN_CHAMPION_GAMES` parties, le champion est affiché « données insuffisantes »
/// plutôt que noté comme un matchup neutre (`_has_enough_data`).
fn has_enough_data(matrix: &MatchupMatrix, champion: Placed) -> bool {
    let matchups = matrix.matchups_for_draft(champion.0, champion.1);
    matchups.iter().map(|m| m.games).sum::<i64>() >= MIN_CHAMPION_GAMES
}

/// Une ligne de tableau par champion, dans l'ordre de `team` (`_score_team`).
///
/// La colonne synergie compte les paires du point de vue de ce champion : sa somme compte chaque paire
/// deux fois et ne vaut pas le total d'équipe, calculé à part. Elle répond à « qu'apporte ce
/// champion », pas à « comment se décompose le total ».
fn score_team(models: &Models, team: &[Placed], opposing: &[Placed]) -> Vec<ScoreLine> {
    team.iter()
        .enumerate()
        .map(|(index, &champion)| {
            let name = display_name(models.matrix, champion.0);
            if !has_enough_data(models.matrix, champion) {
                return ScoreLine {
                    name,
                    matchup: None,
                    synergy: 0.0,
                    total: 0.0,
                };
            }
            let evaluator = models.evaluator;
            let matchup = py_sum(
                opposing
                    .iter()
                    .map(|&e| evaluator.matchup_logit(champion, e)),
            );
            let synergy = py_sum(
                team.iter()
                    .enumerate()
                    .filter(|&(position, _)| position != index)
                    .map(|(_, &mate)| evaluator.synergy_logit(champion, mate)),
            );
            ScoreLine {
                name,
                matchup: Some(to_win_points(matchup)),
                synergy: to_win_points(synergy),
                total: to_win_points(matchup + synergy),
            }
        })
        .collect()
}

/// Matchup direct en points, `None` s'il n'est pas mesuré (`_duel`).
fn duel(evaluator: &GameEvaluator, ally: Placed, enemy: Placed) -> Option<f64> {
    evaluator
        .has_matchup_data(ally, enemy)
        .then(|| to_win_points(evaluator.matchup_logit(ally, enemy)))
}

/// Les lignes du tableau miroir, une par lane, dans l'ordre de [`face_offs`] (`_face_off_lines`).
#[must_use]
pub fn face_off_lines(models: &Models, allies: &[Placed], enemies: &[Placed]) -> Vec<FaceOffLine> {
    let ally_rows = score_team(models, allies, enemies);
    let enemy_rows = score_team(models, enemies, allies);
    face_offs(allies, enemies)
        .into_iter()
        .map(|(ally, enemy, paired)| FaceOffLine {
            ally: ally.map(|i| ally_rows[i].clone()),
            enemy: enemy.map(|i| enemy_rows[i].clone()),
            duel: match (ally, enemy) {
                (Some(a), Some(e)) if paired => duel(models.evaluator, allies[a], enemies[e]),
                _ => None,
            },
        })
        .collect()
}

/// Le champion verrouillé dans ma cellule (dernier état de la draft), `None` si inconnu
/// (`_my_champion`).
#[must_use]
pub fn my_champion(state: &DraftState) -> Option<ChampionId> {
    state
        .ally_cells
        .iter()
        .find(|cell| cell.cell_id == state.local_player_cell_id && cell.champion_id != 0)
        .map(|cell| ChampionId(cell.champion_id))
}

/// Mon champion, son poste et mon vis-à-vis : ce que `_plan_of` cherche avant de lire la fiche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanTarget {
    /// Mon champion verrouillé.
    pub champion: ChampionId,
    /// Mon vis-à-vis, s'il est unique à ce poste.
    pub opponent: Option<ChampionId>,
    /// Mon poste.
    pub role: Role,
}

/// La cible du plan de jeu (SPEC-58 §4.7) : `lanes` (postes corrigés en partie) l'emporte sur
/// `state.inferred_roles`, `fallback_lane` (le poste du survol) vient en dernier. `None` sans
/// champion verrouillé ni poste ; un vis-à-vis n'est retenu que s'il est seul à ce poste.
#[must_use]
pub fn plan_target(
    state: &DraftState,
    enemy_picks: &[ChampionId],
    lanes: &BTreeMap<ChampionId, Role>,
    fallback_lane: Option<Role>,
) -> Option<PlanTarget> {
    let champion = my_champion(state)?;
    let role_of = |id: ChampionId| {
        lanes
            .get(&id)
            .or_else(|| state.inferred_roles.get(&id))
            .copied()
    };
    let role = role_of(champion).or(fallback_lane)?;
    let rivals: Vec<ChampionId> = enemy_picks
        .iter()
        .copied()
        .filter(|&id| role_of(id) == Some(role))
        .collect();
    Some(PlanTarget {
        champion,
        opponent: match rivals[..] {
            [only] => Some(only),
            _ => None,
        },
        role,
    })
}

/// La fiche à montrer (`game_plans.resolve`, SPEC-58 §4.2) : la fiche du duel, complétée rubrique par
/// rubrique par la fiche du champion (`inherited` nomme les rubriques complétées, triées) ; la fiche du
/// champion seule sans vis-à-vis ou sans fiche du duel ; `None` si aucune des deux n'existe. `identity`
/// et `power_spikes` viennent toujours de la fiche du champion.
#[must_use]
pub fn resolve_plan(rows: &[GamePlanRow], target: PlanTarget) -> Option<Value> {
    let find = |opponent: i64| {
        rows.iter().find(|row| {
            row.champion_id == i64::from(target.champion.0)
                && row.role == target.role.as_str()
                && row.opponent_id == opponent
        })
    };
    let base = find(0);
    let matchup = target.opponent.and_then(|id| find(i64::from(id.0)));
    let shown = matchup.or(base)?;
    let mut fiche = Map::new();
    let mut inherited = Vec::new();
    for (index, (name, own)) in sections(shown).into_iter().enumerate() {
        let mut value = own;
        if let (Some(_), Some(base)) = (matchup, base) {
            let general = sections(base)[index].1;
            if CHAMPION_ONLY.contains(&name) {
                value = None;
            }
            if value.is_none() && general.is_some() {
                value = general;
                inherited.push(name);
            }
        }
        fiche.insert(name.to_owned(), json!(value));
    }
    inherited.sort_unstable();
    fiche.insert("champion".to_owned(), json!(shown.champion_id));
    fiche.insert("role".to_owned(), json!(shown.role));
    fiche.insert("opponent".to_owned(), json!(shown.opponent_id));
    fiche.insert("inherited".to_owned(), json!(inherited));
    Some(Value::Object(fiche))
}

/// Rubriques propres au champion, jamais lues dans une fiche de duel.
const CHAMPION_ONLY: [&str; 2] = ["identity", "power_spikes"];

/// Les rubriques d'une fiche (`FIELDS`).
fn sections(row: &GamePlanRow) -> [(&'static str, Option<&str>); 11] {
    [
        ("identity", row.identity.as_deref()),
        ("power_spikes", row.power_spikes.as_deref()),
        ("prio_1", row.prio_1.as_deref()),
        ("prio_2", row.prio_2.as_deref()),
        ("prio_3", row.prio_3.as_deref()),
        ("prio_note", row.prio_note.as_deref()),
        ("wave_plan", row.wave_plan.as_deref()),
        ("wave_note", row.wave_note.as_deref()),
        ("threats", row.threats.as_deref()),
        ("mid_game", row.mid_game.as_deref()),
        ("source", row.source.as_deref()),
    ]
}

/// Le plan de jeu de `target` (`_plan_of`) : `plan` est la fiche résolue et `duel` le duel `OneTricks`
/// (le duel est ignoré sans vis-à-vis), tous deux lus par l'appelant ; les indices de poste se
/// calculent ici. `None` sans fiche, ni indice, ni duel.
#[must_use]
pub fn build_plan(
    matrix: &MatchupMatrix,
    target: PlanTarget,
    plan: Option<Value>,
    indices: &LaneIndices,
    duel: Option<Value>,
) -> Option<PlanReport> {
    let expected_indices = target.opponent.map_or_else(Vec::new, |opponent| {
        expected(
            indices,
            target.role,
            i64::from(target.champion.0),
            i64::from(opponent.0),
        )
    });
    let duel = duel.filter(|_| target.opponent.is_some());
    if plan.is_none() && expected_indices.is_empty() && duel.is_none() {
        return None;
    }
    let names = [Some(target.champion), target.opponent]
        .into_iter()
        .flatten()
        .filter(|id| id.0 != 0)
        .map(|id| (id.0.to_string(), display_name(matrix, id)))
        .collect();
    Some(PlanReport {
        champion: target.champion.0,
        opponent: target.opponent.map(|id| id.0),
        role: target.role.as_str().into(),
        names,
        plan,
        indices: expected_indices,
        duel,
    })
}

/// Calcule l'analyse de fin de draft, sans rien imprimer ni publier (`build_final_analysis`).
///
/// `win_probability` ajoute ma maîtrise de mon champion à la draft ; `draft_probability` est la draft
/// seule, celle qu'on journalise.
#[must_use]
pub fn build_final_analysis(models: &Models, input: FinalInput) -> FinalAnalysis {
    let placed = |picks: &[ChampionId]| -> Vec<Placed> {
        picks
            .iter()
            .map(|&id| (id, input.lanes.get(&id).copied()))
            .collect()
    };
    let allies = placed(&input.ally_picks);
    let enemies = placed(&input.enemy_picks);
    let draft_probability = models.evaluator.win_probability(&allies, &enemies);
    let mastery = input.my_champion.map_or(0.0, |champion| {
        models
            .matrix
            .name(champion)
            .map_or(0.0, |name| models.mastery.logit(name))
    });
    let win_probability = with_term(draft_probability, mastery);
    // Même définition qu'avant SPEC-12 (écart entre les deux camps), pour que les seuils d'évaluation
    // gardent leur calibrage.
    let draft_diff = (2.0 * win_probability - 1.0) * 100.0;
    FinalAnalysis {
        lines: face_off_lines(models, &allies, &enemies),
        win_probability,
        draft_diff,
        evaluation: evaluation_of(draft_diff).0.to_owned(),
        loadout: input.loadout.filter(Value::is_object),
        reality: None,
        draft_probability: Some(draft_probability),
        plan: input.plan,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn row(opponent_id: i64, identity: &str, threats: Option<&str>) -> GamePlanRow {
        GamePlanRow {
            id: opponent_id,
            champion_id: 2,
            role: "top".to_owned(),
            opponent_id,
            identity: Some(identity.to_owned()),
            power_spikes: None,
            prio_1: None,
            prio_2: None,
            prio_3: None,
            prio_note: None,
            wave_plan: None,
            wave_note: None,
            threats: threats.map(str::to_owned),
            mid_game: Some(format!("milieu {opponent_id}")),
            source: None,
            updated_ms: 0,
        }
    }

    /// Valeurs attendues relevées sur `game_plans.resolve` du Python.
    #[test]
    fn fiche_du_duel_completee_par_celle_du_champion() {
        let target = |opponent| PlanTarget {
            champion: ChampionId(2),
            opponent,
            role: Role::Top,
        };
        let rows = [row(0, "bruiser", Some("ganks")), row(122, "ignorée", None)];
        let duel = resolve_plan(&rows, target(Some(ChampionId(122)))).unwrap();
        assert_eq!(duel["opponent"], 122);
        assert_eq!(duel["identity"], "bruiser");
        assert_eq!(duel["threats"], "ganks");
        assert_eq!(duel["mid_game"], "milieu 122");
        assert_eq!(duel["inherited"], json!(["identity", "threats"]));
        assert_eq!(duel["source"], Value::Null);

        // Sans vis-à-vis, ou sans fiche du duel : celle du champion.
        for opponent in [None, Some(ChampionId(1))] {
            let plan = resolve_plan(&rows, target(opponent)).unwrap();
            assert_eq!(
                (&plan["opponent"], &plan["inherited"]),
                (&json!(0), &json!([]))
            );
        }
        // Fiche du duel seule : telle quelle.
        let alone = resolve_plan(&rows[1..], target(Some(ChampionId(122)))).unwrap();
        assert_eq!(alone["identity"], "ignorée");
        assert_eq!(resolve_plan(&rows[1..], target(None)), None);
    }
}
