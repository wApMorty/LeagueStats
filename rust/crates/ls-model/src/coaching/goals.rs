//! Axes de travail (`coaching/goals.py`, SPEC-19 §7.3).
//!
//! Un ou deux axes actifs. Le joueur en fixe un, sinon le schéma négatif le plus net en devient un.
//! La cible est la norme du moment (faire au moins aussi bien que ses pairs), ou, pour un axe
//! d'objectif (SPEC-29), l'objectif `OneTricks` du champion joué dans la partie. Chaque partie
//! donne un verdict (tenu ou non) ; l'axe est acquis quand il tient `GOAL_HOLD` parties sur les
//! `GOAL_WINDOW` dernières, et le suivant est proposé. Un axe à cible fixe (`GOAL_FIXED_TARGETS`,
//! référence `fixed`) garde cette cible, sans norme.
//!
//! Le coach choisit en deux étages : un schéma négatif net face à la norme (défaut avéré, fixé
//! seul), sinon la métrique la plus basse face à l'objectif (un classement, proposé d'un clic,
//! jamais fixé seul).
//!
//! Les fonctions qui lisent l'historique prennent `account`, le compte du dépôt (`None` : tous).

use ls_db::Db;
use ls_db::repo::coaching::{
    CoachingGoalRow, HistoryRow, goals, insert_goal, insert_verdict, player_history,
    set_goal_status, verdicts,
};
use ls_domain::Role;
use ls_domain::config::coaching::{
    GOAL_FIXED_TARGETS, GOAL_HOLD, GOAL_WINDOW, MAX_ACTIVE_GOALS, MIN_NORM_SAMPLE,
};

use crate::ModelError;
use crate::coaching::findings::GameAnalysis;
use crate::coaching::metrics::{METRICS, format_value, metric};
use crate::coaching::progression::{objective_gaps, patterns};
use crate::stats::py_sum;

/// Lignes lues pour fixer ou proposer un axe (`player_history(role)`, 1000 par défaut du Python).
const HISTORY_LIMIT: i64 = 1000;

/// Vrai si `value` tient la cible dans le sens de la métrique.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn held(metric_name: &str, value: f64, target: f64) -> bool {
    let sense = metric(metric_name).map_or(1, |m| m.sense);
    sense as f64 * (value - target) >= 0.0
}

/// Norme la plus récente de la métrique, à défaut la moyenne du joueur ; `None` sans partie.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn target(history: &[HistoryRow], metric_name: &str) -> Option<f64> {
    let rows: Vec<&HistoryRow> = history.iter().filter(|r| r.metric == metric_name).collect();
    for row in &rows {
        let reliable = row
            .norm_n
            .is_some_and(|n| usize::try_from(n).is_ok_and(|n| n >= MIN_NORM_SAMPLE));
        if let (Some(mean), true) = (row.norm_mean, reliable) {
            return Some(mean);
        }
    }
    (!rows.is_empty()).then(|| py_sum(rows.iter().map(|r| r.value)) / rows.len() as f64)
}

/// Axe que le coach propose quand une place est libre.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    /// Métrique proposée.
    pub metric: &'static str,
    /// `norm` (schéma net) ou `objective` (écart à l'objectif).
    pub reference: &'static str,
    /// Vrai : défaut avéré, `propose` le fixe seul.
    pub net: bool,
    /// `z_objective` moyen, pour le texte de l'accueil.
    pub gap: Option<f64>,
}

fn label_of(metric_name: &str) -> &str {
    metric(metric_name).map_or(metric_name, |m| m.label)
}

/// Texte d'un axe : métrique, poste et cible.
#[must_use]
pub fn describe(goal: &CoachingGoalRow) -> String {
    let target = if goal.reference == "objective" {
        "objectif OneTricks de ton champion".to_owned()
    } else {
        let sign = if metric(&goal.metric).map_or(1, |m| m.sense) > 0 {
            "≥"
        } else {
            "≤"
        };
        let shown = format_value(&goal.metric, goal.target).unwrap_or_default();
        format!("{sign} {shown}")
    };
    format!(
        "« {} » ({}, cible {target})",
        label_of(&goal.metric),
        goal.role
    )
}

/// Dernier objectif `OneTricks` connu de la métrique (affichage : le jugement suit la partie).
#[must_use]
pub fn objective_value(history: &[HistoryRow], metric_name: &str) -> Option<f64> {
    history
        .iter()
        .filter(|r| r.metric == metric_name)
        .find_map(|r| r.objective_value)
}

