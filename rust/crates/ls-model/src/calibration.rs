//! Mathématiques de calibration du modèle log-odds (`analysis/calibration.py`, SPEC-05 B7, SPEC-12,
//! SPEC-18) : buckets par décile, score de Brier, échelle de Platt par Newton amorti, intervalle
//! bootstrap, AUC. La lecture des prédictions reste au Python ; `calibration_curve` (texte) n'est
//! pas porté (rendu en `ls-ui`).

use std::cmp::Ordering;

use crate::stats::{PyRandom, logit, py_sum};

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
