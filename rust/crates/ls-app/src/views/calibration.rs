//! L'écran Calibration d'une version du modèle de draft : jamais de mélange de versions (SPEC-05 §7)
//! (`calibration_view` de `src/client/data.py`). Sous `MIN_ROWS_FOR_CALIBRATION` prédictions : le même
//! refus que la console, sans diagramme. Au-delà, le diagnostic complet (facteur, intervalle, verdict) et
//! si « Appliquer » est permis, avec la raison quand il ne l'est pas.

use ls_domain::config::analysis::MIN_ROWS_FOR_CALIBRATION;
use ls_domain::config::client::CALIBRATION_CHART_SIZE;
use ls_domain::config::draft::CALIBRATION_CI_CONFIDENCE;
use ls_domain::view::{CalibrationRow, CalibrationSuggested, CalibrationView, VersionChip};
use ls_draft::calibration_notice::{Proposal, diagnose, next_version};
use ls_model::calibration::{Calibration, Row, brier_score, calibration_buckets};

use super::charts::{RELIABILITY_MARGIN, Reliability, reliability_chart};
use super::text::fr;

/// Ce que lit l'écran : les versions qui ont des issues, celle qu'il montre et ses prédictions.
pub struct Reading<'a> {
    /// Les versions ayant des issues connues, avec leur effectif, de la plus fournie à la moins fournie.
    pub versions: &'a [(String, i64)],
    /// La version montrée (voir [`chosen_version`]).
    pub chosen: Option<&'a str>,
    /// Les prédictions de la version montrée.
    pub rows: &'a [Row],
    /// Le réglage en vigueur.
    pub current: &'a Calibration,
    /// Phase du client (`draft`, `game`, `closed`…) : « Appliquer » n'écrit jamais pendant une partie.
    pub phase_kind: &'a str,
}

/// La version montrée : celle de l'adresse si elle a des issues, sinon la version courante si elle en a,
/// sinon la plus fournie.
#[must_use]
pub fn chosen_version(
    versions: &[(String, i64)],
    requested: Option<&str>,
    current: &str,
) -> Option<String> {
    let has = |name: &str| versions.iter().any(|(known, _)| known == name);
    requested
        .filter(|name| has(name))
        .or_else(|| Some(current).filter(|name| has(name)))
        .map(str::to_owned)
        .or_else(|| versions.first().map(|(name, _)| name.clone()))
}

/// Raison qui grise une action pendant une draft ou une partie, `None` hors de ces phases (`phase_reason`).
#[must_use]
pub fn phase_reason(phase_kind: &str) -> Option<&'static str> {
    match phase_kind {
        "draft" => Some("Sélection des champions en cours"),
        "game" => Some("Partie en cours"),
        _ => None,
    }
}

/// Nombre à la française, avec le vrai signe moins (U+2212) quand il est négatif (`_signed_num`).
fn signed_num(value: f64) -> String {
    format!(
        "{}{}",
        if value < 0.0 { "−" } else { "" },
        fr(value.abs(), 2)
    )
}

/// Phrase qui dit dans quel sens le facteur d'échelle corrige le modèle (`_scale_verdict`).
fn scale_verdict(scale: f64) -> &'static str {
    if scale <= 0.0 {
        "aucun signal : aucun réglage de K ne corrige cela"
    } else if (scale - 1.0).abs() < 0.05 {
        "proche de 1 : K raisonnables"
    } else if scale > 1.0 {
        "le modèle devrait être plus confiant"
    } else {
        "le modèle devrait être plus prudent"
    }
}

/// « 0,68 → 0,72 » : le K en vigueur puis le K mis à l'échelle.
fn arrow(current: f64, scale: f64) -> String {
    format!("{} → {}", fr(current, 2), fr(current * scale, 2))
}

