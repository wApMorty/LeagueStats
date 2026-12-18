//! L'écran Progression d'un poste : grille, verdicts de `trends` et schémas de `patterns`
//! (`progression_view` de `src/client/data.py`, SPEC-21 §4.4). Sous `MIN_TREND_SAMPLE` parties, aucun
//! verdict : l'ignorance reste visible.

use ls_db::repo::coaching::HistoryRow;
use ls_domain::Role;
use ls_domain::config::client::{
    PROGRESSION_ROLE_HUES, PROGRESSION_ROW_HUES, PROGRESSION_SPARK_POINTS, PROGRESSION_SPARK_SIZE,
    PROGRESSION_SPARK_WINDOW, PROGRESSION_Z_RANGE, ROLE_LABELS,
};
use ls_domain::config::coaching::{MIN_NORM_SAMPLE, MIN_TREND_SAMPLE, RECURRENCE_WINDOW};
use ls_domain::view::{PatternLine, ProgressRow, ProgressionView, RoleChip, RowVerdict};
use ls_model::coaching::grid::grid_weights;
use ls_model::coaching::metrics::{format_value, metric};
use ls_model::coaching::progression::{Pattern, Trend, patterns, trends};
use ls_model::stats::py_sum;

use super::charts::{Spark, SparkLine, sparkline};

/// Description de la tendance d'une métrique.
const SPARK_DESC: &str =
    "Moyenne glissante de l'écart à la norme (trait plein) et à l'objectif (pointillé)";

/// Libellé d'un poste, ou le poste tel quel s'il est inconnu.
fn role_label(role: &str) -> &str {
    ROLE_LABELS
        .iter()
        .find(|(known, _)| *known == role)
        .map_or(role, |(_, label)| label)
}

/// Le poste le plus joué (le premier de l'ordre des postes à égalité), Top sans partie (`default_role`).
fn default_role(roles: &[(String, i64)]) -> Role {
    let played = |role: Role| {
        roles
            .iter()
            .find(|(name, _)| name == role.as_str())
            .map_or(0, |(_, n)| *n)
    };
    let mut best = Role::Top;
    for role in Role::ALL {
        if played(role) > played(best) {
            best = role;
        }
    }
    best
}

/// Le poste affiché : celui de l'adresse s'il est connu, sinon le plus joué.
#[must_use]
pub fn shown_role(roles: &[(String, i64)], requested: Option<&str>) -> Role {
    requested
        .and_then(|name| name.parse().ok())
        .unwrap_or_else(|| default_role(roles))
}

/// Moyenne de `values`, `None` si vide (`statistics.mean`).
fn mean(values: &[f64]) -> Option<f64> {
    #[allow(clippy::cast_precision_loss)]
    (!values.is_empty()).then(|| py_sum(values.iter().copied()) / values.len() as f64)
}

/// Moyenne glissante : chaque point moyenne les `window` valeurs qui le précèdent, lui compris (`rolling`).
fn rolling(values: &[f64], window: usize) -> Vec<f64> {
    (0..values.len())
        .filter_map(|i| mean(&values[(i + 1).saturating_sub(window)..=i]))
        .collect()
}

/// Une norme fiable : au moins `MIN_NORM_SAMPLE` valeurs.
fn reliable_norm(row: &HistoryRow) -> bool {
    row.norm_n
        .is_some_and(|n| usize::try_from(n).is_ok_and(|n| n >= MIN_NORM_SAMPLE))
}

/// `(norme, objectif)` les plus récents de la métrique, « — » quand il n'y en a pas : une norme sous
/// `MIN_NORM_SAMPLE` parties est en construction, et la plupart des métriques n'ont pas d'objectif.
fn reference(series: &[&HistoryRow], name: &str) -> (String, String) {
    let norm = series
        .iter()
        .find(|r| r.norm_mean.is_some() && reliable_norm(r))
        .and_then(|r| r.norm_mean);
    let objective = series.iter().find_map(|r| r.objective_value);
    let zero_sum = metric(name).is_some_and(|m| m.zero_sum);
    let shown = match norm {
        None => "—".to_owned(),
        Some(norm) if zero_sum && norm == 0.0 => "0".to_owned(),
        Some(norm) => format_value(name, norm).unwrap_or_default(),
    };
    let objective = objective.map_or_else(
        || "—".to_owned(),
        |value| format_value(name, value).unwrap_or_default(),
    );
    (shown, objective)
}

