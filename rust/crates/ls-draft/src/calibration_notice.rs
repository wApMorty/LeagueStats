//! Avis de calibration du Live Coach (`draft/calibration_notice.py`, SPEC-12), partie pure : quand
//! relancer le diagnostic ([`should_trigger`]), ce qu'il propose ([`diagnose`]) et la ligne qui le
//! montre ([`format_proposal`]), et son application ([`apply`] : l'artefact `calibration`, qui
//! remplace `calibration.json`). La synthèse console `format_summary` (elle imprime la courbe de
//! calibration, que `ls-model` ne rend pas) n'est pas portée.

use ls_db::repo::artifacts::{ArtifactRow, insert_artifacts};
use ls_db::{Db, DbError};
use ls_domain::config::analysis::MIN_ROWS_FOR_CALIBRATION;
use ls_domain::config::draft::{
    AUTO_CALIBRATION_CHECK_INTERVAL, CALIBRATION_APPLY_MIN_ROWS, CALIBRATION_CI_CONFIDENCE,
    CALIBRATION_CI_RESAMPLES, CALIBRATION_CI_SEED,
};
use ls_model::calibration::{
    CALIBRATION_ARTIFACT, Calibration, Row, scale_interval, suggest_scale,
};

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

/// Facteur, intervalle et proposition (règle de `build_proposal`) sur des lignes déjà lues, journalisées
/// sous le réglage `current`.
///
/// Une proposition exige au moins `CALIBRATION_APPLY_MIN_ROWS` parties et un intervalle de confiance
/// du facteur qui exclut 1,0 sans atteindre 0 : sinon appliquer un réglage reviendrait à ajuster du
/// bruit. `refusal` dit la première raison qui s'applique.
#[must_use]
pub fn diagnose(rows: &[Row], current: &Calibration) -> Diagnostic {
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
        k_matchup: current.k_matchup * scale,
        k_synergy: current.k_synergy * scale,
        k_intrinsic: current.k_intrinsic * scale,
        model_version: next_version(&current.version),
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
/// (`format_proposal`), du réglage `current` à la proposition. Les versions sont entre apostrophes,
/// comme le `repr` du Python.
#[must_use]
pub fn format_proposal(current: &Calibration, proposal: &Proposal) -> String {
    format!(
        "[CALIBRATE] Réglage proposé : K_MATCHUP {:.2} -> {:.2}, K_SYNERGY {:.2} -> {:.2}, \
         K_INTRINSIC {:.2} -> {:.2}, MODEL_VERSION '{}' -> '{}'.\n\
         [CALIBRATE] Appliquer ? (o/n)",
        current.k_matchup,
        proposal.k_matchup,
        current.k_synergy,
        proposal.k_synergy,
        current.k_intrinsic,
        proposal.k_intrinsic,
        current.version,
        proposal.model_version,
    )
}

/// Applique la proposition (`apply_proposal`) : un nouvel artefact `calibration`, lu par la prochaine
/// draft et le prochain rafraîchissement. Rend le réglage écrit.
///
/// # Errors
///
/// Erreur `sqlx` : rien n'est écrit, le réglage en vigueur reste.
pub async fn apply(db: &Db, proposal: &Proposal, now_ms: i64) -> Result<Calibration, DbError> {
    let written = Calibration {
        k_matchup: proposal.k_matchup,
        k_synergy: proposal.k_synergy,
        version: proposal.model_version.clone(),
        k_intrinsic: proposal.k_intrinsic,
    };
    let row = ArtifactRow {
        name: CALIBRATION_ARTIFACT.to_owned(),
        version: written.version.clone(),
        content: written.to_json(),
        created_ms: now_ms,
    };
    let mut conn = db.pool().acquire().await?;
    insert_artifacts(&mut conn, &[row]).await?;
    Ok(written)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use ls_db::Db;
    use ls_domain::config::draft::DEFAULT_MODEL_VERSION;

    use super::*;

    fn proposal(version: &str) -> Proposal {
        Proposal {
            scale: 1.5,
            low: 1.2,
            high: 1.8,
            k_matchup: 1.02,
            k_synergy: 2.235,
            k_intrinsic: 1.245,
            model_version: version.to_owned(),
        }
    }

    #[tokio::test]
    async fn sans_artefact_les_k_du_code_et_une_calibration_appliquee_est_lue() {
        let db = Db::open_in_memory().await.unwrap();
        assert_eq!(Calibration::load(&db).await, Calibration::default());
        let version = next_version(DEFAULT_MODEL_VERSION);
        let written = apply(&db, &proposal(&version), 1_000).await.unwrap();
        let read = Calibration::load(&db).await;
        assert_eq!(read, written);
        assert_eq!(
            (read.k_matchup, read.version.as_str()),
            (1.02, version.as_str())
        );
        // La suivante part du réglage appliqué.
        let found = diagnose(&[], &read);
        assert!(found.proposal.is_none());
        let line = format_proposal(&read, &proposal(&next_version(&version)));
        assert!(line.contains("K_MATCHUP 1.02 -> 1.02"), "{line}");
        assert!(
            line.contains("'spec43-v1+cal1' -> 'spec43-v1+cal2'"),
            "{line}"
        );
    }

    #[tokio::test]
    async fn un_artefact_d_une_autre_base_de_version_est_ignore() {
        let db = Db::open_in_memory().await.unwrap();
        apply(&db, &proposal("spec13-v1+cal3"), 1_000)
            .await
            .unwrap();
        assert_eq!(Calibration::load(&db).await, Calibration::default());
    }
}