/// L'écran vide : aucune version, ou une version sous le seuil.
fn base(reading: &Reading<'_>) -> CalibrationView {
    CalibrationView {
        empty: reading.chosen.is_none(),
        version: reading.chosen.map(str::to_owned),
        current: reading.current.version.clone(),
        versions: reading
            .versions
            .iter()
            .map(|(name, count)| VersionChip {
                name: name.clone(),
                count: *count,
                on: Some(name.as_str()) == reading.chosen,
            })
            .collect(),
        minimum: MIN_ROWS_FOR_CALIBRATION,
        n: 0,
        enough: false,
        chart: None,
        table: Vec::new(),
        brier: None,
        scale: None,
        interval: None,
        confidence: None,
        verdict: None,
        suggested: None,
        can_apply: false,
        apply_reason: None,
        message: None,
    }
}

/// L'écran Calibration, et la proposition qu'« Appliquer » écrirait (`None` si la vue l'interdit).
#[must_use]
pub fn calibration_view(reading: &Reading<'_>) -> (CalibrationView, Option<Proposal>) {
    let mut view = base(reading);
    let Some(chosen) = reading.chosen else {
        return (view, None);
    };
    let rows = reading.rows;
    view.n = rows.len();
    let enough = i64::try_from(rows.len()).is_ok_and(|n| n >= MIN_ROWS_FOR_CALIBRATION);
    let Some(brier) = brier_score(rows).filter(|_| enough) else {
        return (view, None);
    };
    let current = reading.current;
    let buckets = calibration_buckets(rows);
    let diagnostic = diagnose(rows, current);
    view.enough = true;
    view.scale = Some(fr(diagnostic.scale, 3));
    view.interval = Some(format!(
        "[{} ; {}]",
        signed_num(diagnostic.low),
        signed_num(diagnostic.high)
    ));
    view.confidence = Some(format!(
        "{} %",
        (CALIBRATION_CI_CONFIDENCE * 100.0).round_ties_even()
    ));
    view.verdict = Some(scale_verdict(diagnostic.scale).to_owned());
    view.brier = Some(fr(brier, 4));
    view.table = buckets
        .iter()
        .map(|bucket| {
            let shown = |value: Option<f64>| {
                value.map_or_else(|| "—".to_owned(), |v| format!("{} %", fr(v * 100.0, 1)))
            };
            CalibrationRow {
                range: format!("{} à {} %", bucket.lo, bucket.hi),
                n: bucket.n,
                predicted: shown(bucket.predicted),
                observed: shown(bucket.observed),
            }
        })
        .collect();
    let points: Vec<(f64, f64, i64)> = buckets
        .iter()
        .filter_map(|b| {
            Some((
                b.predicted?,
                b.observed?,
                i64::try_from(b.n).unwrap_or(i64::MAX),
            ))
        })
        .collect();
    view.chart = Some(reliability_chart(
        &points,
        &Reliability {
            size: CALIBRATION_CHART_SIZE,
            uid: "calibration",
            title: "Diagramme de fiabilité",
            desc: &format!(
                "Probabilité prédite contre fréquence observée, {} prédictions du modèle {chosen}, \
                 Brier {}",
                rows.len(),
                fr(brier, 4)
            ),
            margin: RELIABILITY_MARGIN,
        },
    ));
    let is_current = chosen == current.version;
    if is_current {
        let scale = diagnostic.scale;
        view.suggested = Some(CalibrationSuggested {
            k_matchup: arrow(current.k_matchup, scale),
            k_synergy: arrow(current.k_synergy, scale),
            k_intrinsic: arrow(current.k_intrinsic, scale),
            version: format!("{} → {}", current.version, next_version(&current.version)),
        });
    }
    view.apply_reason = if is_current {
        phase_reason(reading.phase_kind)
            .map(str::to_owned)
            .or(diagnostic.refusal)
    } else {
        Some(format!(
            "Seule la version courante {} se règle",
            current.version
        ))
    };
    view.can_apply = view.apply_reason.is_none();
    let proposal = diagnostic.proposal.filter(|_| view.can_apply);
    (view, proposal)
}

