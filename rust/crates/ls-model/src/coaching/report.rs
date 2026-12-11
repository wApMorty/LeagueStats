//! Sorties console : rapport de fin de partie et bilan (`coaching/report.py`, SPEC-19 §6.1, §7.4).

use ls_db::Db;
use ls_db::repo::coaching::{played_account, player_history, player_impact, player_roles};
use ls_db::repo::ranks::{rank_account, rank_snapshots};
use ls_domain::Role;
use ls_domain::config::coaching::{MIN_NORM_SAMPLE, QUEUE_NAMES, RECURRENCE_WINDOW};

use crate::ModelError;
use crate::coaching::findings::{Finding, GameAnalysis};
use crate::coaching::goals::{describe, propose};
use crate::coaching::grid::Reference;
use crate::coaching::metrics::{format_value, metric};
use crate::coaching::progression::{lp_changes, patterns, profile, trends};
use crate::winprob::report::{ReviewRow, impact_review};

/// Largeur du libellé d'une métrique dans les tableaux.
const LABEL_WIDTH: usize = 36;

/// Lignes d'historique lues par le bilan (`player_history`, 1000 par défaut du Python).
const HISTORY_LIMIT: i64 = 1000;

fn label_of(metric_name: &str) -> &str {
    metric(metric_name).map_or(metric_name, |m| m.label)
}

fn shown(metric_name: &str, value: f64) -> String {
    format_value(metric_name, value).unwrap_or_default()
}

fn reference_text(metric_name: &str, reference: Option<&Reference>, name: &str) -> Option<String> {
    reference.map(|r| format!("{name} {}", shown(metric_name, r.mean)))
}

/// Ligne d'un constat : étiquette, valeur, références et z.
#[must_use]
pub fn finding_line(finding: &Finding) -> String {
    let tag = if finding.z < 0.0 {
        "[ALERTE]"
    } else {
        "[OK]    "
    };
    let label = format!(
        "{} : {}",
        label_of(finding.metric),
        shown(finding.metric, finding.value)
    );
    let refs: Vec<String> = [
        reference_text(finding.metric, finding.norm.as_ref(), "norme"),
        reference_text(finding.metric, finding.objective.as_ref(), "objectif"),
    ]
    .into_iter()
    .flatten()
    .collect();
    format!(
        "{tag} {label:<LABEL_WIDTH$} ({})  z {:+.1}",
        refs.join(", "),
        finding.z
    )
}

/// Rapport de fin de partie (maquette §6.1). `name_of` donne le nom d'un champion ; `predicted` et
/// `duel` viennent de la prédiction de draft si elle existe.
#[must_use]
pub fn game_report(
    analysis: &GameAnalysis,
    name_of: &dyn Fn(i64) -> String,
    predicted: Option<f64>,
    duel: Option<f64>,
) -> Vec<String> {
    let queue = QUEUE_NAMES
        .iter()
        .find(|(id, _)| *id == analysis.queue_id)
        .map_or_else(|| analysis.queue_id.to_string(), |(_, n)| (*n).to_owned());
    let opponent = analysis
        .opponent_champion_id
        .filter(|c| *c != 0)
        .map_or_else(String::new, |c| format!(" vs {}", name_of(c)));
    let mut lines = vec![format!(
        "[DATA] Fin de partie : {} {}{opponent}, {} ({} min, {queue})",
        name_of(analysis.champion_id),
        analysis.role.map_or("?", Role::as_str),
        if analysis.win { "victoire" } else { "défaite" },
        analysis.duration_s.div_euclid(60),
    )];
    let mut context = Vec::new();
    if let Some(predicted) = predicted {
        context.push(format!("{:.0}% prédit", predicted * 100.0));
    }
    if let Some(duel) = duel {
        let side = if duel > 0.0 {
            "favorable"
        } else {
            "défavorable"
        };
        let lane = analysis
            .values
            .get("gold_diff_15")
            .map_or_else(String::new, |gold| format!(", écart d'or @15 {gold:+.0}"));
        context.push(format!("duel {side} ({duel:+.1} pts){lane}"));
    }
    if !context.is_empty() {
        lines.push(format!("  Draft : {}", context.join(", ")));
    }
    if analysis.role.is_none() {
        lines.push("[INFO] Poste inconnu pour cette partie : aucun constat".to_owned());
    } else if analysis.negatives.is_empty() && analysis.positives.is_empty() {
        if analysis.norm_n < MIN_NORM_SAMPLE {
            lines.push(format!(
                "[INFO] Norme en construction ({}/{MIN_NORM_SAMPLE} parties en {}) : aucun verdict",
                analysis.norm_n,
                analysis.role.map_or("?", Role::as_str)
            ));
        } else {
            lines.push("[INFO] Aucun écart marquant face à la norme".to_owned());
        }
    }
    lines.extend(
        analysis
            .negatives
            .iter()
            .chain(&analysis.positives)
            .map(finding_line),
    );
    lines
}

