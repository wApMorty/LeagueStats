//! Mathématiques de calibration du modèle log-odds (`analysis/calibration.py`, SPEC-05 B7, SPEC-12,
//! SPEC-18) : buckets par décile, score de Brier, échelle de Platt par Newton amorti, intervalle
//! bootstrap, AUC. La lecture des prédictions reste au Python ; `calibration_curve` (texte) n'est
//! pas porté (rendu en `ls-ui`).
//!
//! [`Calibration`] porte les K du logit de draft et la version du modèle en vigueur : les valeurs du
//! code, ou celles du dernier artefact `calibration` (`calibration_overrides.py`).

use std::cmp::Ordering;

use ls_db::Db;
use ls_db::repo::artifacts::latest_artifact;
use ls_domain::config::analysis::{DEFAULT_K_INTRINSIC, DEFAULT_K_MATCHUP, DEFAULT_K_SYNERGY};
use ls_domain::config::draft::DEFAULT_MODEL_VERSION;
use serde::{Deserialize, Serialize};

use crate::stats::{PyRandom, logit, py_sum};

/// Nom de l'artefact de calibration en base.
pub const CALIBRATION_ARTIFACT: &str = "calibration";

/// Suffixe de calibration d'une version : `spec43-v1+cal2`.
const CAL_SUFFIX: &str = "+cal";

/// Les K du logit de draft et la version du modèle sous laquelle ses prédictions sont journalisées.
/// Mêmes clés JSON que `calibration.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Calibration {
    /// Poids du delta2 des matchups.
    #[serde(rename = "K_MATCHUP")]
    pub k_matchup: f64,
    /// Poids du delta2 des synergies.
    #[serde(rename = "K_SYNERGY")]
    pub k_synergy: f64,
    /// Version du modèle.
    #[serde(rename = "MODEL_VERSION")]
    pub version: String,
    /// Poids de la force intrinsèque ; absent d'un fichier d'avant SPEC-43 : valeur du code.
    #[serde(rename = "K_INTRINSIC", default = "default_k_intrinsic")]
    pub k_intrinsic: f64,
}

fn default_k_intrinsic() -> f64 {
    DEFAULT_K_INTRINSIC
}

impl Default for Calibration {
    /// Les valeurs du code.
    fn default() -> Self {
        Self {
            k_matchup: DEFAULT_K_MATCHUP,
            k_synergy: DEFAULT_K_SYNERGY,
            version: DEFAULT_MODEL_VERSION.to_owned(),
            k_intrinsic: DEFAULT_K_INTRINSIC,
        }
    }
}

/// `spec43-v1+cal2` -> `spec43-v1` : la version sans son suffixe de calibration (`base_version`).
#[must_use]
pub fn base_version(version: &str) -> &str {
    let Some(start) = version.rfind(CAL_SUFFIX) else {
        return version;
    };
    let digits = &version[start + CAL_SUFFIX.len()..];
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        &version[..start]
    } else {
        version
    }
}

impl Calibration {
    /// Le réglage d'un contenu `calibration.json`, tout ou rien (`load_overrides`) : K finis et
    /// positifs, version non vide. `None` sinon : une version sans ses K ne s'applique jamais seule.
    #[must_use]
    pub fn from_json(text: &str) -> Option<Self> {
        let read: Self = serde_json::from_str(text).ok()?;
        let positive = |k: f64| k.is_finite() && k > 0.0;
        (positive(read.k_matchup)
            && positive(read.k_synergy)
            && positive(read.k_intrinsic)
            && !read.version.trim().is_empty())
        .then_some(read)
    }

    /// Le réglage en vigueur : le dernier artefact `calibration`, s'il est valide et réglé pour la même
    /// base de version que le code (`apply_overrides`) ; sinon les valeurs du code. Une base illisible
    /// rend aussi les valeurs du code : une draft ne s'arrête jamais pour sa calibration.
    pub async fn load(db: &Db) -> Self {
        let stored = match latest_artifact(db, CALIBRATION_ARTIFACT).await {
            Ok(stored) => stored,
            Err(error) => {
                tracing::warn!("[ALERTE] Calibration non lue, valeurs du code : {error}");
                return Self::default();
            }
        };
        let Some(read) = stored.and_then(|row| Self::from_json(&row.content)) else {
            return Self::default();
        };
        if base_version(&read.version) != base_version(DEFAULT_MODEL_VERSION) {
            tracing::info!(
                "[INFO] Calibration ignorée : réglée pour {}, le modèle est {DEFAULT_MODEL_VERSION}",
                read.version
            );
            return Self::default();
        }
        read
    }

