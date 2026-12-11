//! Avis de calibration du Live Coach (`draft/calibration_notice.py`, SPEC-12), partie pure : quand
//! relancer le diagnostic ([`should_trigger`]), ce qu'il propose ([`diagnose`]) et la ligne qui le
//! montre ([`format_proposal`]). La lecture des prédictions, l'écriture de `calibration.json`
//! (`apply_proposal`) et la synthèse console `format_summary` (elle imprime la courbe de calibration,
//! que `ls-model` ne rend pas) relèvent de la phase 5.

use ls_domain::config::analysis::{K_INTRINSIC, K_MATCHUP, K_SYNERGY, MIN_ROWS_FOR_CALIBRATION};
use ls_domain::config::draft::{
    AUTO_CALIBRATION_CHECK_INTERVAL, CALIBRATION_APPLY_MIN_ROWS, CALIBRATION_CI_CONFIDENCE,
    CALIBRATION_CI_RESAMPLES, CALIBRATION_CI_SEED, MODEL_VERSION,
};
use ls_model::calibration::{Row, scale_interval, suggest_scale};

/// Réglage candidat, à appliquer si l'utilisateur répond `o`.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    /// Facteur d'échelle suggéré.
    pub scale: f64,
    /// Borne basse de son intervalle de confiance.
    pub low: f64,
    /// Borne haute de son intervalle de confiance.
    pub high: f64,
    /// `K_MATCHUP` mis à l'échelle.
    pub k_matchup: f64,
    /// `K_SYNERGY` mis à l'échelle.
    pub k_synergy: f64,
    /// `K_INTRINSIC` mis à l'échelle.
    pub k_intrinsic: f64,
    /// Version du modèle sous laquelle ces K seraient journalisés.
    pub model_version: String,
}

/// Facteur, intervalle et proposition calculés sur un jeu de lignes.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    /// Nombre de prédictions labellisées.
    pub n: usize,
    /// Facteur d'échelle suggéré.
    pub scale: f64,
    /// Borne basse de l'intervalle.
    pub low: f64,
    /// Borne haute de l'intervalle.
    pub high: f64,
    /// La proposition ; `None` : voir `refusal`.
    pub proposal: Option<Proposal>,
    /// Raison du refus, en français ; `None` s'il y a une proposition.
    pub refusal: Option<String>,
}

/// Vrai si passer de `before_count` à `after_count` prédictions labellisées (sous la version du
/// modèle courante) franchit `MIN_ROWS_FOR_CALIBRATION`, ou un multiple ultérieur de
/// `AUTO_CALIBRATION_CHECK_INTERVAL` (`should_trigger`).
///
/// Un lot qui résout plusieurs prédictions d'un coup peut sauter plus d'un multiple : l'avis se
/// déclenche une seule fois, avec le total à jour.
#[must_use]
pub fn should_trigger(before_count: i64, after_count: i64) -> bool {
    if after_count < MIN_ROWS_FOR_CALIBRATION {
        return false;
    }
    if before_count < MIN_ROWS_FOR_CALIBRATION {
        return true;
    }
    let interval = AUTO_CALIBRATION_CHECK_INTERVAL;
    (before_count - MIN_ROWS_FOR_CALIBRATION).div_euclid(interval)
        != (after_count - MIN_ROWS_FOR_CALIBRATION).div_euclid(interval)
}

/// `spec13-v1` -> `spec13-v1+cal1` -> `spec13-v1+cal2` : une calibration appliquée change toujours
/// la version du modèle, pour ne jamais mélanger les prédictions de deux réglages
/// (`calibration_overrides.next_version`).
#[must_use]
pub fn next_version(version: &str) -> String {
    let numbered = version.rfind("+cal").and_then(|start| {
        let digits = &version[start + "+cal".len()..];
        let all_digits = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
        let number: u64 = digits.parse().ok().filter(|_| all_digits)?;
        Some((&version[..start], number))
    });
    match numbered {
        Some((base, number)) => format!("{base}+cal{}", number + 1),
        None => format!("{version}+cal1"),
    }
}

/// Facteur, intervalle et proposition (règle de `build_proposal`) sur des lignes déjà lues.
///
/// Une proposition exige au moins `CALIBRATION_APPLY_MIN_ROWS` parties et un intervalle de confiance
/// du facteur qui exclut 1,0 sans atteindre 0 : sinon appliquer un réglage reviendrait à ajuster du
/// bruit. `refusal` dit la première raison qui s'applique.
#[must_use]
pub fn diagnose(rows: &[Row], model_version: &str) -> Diagnostic {
    let scale = suggest_scale(rows);
    let (low, high) = scale_interval(
        rows,
        CALIBRATION_CI_CONFIDENCE,
        CALIBRATION_CI_RESAMPLES,
        CALIBRATION_CI_SEED,
    )
    .unwrap_or((scale, scale));
    let n = rows.len();
    let refusal = if n < CALIBRATION_APPLY_MIN_ROWS {
        Some(format!(
            "{n} issues sur {CALIBRATION_APPLY_MIN_ROWS} nécessaires"
        ))
    } else if low <= 0.0 {
        Some(
            "L'intervalle atteint 0 : les prédictions ne séparent pas les victoires des défaites"
                .to_owned(),
        )
    } else if low <= 1.0 && 1.0 <= high {
        Some("L'intervalle contient 1,0 : un réglage ajusterait du bruit".to_owned())
    } else {
        None
    };
    let proposal = refusal.is_none().then(|| Proposal {
        scale,
        low,
        high,
        k_matchup: K_MATCHUP * scale,
        k_synergy: K_SYNERGY * scale,
        k_intrinsic: K_INTRINSIC * scale,
        model_version: next_version(model_version),
    });
    Diagnostic {
        n,
        scale,
        low,
        high,
        proposal,
        refusal,
    }
}

/// Les deux lignes de la console qui montrent la proposition et demandent la réponse
/// (`format_proposal`). Les versions sont entre apostrophes, comme le `repr` du Python.
#[must_use]
pub fn format_proposal(proposal: &Proposal) -> String {
    format!(
        "[CALIBRATE] Réglage proposé : K_MATCHUP {K_MATCHUP:.2} -> {:.2}, K_SYNERGY {K_SYNERGY:.2} -> \
         {:.2}, K_INTRINSIC {K_INTRINSIC:.2} -> {:.2}, MODEL_VERSION '{MODEL_VERSION}' -> '{}'.\n\
         [CALIBRATE] Appliquer ? (o/n)",
        proposal.k_matchup, proposal.k_synergy, proposal.k_intrinsic, proposal.model_version,
    )
}