/// Bilan : LP, progrès et reculs, schémas, profil, axes (§7.4), du dernier compte vu (SPEC-57).
///
/// # Errors
///
/// [`ModelError::Db`] sur une erreur de base, [`ModelError::InvalidRow`] si un poste stocké n'en
/// est pas un.
#[allow(clippy::too_many_lines)] // port ligne à ligne de `review`, lu contre le Python
pub async fn review(db: &Db) -> Result<Vec<String>, ModelError> {
    let account = played_account(db, None).await?;
    let roles = player_roles(db, account).await?;
    let mut main: Option<&(String, i64)> = None;
    for entry in &roles {
        if main.is_none_or(|best| entry.1 > best.1) {
            main = Some(entry);
        }
    }
    let Some((main_name, main_games)) = main else {
        return Ok(vec![
            "[INFO] Bilan : aucune partie analysée pour l'instant".to_owned(),
        ]);
    };
    let role: Role = main_name
        .parse()
        .map_err(|_| ModelError::InvalidRow(format!("poste inconnu : {main_name}")))?;
    let history = player_history(db, account, Some(role.as_str()), HISTORY_LIMIT).await?;
    let total: i64 = roles.iter().map(|(_, n)| n).sum();
    let bar = "=".repeat(80);
    let mut lines = vec![
        bar.clone(),
        format!(
            "BILAN DU COACH DE GAMEPLAY - {total} parties analysées, poste principal : \
             {role} ({main_games})"
        ),
        bar.clone(),
    ];

    let snapshots = rank_snapshots(db, rank_account(db).await?).await?;
    for change in lp_changes(&snapshots) {
        let (first, last) = (&change.first, &change.last);
        lines.push(format!(
            "  LP {} : {} {} {} -> {} {} {} ({:+} LP depuis le {})",
            change.queue,
            first.tier,
            first.division.as_deref().unwrap_or(""),
            first.lp,
            last.tier,
            last.division.as_deref().unwrap_or(""),
            last.lp,
            change.delta,
            first.captured.chars().take(10).collect::<String>(),
        ));
    }

    let moving: Vec<_> = trends(&history, role)
        .into_iter()
        .filter(|t| t.verdict() != "stable")
        .collect();
    lines.push(
        "\n  Progrès et reculs (valeur brute, dernières parties contre celles d'avant) :"
            .to_owned(),
    );
    if moving.is_empty() {
        lines.push(
            "    rien de net pour l'instant (écarts dans le bruit, ou trop peu de parties)"
                .to_owned(),
        );
    }
    lines.extend(moving.iter().map(|t| {
        format!(
            "    {:<8} {} : {} -> {}",
            t.verdict(),
            label_of(t.metric),
            shown(t.metric, t.before),
            shown(t.metric, t.after)
        )
    }));

    let found = patterns(&history, role);
    lines.push(format!(
        "\n  Schémas sur les {RECURRENCE_WINDOW} dernières parties (face à la norme) :"
    ));
    if found.is_empty() {
        lines.push("    aucun schéma significatif".to_owned());
    }
    lines.extend(found.iter().map(|p| {
        format!(
            "    {:<9} {} : {}/{} parties",
            if p.polarity == "negative" {
                "faiblesse"
            } else {
                "force"
            },
            label_of(p.metric),
            p.count,
            p.games
        )
    }));

    let means = profile(&history, role);
    if means.is_empty() {
        lines.push(format!(
            "\n  Profil : norme en construction (il faut {MIN_NORM_SAMPLE} parties par poste)"
        ));
    } else {
        lines.push("\n  Profil moyen face à la norme (z) :".to_owned());
        let first = &means[..means.len().min(3)];
        let last = &means[means.len().saturating_sub(3)..];
        lines.extend(
            first
                .iter()
                .chain(last.iter().filter(|m| first.iter().all(|f| f.0 != m.0)))
                .map(|(name, z, n)| {
                    format!(
                        "    {:<LABEL_WIDTH$} {z:+.1}  ({n} parties)",
                        label_of(name)
                    )
                }),
        );
    }

    let impacts: Vec<ReviewRow> = player_impact(
        db,
        account,
        i64::try_from(RECURRENCE_WINDOW).unwrap_or(i64::MAX),
    )
    .await?
    .into_iter()
    .map(|r| ReviewRow {
        game_id: r.game_id,
        event_type: r.event_type,
        delta_p: r.delta_p,
    })
    .collect();
    lines.extend(impact_review(&impacts));

    let proposal = propose(db, account, role).await?;
    lines.push("\n  Axes de travail :".to_owned());
    let goals = ls_db::repo::coaching::goals(db, Some("active")).await?;
    if goals.is_empty() {
        lines.push("    aucun axe actif".to_owned());
    }
    lines.extend(goals.iter().map(|g| format!("    {}", describe(g))));
    if let Some(proposal) = proposal {
        lines.push(format!("  {proposal}"));
    }
    lines.push(bar);
    Ok(lines)
}