/// Le verdict de `trends`, ou la raison de son absence : `trends` compare deux moitiés de
/// `MIN_TREND_SAMPLE` parties, il en faut donc le double (`_verdict`).
fn verdict(trend: Option<&Trend>, games: usize) -> RowVerdict {
    let (kind, text) = match trend.map(Trend::verdict) {
        Some("progrès") => ("up", "en progrès".to_owned()),
        Some("recul") => ("down", "en recul".to_owned()),
        Some(_) => ("flat", "stable".to_owned()),
        None if games >= 2 * MIN_TREND_SAMPLE => (
            "none",
            format!("{games} parties, écart nul : pas de verdict"),
        ),
        None => {
            let needed = MIN_TREND_SAMPLE * if games >= MIN_TREND_SAMPLE { 2 } else { 1 };
            ("none", format!("{games}/{needed} parties, pas de verdict"))
        }
    };
    RowVerdict {
        kind: kind.to_owned(),
        text,
    }
}

/// Une ligne de la grille ; `series` : les lignes de la métrique, de la plus récente à la plus ancienne
/// (`_metric_row`).
fn metric_row(
    name: &str,
    weight: i64,
    series: &[&HistoryRow],
    trend: Option<&Trend>,
    index: usize,
) -> ProgressRow {
    let hue = PROGRESSION_ROW_HUES[index % PROGRESSION_ROW_HUES.len()];
    let color = format!("oklch(0.8 0.15 {hue})");
    let recent: Vec<f64> = series
        .iter()
        .take(RECURRENCE_WINDOW)
        .map(|r| r.value)
        .collect();
    let norm_z: Vec<f64> = series
        .iter()
        .rev()
        .filter(|r| reliable_norm(r))
        .filter_map(|r| r.z_norm)
        .collect();
    let objective_z: Vec<f64> = series.iter().rev().filter_map(|r| r.z_objective).collect();
    let smoothed: Vec<Vec<f64>> = [norm_z, objective_z]
        .iter()
        .map(|zs| {
            let rolled = rolling(zs, PROGRESSION_SPARK_WINDOW);
            rolled[rolled.len().saturating_sub(PROGRESSION_SPARK_POINTS)..].to_vec()
        })
        .collect();
    let drawn = [
        (&smoothed[0], &color[..], false),
        (&smoothed[1], "var(--copper)", true),
    ];
    let lines: Vec<SparkLine<'_>> = drawn
        .iter()
        .filter(|(values, ..)| values.len() >= 2)
        .map(|&(values, color, dashed)| SparkLine {
            values,
            color,
            dashed,
            width: 2.0,
        })
        .collect();
    let label = metric(name).map_or(name, |m| m.label);
    let delay = 120 + u32::try_from(index).unwrap_or(0) * 55;
    let (norm, objective) = reference(series, name);
    let title = format!("Tendance de {label}");
    ProgressRow {
        metric: name.to_owned(),
        label: label.to_owned(),
        color: color.clone(),
        weight: if weight == 2 { "●●" } else { "●" }.to_owned(),
        you: mean(&recent).map_or_else(
            || "—".to_owned(),
            |value| format_value(name, value).unwrap_or_default(),
        ),
        norm,
        objective,
        verdict: verdict(trend, series.len()),
        spark: sparkline(
            &lines,
            &Spark {
                size: PROGRESSION_SPARK_SIZE,
                uid: &format!("prog-{name}"),
                title: &title,
                desc: SPARK_DESC,
                y_domain: Some((-PROGRESSION_Z_RANGE, PROGRESSION_Z_RANGE)),
                baseline: Some(0.0),
                trace_ms: 1200,
                delay_ms: delay,
                pad: 4.0,
            },
        ),
        delay,
    }
}

/// Les lignes de la liste des schémas (`_pattern_lines`).
fn pattern_lines(found: &[Pattern], role: Role, games: usize) -> Vec<PatternLine> {
    if found.is_empty() {
        let text = if games < MIN_TREND_SAMPLE {
            format!(
                "Pas assez de parties en {} pour dégager un schéma.",
                role_label(role.as_str())
            )
        } else {
            format!("Aucun schéma significatif sur les {RECURRENCE_WINDOW} dernières parties.")
        };
        return vec![PatternLine {
            text,
            tone: "muted".to_owned(),
        }];
    }
    found
        .iter()
        .map(|p| {
            let weak = p.polarity == "negative";
            PatternLine {
                text: format!(
                    "{} : {}, {} la norme dans {} parties sur {}.",
                    if weak { "Faiblesse" } else { "Force" },
                    metric(p.metric).map_or(p.metric, |m| m.label),
                    if weak { "sous" } else { "au-dessus de" },
                    p.count,
                    p.games
                ),
                tone: if weak { "bad" } else { "good" }.to_owned(),
            }
        })
        .collect()
}

