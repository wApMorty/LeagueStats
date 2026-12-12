//! Moteur de constats déterministe (`coaching/findings.py`, SPEC-19 §6).
//!
//! Pour chaque partie capturée : métriques des 10 participants, puis, sur les lignes du joueur, les
//! deux références (norme, objectif) et leurs Z, figés au moment de la partie. Les constats classés
//! vont dans `game_findings`.
//!
//! Classement : `z_norm` quand la norme compte `MIN_NORM_SAMPLE` valeurs, sinon `z_objective` ;
//! pondéré par le rang de la métrique dans la grille du rôle.
//!
//! L'objectif `OneTricks` (`default_objective`, avec la lecture HTTP et son cache de session) est
//! fourni par l'appelant sous la forme d'une fonction `(champion, poste) -> références`.

use std::collections::BTreeMap;

use ls_db::Db;
use ls_db::repo::coaching::{
    AnalysisRecord, GameFindingRow, clear_analysis, has_stale_analysis, norm_values,
    store_game_analysis, unanalyzed_games,
};
use ls_db::repo::games::GameMetricRow;
use ls_domain::Role;
use ls_domain::config::coaching::{
    GRID_VERSION, MIN_ABS_Z, MIN_NORM_SAMPLE, NORM_WINDOW_GAMES, TOP_NEGATIVE, TOP_POSITIVE,
};

use crate::ModelError;
use crate::coaching::grid::{Reference, grid_weights, norm_reference, z_score};
use crate::coaching::metrics::{compute_metrics, metric};
use crate::raw::{Eog, Game, Timeline};

/// Références objectif par métrique, d'un (champion, poste).
pub type Objectives = BTreeMap<String, Reference>;

/// Écart remarquable d'une métrique du joueur.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    /// Clé de la métrique.
    pub metric: &'static str,
    /// Valeur mesurée.
    pub value: f64,
    /// Écart orienté retenu (positif = bonne nouvelle).
    pub z: f64,
    /// Référence du Z retenu : `norm` ou `objective`.
    pub reference: &'static str,
    /// Poids de la métrique dans la grille du poste.
    pub weight: i64,
    /// Norme du poste, si elle existe.
    pub norm: Option<Reference>,
    /// Objectif `OneTricks`, s'il existe.
    pub objective: Option<Reference>,
}

impl Finding {
    /// Z pondéré par le poids de la grille.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn weighted(&self) -> f64 {
        self.z * self.weight as f64
    }
}

/// Ce que le rapport de fin de partie affiche.
#[derive(Debug, Clone, PartialEq)]
pub struct GameAnalysis {
    /// Identifiant de la partie.
    pub game_id: i64,
    /// File de jeu.
    pub queue_id: i64,
    /// Durée en secondes.
    pub duration_s: i64,
    /// Victoire du joueur.
    pub win: bool,
    /// Poste du joueur, s'il est connu.
    pub role: Option<Role>,
    /// Champion du joueur.
    pub champion_id: i64,
    /// Champion de l'adversaire direct, s'il est connu.
    pub opponent_champion_id: Option<i64>,
    /// Valeur de chaque métrique du joueur.
    pub values: BTreeMap<&'static str, f64>,
    /// Constats négatifs, du plus lourd au plus léger.
    pub negatives: Vec<Finding>,
    /// Constats positifs, du plus lourd au plus léger.
    pub positives: Vec<Finding>,
    /// Taille de la norme du poste (la plus grande par métrique).
    pub norm_n: usize,
    /// Z face à l'objectif du champion, par métrique.
    pub objective_z: BTreeMap<&'static str, f64>,
}

/// `(z, référence)` retenus pour le classement, ou `None`.
#[must_use]
pub fn usable_z(
    norm: Option<&Reference>,
    z_norm: Option<f64>,
    objective: Option<&Reference>,
    z_objective: Option<f64>,
) -> Option<(f64, &'static str)> {
    if let (Some(norm), Some(z)) = (norm, z_norm)
        && norm.n >= MIN_NORM_SAMPLE
    {
        return Some((z, "norm"));
    }
    if let (Some(_), Some(z)) = (objective, z_objective) {
        return Some((z, "objective"));
    }
    None
}