/// Le message d'une application réussie : les K d'avant et d'après, et la version (`calibration_appliquer`).
#[must_use]
pub fn applied_message(before: &Calibration, proposal: &Proposal) -> String {
    format!(
        "Réglage appliqué : K_MATCHUP {} → {}, K_SYNERGY {} → {}, K_INTRINSIC {} → {}, version {}.",
        fr(before.k_matchup, 2),
        fr(proposal.k_matchup, 2),
        fr(before.k_synergy, 2),
        fr(proposal.k_synergy, 2),
        fr(before.k_intrinsic, 2),
        fr(proposal.k_intrinsic, 2),
        proposal.model_version
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn versions() -> Vec<(String, i64)> {
        vec![("wp-b".to_owned(), 9), ("spec43-v1".to_owned(), 5)]
    }

    #[test]
    fn la_version_montree_suit_l_adresse_puis_la_courante_puis_la_plus_fournie() {
        let v = versions();
        assert_eq!(
            chosen_version(&v, Some("spec43-v1"), "spec43-v1").as_deref(),
            Some("spec43-v1")
        );
        assert_eq!(
            chosen_version(&v, Some("inconnue"), "spec43-v1").as_deref(),
            Some("spec43-v1")
        );
        assert_eq!(chosen_version(&v, None, "autre").as_deref(), Some("wp-b"));
        assert_eq!(chosen_version(&[], Some("wp-b"), "spec43-v1"), None);
    }

    #[test]
    fn sans_version_ou_sous_le_seuil_il_n_y_a_ni_diagramme_ni_application() {
        let current = Calibration::default();
        let empty = Reading {
            versions: &[],
            chosen: None,
            rows: &[],
            current: &current,
            phase_kind: "closed",
        };
        let (view, proposal) = calibration_view(&empty);
        assert!(view.empty && !view.enough && view.chart.is_none() && proposal.is_none());
        let few: Vec<Row> = (0..29).map(|i| (0.5, i64::from(i % 2 == 0))).collect();
        let v = versions();
        let (view, proposal) = calibration_view(&Reading {
            versions: &v,
            chosen: Some("wp-b"),
            rows: &few,
            current: &current,
            phase_kind: "closed",
        });
        assert!(!view.empty && !view.enough);
        assert_eq!((view.n, view.minimum), (29, 30));
        assert!(view.chart.is_none() && !view.can_apply && proposal.is_none());
        assert!(view.versions[0].on && !view.versions[1].on);
    }

    #[test]
    fn une_autre_version_que_la_courante_ne_se_regle_pas() {
        let current = Calibration::default();
        let rows: Vec<Row> = (0..40)
            .map(|i| (0.3 + f64::from(i) * 0.01, i64::from(i % 2)))
            .collect();
        let v = versions();
        let (view, proposal) = calibration_view(&Reading {
            versions: &v,
            chosen: Some("wp-b"),
            rows: &rows,
            current: &current,
            phase_kind: "closed",
        });
        assert!(view.enough && view.chart.is_some());
        assert!(view.suggested.is_none() && !view.can_apply && proposal.is_none());
        assert_eq!(
            view.apply_reason.as_deref(),
            Some("Seule la version courante spec43-v1 se règle")
        );
        assert_eq!(view.confidence.as_deref(), Some("90 %"));
        assert_eq!(view.table.len(), 10);
    }

    #[test]
    fn pendant_une_draft_ou_une_partie_l_application_est_grisee_avec_sa_raison() {
        let current = Calibration::default();
        // Des prédictions très en dessous des issues : le facteur est net, l'intervalle exclut 1.
        let rows: Vec<Row> = (0..60)
            .map(|i| (if i % 2 == 0 { 0.62 } else { 0.38 }, i64::from(i % 2 == 0)))
            .collect();
        let v = vec![("spec43-v1".to_owned(), 60)];
        let read = |phase_kind| {
            calibration_view(&Reading {
                versions: &v,
                chosen: Some("spec43-v1"),
                rows: &rows,
                current: &current,
                phase_kind,
            })
        };
        let (idle, proposal) = read("closed");
        assert!(idle.suggested.is_some());
        assert_eq!(idle.can_apply, proposal.is_some());
        let (draft, proposal) = read("draft");
        assert_eq!(
            draft.apply_reason.as_deref(),
            Some("Sélection des champions en cours")
        );
        assert!(!draft.can_apply && proposal.is_none());
        let (game, _) = read("game");
        assert_eq!(game.apply_reason.as_deref(), Some("Partie en cours"));
    }
}