/// L'écran Progression du poste `role`. `roles` : les parties analysées par poste ; `history` : l'historique
/// du joueur à ce poste, de la plus récente à la plus ancienne ligne.
#[must_use]
pub fn progression_view(
    roles: &[(String, i64)],
    history: &[HistoryRow],
    role: Role,
) -> ProgressionView {
    let played = |name: &str| {
        roles
            .iter()
            .find(|(known, _)| known == name)
            .map_or(0, |(_, n)| *n)
    };
    let games = usize::try_from(played(role.as_str())).unwrap_or(0);
    let found = if games > 0 {
        trends(history, role)
    } else {
        Vec::new()
    };
    let rows = if games > 0 {
        grid_weights(role)
            .iter()
            .enumerate()
            .map(|(index, &(name, weight))| {
                let series: Vec<&HistoryRow> =
                    history.iter().filter(|r| r.metric == name).collect();
                let trend = found.iter().find(|t| t.metric == name);
                metric_row(name, weight, &series, trend, index)
            })
            .collect()
    } else {
        Vec::new()
    };
    ProgressionView {
        role: role.as_str().to_owned(),
        role_label: role_label(role.as_str()).to_owned(),
        chips: Role::ALL
            .iter()
            .map(|chip| RoleChip {
                key: chip.as_str().to_owned(),
                label: role_label(chip.as_str()).to_owned(),
                n: played(chip.as_str()),
                hue: PROGRESSION_ROLE_HUES
                    .iter()
                    .find(|(known, _)| *known == chip.as_str())
                    .map_or(0, |(_, hue)| *hue),
                on: *chip == role,
            })
            .collect(),
        games,
        empty: games == 0,
        rows,
        sample_note: if games >= MIN_TREND_SAMPLE {
            format!(
                "Tendance sur une moyenne glissante de {PROGRESSION_SPARK_WINDOW} parties ; verdict \
                 à partir de {} parties.",
                2 * MIN_TREND_SAMPLE
            )
        } else {
            format!("Sous {MIN_TREND_SAMPLE} parties, la grille s'affiche sans verdict.")
        },
        patterns: pattern_lines(
            &if games > 0 {
                patterns(history, role)
            } else {
                Vec::new()
            },
            role,
            games,
        ),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn row(game_id: i64, name: &str, value: f64, z: Option<f64>) -> HistoryRow {
        HistoryRow {
            game_id,
            created_ms: game_id * 1000,
            role: Some("top".to_owned()),
            champion_id: Some(1),
            metric: name.to_owned(),
            value,
            norm_mean: Some(10.0),
            norm_n: Some(30),
            z_norm: z,
            objective_value: None,
            z_objective: None,
        }
    }

    #[test]
    fn le_poste_affiche_est_celui_de_l_adresse_a_defaut_le_plus_joue() {
        let roles = [("jungle".to_owned(), 4), ("support".to_owned(), 9)];
        assert_eq!(shown_role(&roles, None), Role::Support);
        assert_eq!(shown_role(&roles, Some("jungle")), Role::Jungle);
        assert_eq!(shown_role(&roles, Some("nulle part")), Role::Support);
        assert_eq!(shown_role(&[], Some("")), Role::Top);
        // À égalité, le premier de l'ordre des postes.
        let tie = [("middle".to_owned(), 3), ("jungle".to_owned(), 3)];
        assert_eq!(shown_role(&tie, None), Role::Jungle);
    }

    #[test]
    fn la_moyenne_glissante_moyenne_les_valeurs_qui_precedent() {
        assert_eq!(rolling(&[1.0, 3.0, 5.0], 2), [1.0, 2.0, 4.0]);
        assert!(rolling(&[], 3).is_empty());
    }

    #[test]
    fn sans_partie_la_grille_est_vide_et_le_schema_dit_pourquoi() {
        let view = progression_view(&[], &[], Role::Middle);
        assert!(view.empty && view.rows.is_empty());
        assert_eq!(view.games, 0);
        assert_eq!(view.chips.len(), 5);
        assert_eq!(
            view.sample_note,
            "Sous 5 parties, la grille s'affiche sans verdict."
        );
        assert_eq!(
            view.patterns[0].text,
            "Pas assez de parties en Mid pour dégager un schéma."
        );
    }

    #[test]
    #[allow(clippy::cast_precision_loss)]
    fn sous_le_double_de_l_echantillon_le_verdict_dit_ou_en_est_la_grille() {
        let roles = [("top".to_owned(), 3)];
        let history: Vec<HistoryRow> = (0..3)
            .map(|i| row(i, "cs_10", 50.0 + i as f64, Some(0.2)))
            .collect();
        let view = progression_view(&roles, &history, Role::Top);
        let cs = view.rows.iter().find(|r| r.metric == "cs_10").unwrap();
        assert_eq!(cs.verdict.text, "3/5 parties, pas de verdict");
        assert_eq!((cs.norm.as_str(), cs.objective.as_str()), ("10", "—"));
        assert_eq!(cs.weight, "●");
        assert_eq!(cs.you, "51");
        // Une métrique sans ligne : tout est « — ».
        let none = view.rows.iter().find(|r| r.metric == "xp_diff_15").unwrap();
        assert_eq!((none.you.as_str(), none.norm.as_str()), ("—", "—"));
        assert_eq!(none.verdict.text, "0/5 parties, pas de verdict");
    }
}