    /// Le contenu de l'artefact, aux clés de `calibration.json` ; vide si la sérialisation échouait
    /// (elle ne le peut pas : des nombres et une chaîne).
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

/// Une prédiction labellisée : `(probabilité prédite, issue 0 ou 1)`.
pub type Row = (f64, i64);

/// Nombre d'itérations de Newton de [`suggest_scale`] (défaut du Python).
const SUGGEST_SCALE_ITERATIONS: usize = 50;

/// Un décile de probabilité (`calibration_buckets`).
#[derive(Debug, Clone, PartialEq)]
pub struct Bucket {
    /// Borne basse, en pourcentage.
    pub lo: u32,
    /// Borne haute, en pourcentage.
    pub hi: u32,
    /// Nombre de prédictions dans le décile.
    pub n: usize,
    /// Probabilité prédite moyenne ; `None` si le décile est vide.
    pub predicted: Option<f64>,
    /// Taux de victoire observé ; `None` si le décile est vide.
    pub observed: Option<f64>,
}

/// Indice du décile d'une probabilité : `min(int(p · 10), 9)`. Hors de `[0, 1[`, bornée à 0 ou 9.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn bucket_index(predicted: f64) -> usize {
    ((predicted * 10.0) as usize).min(9)
}

/// Répartit les prédictions en dix déciles (`calibration_buckets`).
#[must_use]
pub fn calibration_buckets(rows: &[Row]) -> Vec<Bucket> {
    let mut buckets: [Vec<Row>; 10] = Default::default();
    for &(predicted, outcome) in rows {
        buckets[bucket_index(predicted)].push((predicted, outcome));
    }
    (0_u32..10)
        .zip(buckets.iter())
        .map(|(i, bucket)| {
            let n = bucket.len();
            #[allow(clippy::cast_precision_loss)]
            let count = n as f64;
            Bucket {
                lo: i * 10,
                hi: (i + 1) * 10,
                n,
                predicted: (n > 0).then(|| py_sum(bucket.iter().map(|r| r.0)) / count),
                observed: (n > 0).then(|| {
                    #[allow(clippy::cast_precision_loss)]
                    let wins = bucket.iter().map(|r| r.1).sum::<i64>() as f64;
                    wins / count
                }),
            }
        })
        .collect()
}