fn invalid(what: &str, err: impl std::fmt::Display) -> ModelError {
    ModelError::InvalidRow(format!("{what} : {err}"))
}

/// Durée `gameDuration` en secondes entières (`int()` : troncature voulue).
#[allow(clippy::cast_possible_truncation)]
fn seconds(duration: f64) -> i64 {
    duration as i64
}

fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// Analyse et stocke une partie capturée ; `None` si rien n'est calculable (remake, joueur absent).
///
/// # Errors
///
/// [`ModelError::InvalidRow`] si le brut est illisible ou lui manque un champ que les métriques
/// lisent (rien n'est alors écrit), [`ModelError::Db`] sur une erreur de base.
#[allow(clippy::too_many_lines)] // port ligne à ligne de `analyze_game`, lu contre le Python
pub async fn analyze_game(
    db: &Db,
    record: &AnalysisRecord,
    objective_fn: &(dyn Fn(i64, Role) -> Objectives + Sync),
) -> Result<Option<GameAnalysis>, ModelError> {
    let game: Game = serde_json::from_str(&record.game).map_err(|e| invalid("partie", e))?;
    let timeline = match record.timeline.as_deref().filter(|t| !t.is_empty()) {
        Some(text) => {
            serde_json::from_str::<Option<Timeline>>(text).map_err(|e| invalid("timeline", e))?
        }
        None => None,
    };
    let eog = match record.eog.as_deref().filter(|t| !t.is_empty()) {
        Some(text) => {
            serde_json::from_str::<Option<Eog>>(text).map_err(|e| invalid("écran de fin", e))?
        }
        None => None,
    };
    let rows =
        compute_metrics(&game, timeline.as_ref(), eog.as_ref()).map_err(|e| invalid("brut", e))?;
    let pid = record.participant_id;
    let player = game
        .participants
        .iter()
        .find(|p| Some(p.participant_id) == pid);
    let (Some(pid), Some(player)) = (pid, player) else {
        return Ok(None);
    };
    if rows.is_empty() {
        return Ok(None);
    }

    let role = rows
        .iter()
        .find(|r| r.participant_id == pid)
        .and_then(|r| r.role);
    let team = player.team_id;
    let opponent = rows
        .iter()
        .find(|r| role.is_some() && r.role == role && r.team_id != team)
        .map(|r| r.champion_id);
    let win = player
        .stats
        .win
        .ok_or_else(|| invalid("brut", "champ « win » absent du brut"))?;
    let mut analysis = GameAnalysis {
        game_id: record.game_id,
        queue_id: record.queue_id,
        duration_s: record
            .duration_s
            .filter(|d| *d != 0)
            .unwrap_or_else(|| game.game_duration.map_or(0, seconds)),
        win,
        role,
        champion_id: player.champion_id,
        opponent_champion_id: opponent,
        values: BTreeMap::new(),
        negatives: Vec::new(),
        positives: Vec::new(),
        norm_n: 0,
        objective_z: BTreeMap::new(),
    };
    let objectives = role.map_or_else(Objectives::new, |r| objective_fn(player.champion_id, r));
    let grid = role.map_or(&[][..], grid_weights);

    let mut stored = Vec::with_capacity(rows.len());
    let mut findings = Vec::new();
    for row in &rows {
        let mut stored_row = GameMetricRow {
            game_id: record.game_id,
            participant_id: row.participant_id,
            metric: row.metric.to_owned(),
            is_player: row.participant_id == pid,
            role: row.role.map(|r| r.as_str().to_owned()),
            champion_id: Some(row.champion_id),
            value: row.value,
            norm_mean: None,
            norm_sd: None,
            norm_n: None,
            z_norm: None,
            objective_value: None,
            objective_sd: None,
            objective_source: None,
            z_objective: None,
            grid_version: None,
        };
        if row.participant_id != pid {
            stored.push(stored_row);
            continue;
        }
        let (mut norm, mut objective) = (None, None);
        if let Some(role) = role {
            let values = norm_values(
                db,
                role.as_str(),
                row.metric,
                record.created_ms,
                NORM_WINDOW_GAMES,
                record.account_id,
            )
            .await?;
            norm = norm_reference(row.metric, &values);
            objective = objectives.get(row.metric).cloned();
        }
        let sense = metric(row.metric).map_or(1, |m| m.sense);
        let z_norm = z_score(row.value, norm.as_ref(), sense);
        let z_obj = z_score(row.value, objective.as_ref(), sense);
        stored_row.norm_mean = norm.as_ref().map(|n| n.mean);
        stored_row.norm_sd = norm.as_ref().and_then(|n| n.sd);
        stored_row.norm_n = Some(norm.as_ref().map_or(0, |n| count(n.n)));
        stored_row.z_norm = z_norm;
        stored_row.objective_value = objective.as_ref().map(|o| o.mean);
        stored_row.objective_sd = objective.as_ref().and_then(|o| o.sd);
        stored_row.objective_source = objective.as_ref().map(|o| o.source.clone());
        stored_row.z_objective = z_obj;
        stored_row.grid_version = Some(GRID_VERSION);
        stored.push(stored_row);

        analysis.values.insert(row.metric, row.value);
        if let Some(z) = z_obj {
            analysis.objective_z.insert(row.metric, z);
        }
        analysis.norm_n = analysis.norm_n.max(norm.as_ref().map_or(0, |n| n.n));
        let weight = grid.iter().find(|(m, _)| *m == row.metric).map(|&(_, w)| w);
        if let (Some(weight), Some((z, reference))) = (
            weight,
            usable_z(norm.as_ref(), z_norm, objective.as_ref(), z_obj),
        ) {
            findings.push(Finding {
                metric: row.metric,
                value: row.value,
                z,
                reference,
                weight,
                norm,
                objective,
            });
        }
    }

    let mut negatives: Vec<Finding> = findings
        .iter()
        .filter(|f| f.z <= -MIN_ABS_Z)
        .cloned()
        .collect();
    negatives.sort_by(|a, b| a.weighted().total_cmp(&b.weighted()));
    negatives.truncate(TOP_NEGATIVE);
    let mut positives: Vec<Finding> = findings.into_iter().filter(|f| f.z >= MIN_ABS_Z).collect();
    positives.sort_by(|a, b| (-a.weighted()).total_cmp(&-b.weighted()));
    positives.truncate(TOP_POSITIVE);

    let finding_rows: Vec<GameFindingRow> = [("negative", &negatives), ("positive", &positives)]
        .into_iter()
        .flat_map(|(polarity, group)| {
            group.iter().zip(1..).map(move |(f, rank)| GameFindingRow {
                game_id: record.game_id,
                metric: f.metric.to_owned(),
                polarity: polarity.to_owned(),
                z: f.z,
                reference: f.reference.to_owned(),
                rank,
            })
        })
        .collect();
    store_game_analysis(db, record.game_id, &stored, &finding_rows).await?;
    analysis.negatives = negatives;
    analysis.positives = positives;
    Ok(Some(analysis))
}

/// Analyse les parties capturées pas encore analysées, dans l'ordre chronologique. Une grille
/// changée (`GRID_VERSION`) déclenche d'abord le recalcul complet. Une partie au brut inattendu est
/// passée : les suivantes sont analysées quand même.
///
/// # Errors
///
/// Erreur de lecture ou d'écriture de la base.
pub async fn analyze_pending(
    db: &Db,
    objective_fn: &(dyn Fn(i64, Role) -> Objectives + Sync),
) -> Result<Vec<GameAnalysis>, ModelError> {
    if has_stale_analysis(db, GRID_VERSION).await? {
        clear_analysis(db).await?;
    }
    let mut done = Vec::new();
    for record in unanalyzed_games(db).await? {
        match analyze_game(db, &record, objective_fn).await {
            Ok(Some(analysis)) => done.push(analysis),
            Ok(None) | Err(ModelError::InvalidRow(_)) => {}
            Err(err) => return Err(err),
        }
    }
    Ok(done)
}