/// Active un axe sur la métrique ; le plus ancien cède sa place au-delà du maximum. Rend le message
/// à afficher.
///
/// # Errors
///
/// [`ModelError::Db`] sur une erreur de base.
pub async fn set_goal(
    db: &Db,
    account: Option<i64>,
    metric_name: &str,
    role: Role,
    origin: &str,
    reference: &str,
) -> Result<String, ModelError> {
    if metric(metric_name).is_none() {
        let known: Vec<&str> = METRICS.iter().map(|(name, _)| *name).collect();
        return Ok(format!(
            "[AXE] Métrique inconnue : '{metric_name}'. Valeurs : {}",
            known.join(", ")
        ));
    }
    let label = label_of(metric_name);
    let fixed = GOAL_FIXED_TARGETS
        .iter()
        .find(|(name, _)| *name == metric_name)
        .map(|&(_, value)| value);
    let (reference, target_value) = match fixed {
        Some(value) if reference != "objective" => ("fixed", Some(value)),
        _ => {
            let history = player_history(db, account, Some(role.as_str()), HISTORY_LIMIT).await?;
            if reference == "objective" {
                let Some(value) = objective_value(&history, metric_name) else {
                    return Ok(format!(
                        "[AXE] {label} n'a aucun objectif OneTricks en base"
                    ));
                };
                (reference, Some(value))
            } else {
                (reference, target(&history, metric_name))
            }
        }
    };
    let Some(target_value) = target_value else {
        return Ok(format!(
            "[AXE] Aucune partie analysée en {role} pour fixer la cible de {metric_name}"
        ));
    };
    let active = goals(db, Some("active")).await?;
    if active
        .iter()
        .any(|g| g.metric == metric_name && g.role == role.as_str())
    {
        return Ok(format!("[AXE] {label} est déjà un axe actif"));
    }
    let dropped = (active.len() + 1).saturating_sub(MAX_ACTIVE_GOALS);
    for goal in &active[..dropped.min(active.len())] {
        set_goal_status(db, goal.id, "dropped").await?;
    }
    insert_goal(
        db,
        metric_name,
        role.as_str(),
        target_value,
        origin,
        reference,
    )
    .await?;
    let newest = goals(db, Some("active")).await?;
    let shown = newest.last().map(describe).unwrap_or_default();
    Ok(format!("[AXE] Nouvel axe de travail : {shown}"))
}

/// Axe que le coach propose quand une place est libre, sans rien écrire.
///
/// # Errors
///
/// [`ModelError::Db`] sur une erreur de base.
pub async fn next_proposal(
    db: &Db,
    account: Option<i64>,
    role: Role,
) -> Result<Option<Proposal>, ModelError> {
    let active = goals(db, Some("active")).await?;
    if active.len() >= MAX_ACTIVE_GOALS {
        return Ok(None);
    }
    let taken = |name: &str| active.iter().any(|g| g.metric == name);
    let history = player_history(db, account, Some(role.as_str()), HISTORY_LIMIT).await?;
    for pattern in patterns(&history, role) {
        if pattern.polarity == "negative" && !taken(pattern.metric) {
            return Ok(Some(Proposal {
                metric: pattern.metric,
                reference: "norm",
                net: true,
                gap: None,
            }));
        }
    }
    for (name, gap, _) in objective_gaps(&history, role) {
        if !taken(name) {
            return Ok(Some(Proposal {
                metric: name,
                reference: "objective",
                net: false,
                gap: Some(gap),
            }));
        }
    }
    Ok(None)
}

/// Active le schéma négatif le plus net quand une place d'axe est libre ; rend le message de
/// [`set_goal`]. Un écart à l'objectif n'est pas un défaut avéré : il reste une proposition
/// d'accueil.
///
/// # Errors
///
/// [`ModelError::Db`] sur une erreur de base.
pub async fn propose(
    db: &Db,
    account: Option<i64>,
    role: Role,
) -> Result<Option<String>, ModelError> {
    match next_proposal(db, account, role).await? {
        Some(proposal) if proposal.net => Ok(Some(
            set_goal(db, account, proposal.metric, role, "proposed", "norm").await?,
        )),
        _ => Ok(None),
    }
}

/// Verdict de chaque axe actif sur la partie analysée, et acquisition éventuelle.
///
/// # Errors
///
/// [`ModelError::Db`] sur une erreur de base.
pub async fn judge(
    db: &Db,
    account: Option<i64>,
    analysis: &GameAnalysis,
) -> Result<Vec<String>, ModelError> {
    let mut lines = Vec::new();
    for goal in goals(db, Some("active")).await? {
        let value = analysis.values.get(goal.metric.as_str()).copied();
        let (Some(value), Some(role)) = (value, analysis.role) else {
            continue;
        };
        if goal.role != role.as_str() {
            continue;
        }
        let is_held = if goal.reference == "objective" {
            match analysis.objective_z.get(goal.metric.as_str()) {
                Some(z) => *z >= 0.0,
                None => continue,
            }
        } else {
            held(&goal.metric, value, goal.target)
        };
        insert_verdict(db, goal.id, analysis.game_id, value, is_held).await?;
        let recent = verdicts(
            db,
            account,
            goal.id,
            i64::try_from(GOAL_WINDOW).unwrap_or(i64::MAX),
        )
        .await?;
        let wins = recent.iter().filter(|h| **h).count();
        lines.push(format!(
            "[{}] Axe {} : {}, {} ({wins}/{} sur les dernières parties)",
            if is_held { "OK" } else { "ALERTE" },
            describe(&goal),
            format_value(&goal.metric, value).unwrap_or_default(),
            if is_held { "tenu" } else { "non tenu" },
            recent.len(),
        ));
        if recent.len() >= GOAL_WINDOW && wins >= GOAL_HOLD {
            set_goal_status(db, goal.id, "acquired").await?;
            lines.push(format!("[OK] Axe acquis : {} !", label_of(&goal.metric)));
        }
    }
    Ok(lines)
}

/// Une ligne par axe actif, pour l'écran de fin de draft.
///
/// # Errors
///
/// [`ModelError::Db`] sur une erreur de base.
pub async fn draft_reminder(db: &Db) -> Result<Vec<String>, ModelError> {
    let mut lines = Vec::new();
    for goal in goals(db, Some("active")).await? {
        let recent = verdicts(
            db,
            None,
            goal.id,
            i64::try_from(GOAL_WINDOW).unwrap_or(i64::MAX),
        )
        .await?;
        let record = if recent.is_empty() {
            String::new()
        } else {
            format!(
                ", tenu {}/{}",
                recent.iter().filter(|h| **h).count(),
                recent.len()
            )
        };
        lines.push(format!("[AXE] Axe de travail {}{record}", describe(&goal)));
    }
    Ok(lines)
}