/// Moyenne de `(p − o)²` (`brier_score` : 0 parfait, 0,25 pour 50 % constant). `None` sans
/// prédiction (le Python lève alors `ZeroDivisionError`).
#[must_use]
pub fn brier_score(rows: &[Row]) -> Option<f64> {
    if rows.is_empty() {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let count = rows.len() as f64;
    Some(
        py_sum(rows.iter().map(|&(p, o)| {
            #[allow(clippy::cast_precision_loss)]
            let outcome = o as f64;
            (p - outcome).powf(2.0)
        })) / count,
    )
}

/// Sigmoïde naïve `1 / (1 + e^(−x))`, celle du Python (`_sigmoid`).
fn logistic(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

/// Facteur d'échelle `s` maximisant la vraisemblance de `P = sigmoid(s · logit(p))` (Platt sans
/// ordonnée à l'origine, Newton amorti à `SUGGEST_SCALE_ITERATIONS` pas, `suggest_scale`).
/// `s < 1` : modèle trop confiant ; `s > 1` : trop timide.
#[must_use]
pub fn suggest_scale(rows: &[Row]) -> f64 {
    let logits: Vec<f64> = rows.iter().map(|&(p, _)| logit(p)).collect();
    let outcomes: Vec<i64> = rows.iter().map(|&(_, o)| o).collect();

    let log_likelihood = |scale: f64| {
        let mut total = 0.0_f64;
        for (&x, &y) in logits.iter().zip(&outcomes) {
            let p = logistic(scale * x).clamp(1e-12, 1.0 - 1e-12);
            total += if y != 0 { p.ln() } else { (1.0 - p).ln() };
        }
        total
    };

    let mut scale = 1.0_f64;
    for _ in 0..SUGGEST_SCALE_ITERATIONS {
        let probs: Vec<f64> = logits.iter().map(|&x| logistic(scale * x)).collect();
        let gradient = py_sum(
            logits
                .iter()
                .zip(&outcomes)
                .zip(&probs)
                .map(|((&x, &y), &p)| {
                    #[allow(clippy::cast_precision_loss)]
                    let outcome = y as f64;
                    (outcome - p) * x
                }),
        );
        let hessian = py_sum(
            logits
                .iter()
                .zip(&probs)
                .map(|(&x, &p)| p * (1.0 - p) * x * x),
        );
        if hessian < 1e-12 {
            break;
        }
        // Pas de Newton divisé par deux tant qu'il ne fait pas monter la vraisemblance.
        let mut step = gradient / hessian;
        let current = log_likelihood(scale);
        while step.abs() > 1e-9 && log_likelihood(scale + step) < current {
            step /= 2.0;
        }
        scale += step;
        if step.abs() < 1e-9 {
            break;
        }
    }
    scale
}

/// Intervalle bootstrap de [`suggest_scale`] : `resamples` rééchantillons tirés par
/// `PyRandom::choice` (graine `seed`), bornes aux rangs `confidence`. `None` sans rééchantillon.
#[must_use]
pub fn scale_interval(
    rows: &[Row],
    confidence: f64,
    resamples: usize,
    seed: u64,
) -> Option<(f64, f64)> {
    if resamples == 0 {
        return None;
    }
    let mut rng = PyRandom::new(seed);
    let mut scales: Vec<f64> = (0..resamples)
        .map(|_| {
            let sample: Vec<Row> = (0..rows.len())
                .filter_map(|_| rng.choice(rows).copied())
                .collect();
            suggest_scale(&sample)
        })
        .collect();
    scales.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let tail = (1.0 - confidence) / 2.0;
    // Rangs `int(q · (resamples − 1))` du Python : indices positifs, troncature voulue.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let (low, high) = {
        let last = (resamples - 1) as f64;
        (
            scales[(tail * last) as usize],
            scales[((1.0 - tail) * last) as usize],
        )
    };
    Some((low, high))
}

/// Aire sous la courbe ROC de `(score, issue)` (`auc`) : probabilité qu'une victoire ait un score
/// plus haut qu'une défaite, égalités à demi. `0,5` sans victoire ou sans défaite.
#[must_use]
pub fn auc(scored: &[(f64, i64)]) -> f64 {
    let wins: Vec<f64> = scored.iter().filter(|s| s.1 == 1).map(|s| s.0).collect();
    let losses: Vec<f64> = scored.iter().filter(|s| s.1 == 0).map(|s| s.0).collect();
    if wins.is_empty() || losses.is_empty() {
        return 0.5;
    }
    let pairs = py_sum(wins.iter().flat_map(|&w| {
        losses.iter().map(move |&l| match w.partial_cmp(&l) {
            Some(Ordering::Greater) => 1.0,
            Some(Ordering::Equal) => 0.5,
            _ => 0.0,
        })
    }));
    #[allow(clippy::cast_precision_loss)]
    let total = (wins.len() * losses.len()) as f64;
    pairs / total
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;

    #[test]
    fn la_version_de_base_retire_le_seul_suffixe_de_calibration() {
        assert_eq!(base_version("spec43-v1+cal2"), "spec43-v1");
        assert_eq!(base_version("spec43-v1"), "spec43-v1");
        assert_eq!(base_version("spec43-v1+calx"), "spec43-v1+calx");
        assert_eq!(base_version("spec43-v1+cal"), "spec43-v1+cal");
    }

    #[test]
    fn un_reglage_se_lit_tout_ou_rien() {
        let read = Calibration::from_json(
            r#"{"K_MATCHUP": 1.2, "K_SYNERGY": 0.8, "MODEL_VERSION": "spec43-v1+cal1"}"#,
        )
        .unwrap();
        // Fichier d'avant SPEC-43 : K_INTRINSIC du code.
        assert_eq!(read.k_intrinsic, DEFAULT_K_INTRINSIC);
        assert_eq!((read.k_matchup, read.k_synergy), (1.2, 0.8));
        for refused in [
            r#"{"K_MATCHUP": 1.2, "MODEL_VERSION": "spec43-v1+cal1"}"#,
            r#"{"K_MATCHUP": -1, "K_SYNERGY": 0.8, "MODEL_VERSION": "v"}"#,
            r#"{"K_MATCHUP": 1, "K_SYNERGY": 0, "MODEL_VERSION": "v"}"#,
            r#"{"K_MATCHUP": 1, "K_SYNERGY": 1, "K_INTRINSIC": 0, "MODEL_VERSION": "v"}"#,
            r#"{"K_MATCHUP": true, "K_SYNERGY": 1, "MODEL_VERSION": "v"}"#,
            r#"{"K_MATCHUP": 1, "K_SYNERGY": 1, "MODEL_VERSION": "  "}"#,
            "pas du json",
        ] {
            assert_eq!(Calibration::from_json(refused), None, "{refused}");
        }
    }

    #[test]
    fn le_contenu_ecrit_garde_les_cles_de_calibration_json() {
        let text = Calibration::default().to_json();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        for key in ["K_MATCHUP", "K_SYNERGY", "K_INTRINSIC", "MODEL_VERSION"] {
            assert!(value.get(key).is_some(), "{key}");
        }
        assert_eq!(Calibration::from_json(&text), Some(Calibration::default()));
    }

    #[test]
    fn brier_sur_des_cas_connus() {
        assert_eq!(brier_score(&[(0.5, 1), (0.5, 0)]), Some(0.25));
        assert_eq!(brier_score(&[(1.0, 1), (0.0, 1)]), Some(0.5));
        assert_eq!(brier_score(&[]), None);
    }

    #[test]
    fn auc_egalites_a_demi() {
        assert_eq!(auc(&[(0.6, 1), (0.4, 0)]), 1.0);
        assert_eq!(auc(&[(0.5, 1), (0.5, 0)]), 0.5);
        assert_eq!(auc(&[(0.6, 1)]), 0.5);
    }

    #[test]
    fn buckets_vides_et_bornes() {
        let buckets = calibration_buckets(&[(0.95, 1), (1.0, 0)]);
        assert_eq!(buckets[9].n, 2);
        assert_eq!(buckets[9].observed, Some(0.5));
        assert_eq!(buckets[0].predicted, None);
        assert_eq!(buckets[9].lo, 90);
        assert_eq!(buckets[9].hi, 100);
    }
}
