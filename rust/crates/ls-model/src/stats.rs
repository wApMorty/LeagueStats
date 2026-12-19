//! Primitives numériques communes : sommes et variances au résultat du Python, conversions entre
//! points de winrate, log-odds et probabilités (`analysis/probability.py`), système linéaire
//! (`winprob.model._solve`), queue binomiale (`draft/loadout.binomial_tail`), et le générateur
//! `random.Random` de `CPython` ([`PyRandom`]).
//!
//! Parité (SPEC-64 §4.6) : tout `sum(...)` Python sur des flottants passe par [`py_sum`], qui
//! reproduit la sommation compensée de `CPython` 3.12+ ; `x ** k` sur un flottant est `powf`.

use ls_domain::config::analysis::{CONFIDENCE_K, LOGIT_PER_WINRATE_POINT};
use rand_mt::Mt;

/// Somme de flottants à la manière de `sum()` de `CPython` 3.12+ : Neumaier (Kahan–Babuška
/// amélioré), compensation ajoutée à la fin si elle est finie et non nulle.
#[must_use]
pub fn py_sum<I: IntoIterator<Item = f64>>(values: I) -> f64 {
    let mut total = 0.0_f64;
    let mut compensation = 0.0_f64;
    for x in values {
        let t = total + x;
        if total.abs() >= x.abs() {
            compensation += (total - t) + x;
        } else {
            compensation += (x - t) + total;
        }
        total = t;
    }
    if compensation != 0.0 && compensation.is_finite() {
        total += compensation;
    }
    total
}

/// Variance d'échantillon (dénominateur n − 1), comme `statistics.variance` ; `None` sous deux
/// valeurs (le Python lève, ses appelants rendent alors 0).
#[must_use]
pub fn variance(values: &[f64]) -> Option<f64> {
    if values.len() < 2 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let n = values.len() as f64;
    let mean = py_sum(values.iter().copied()) / n;
    let squares = py_sum(values.iter().map(|x| (x - mean) * (x - mean)));
    // Correction de la moyenne arrondie (formule à deux passes corrigée), comme le calcul exact
    // du Python le ferait implicitement.
    let drift = py_sum(values.iter().map(|x| x - mean));
    Some((squares - drift * drift / n) / (n - 1.0))
}

/// Log-odds de `p`, bornée à [1e-6, 1 − 1e-6] pour éviter ±∞ (`probability.logit`).
#[must_use]
pub fn logit(p: f64) -> f64 {
    let p = p.clamp(1e-6, 1.0 - 1e-6);
    (p / (1.0 - p)).ln()
}

/// Inverse de [`logit`], stable pour les grands |x| (`probability.sigmoid`).
#[must_use]
pub fn sigmoid(x: f64) -> f64 {
    if x >= 0.0 {
        1.0 / (1.0 + (-x).exp())
    } else {
        let z = x.exp();
        z / (1.0 + z)
    }
}

/// Points de winrate → contribution en log-odds (`probability.winrate_points_to_logit`).
#[must_use]
pub fn winrate_points_to_logit(points: f64) -> f64 {
    points * LOGIT_PER_WINRATE_POINT
}

/// Poids de confiance d'un échantillon de `games` parties, `games / (games + k)` ; `k = None` :
/// [`CONFIDENCE_K`] (`probability.confidence`).
#[must_use]
pub fn confidence(games: i64, k: Option<f64>) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let games = games as f64;
    games / (games + k.unwrap_or(CONFIDENCE_K))
}

/// Log-odds → points de winrate saturants, `(sigmoid(x) − 0,5) × 100`
/// (`draft/final_analysis._to_points`).
#[must_use]
pub fn to_points(logit: f64) -> f64 {
    (sigmoid(logit) - 0.5) * 100.0
}

/// P(X ≥ k) pour X ~ Binomiale(n, p) (`draft/loadout.binomial_tail`).
#[must_use]
pub fn binomial_tail(n: u32, p: f64, k: u32) -> f64 {
    if n > EXACT_BINOMIAL_GAMES {
        return log_binomial_tail(n, p, k);
    }
    py_sum((k..=n).map(|i| comb(n, i) * p.powf(f64::from(i)) * (1.0 - p).powf(f64::from(n - i))))
}

/// Au-delà, [`binomial_tail`] passe par les logarithmes : le coefficient binomial déborde le flottant
/// vers 1 030 parties, et la somme terme à terme coûte n².
const EXACT_BINOMIAL_GAMES: u32 = 200;

/// [`binomial_tail`] pour un grand `n` : chaque terme se déduit du précédent, en logarithme.
fn log_binomial_tail(n: u32, p: f64, k: u32) -> f64 {
    if k == 0 || p >= 1.0 {
        return if k <= n { 1.0 } else { 0.0 };
    }
    if k > n || p <= 0.0 {
        return 0.0;
    }
    let step = |i: u32| (f64::from(n - i) / f64::from(i + 1)).ln();
    let (odds, miss) = (p.ln() - (-p).ln_1p(), (-p).ln_1p());
    let mut term = (0..k).map(step).sum::<f64>() + f64::from(k) * odds + f64::from(n) * miss;
    let mut tail = term.exp();
    for i in k..n {
        term += step(i) + odds;
        tail += term.exp();
    }
    tail.min(1.0)
}

/// Coefficient binomial en flottant : exact (entiers `u128`) tant qu'il tient, sinon produit
/// flottant (le Python lèverait `OverflowError` bien avant que la précision ne compte).
#[allow(clippy::cast_precision_loss)]
fn comb(n: u32, k: u32) -> f64 {
    let k = k.min(n - k);
    let mut exact: Option<u128> = Some(1);
    let mut approx = 1.0_f64;
    for i in 1..=k {
        let factor = u128::from(n - k + i);
        exact = exact
            .and_then(|c| c.checked_mul(factor))
            .map(|c| c / u128::from(i));
        approx = approx * f64::from(n - k + i) / f64::from(i);
    }
    exact.map_or(approx, |c| c as f64)
}

/// Résout `a · x = b` par élimination de Gauss avec pivot partiel, mêmes opérations que
/// `winprob.model._solve`. `a` est carrée, `b` de même taille.
#[must_use]
#[allow(clippy::needless_range_loop)]
pub fn solve(matrix: &[Vec<f64>], rhs: &[f64]) -> Vec<f64> {
    let size = rhs.len();
    let mut rows: Vec<Vec<f64>> = matrix
        .iter()
        .zip(rhs)
        .map(|(row, &value)| {
            let mut row = row.clone();
            row.push(value);
            row
        })
        .collect();
    for col in 0..size {
        // `max(range(col, n), key=...)` : premier indice du maximum.
        let mut pivot = col;
        for row in col + 1..size {
            if rows[row][col].abs() > rows[pivot][col].abs() {
                pivot = row;
            }
        }
        rows.swap(col, pivot);
        for row in col + 1..size {
            let factor = rows[row][col] / rows[col][col];
            for cell in col..=size {
                let step = factor * rows[col][cell];
                rows[row][cell] -= step;
            }
        }
    }
    let mut solution = vec![0.0; size];
    for row in (0..size).rev() {
        let tail = py_sum((row + 1..size).map(|cell| rows[row][cell] * solution[cell]));
        solution[row] = (rows[row][size] - tail) / rows[row][row];
    }
    solution
}

/// Générateur `random.Random(seed)` de `CPython` : `MT19937` initialisé par `init_by_array` sur les
/// mots de 32 bits de la graine, et les méthodes du Python utilisées par le modèle.
#[derive(Debug, Clone)]
pub struct PyRandom {
    mt: Mt,
}

impl PyRandom {
    /// `random.Random(seed)` pour une graine entière positive (mots de 32 bits, poids faible en
    /// premier ; `0` donne la clé `[0]`, comme `CPython`).
    #[must_use]
    pub fn new(seed: u64) -> Self {
        #[allow(clippy::cast_possible_truncation)]
        let low = seed as u32;
        let high = (seed >> 32) as u32;
        let mt = if high == 0 {
            Mt::new_with_key([low])
        } else {
            Mt::new_with_key([low, high])
        };
        PyRandom { mt }
    }

    /// `random()` : flottant de [0, 1) sur 53 bits (`genrand_res53`).
    pub fn random(&mut self) -> f64 {
        let a = self.mt.next_u32() >> 5;
        let b = self.mt.next_u32() >> 6;
        (f64::from(a) * 67_108_864.0 + f64::from(b)) * (1.0 / 9_007_199_254_740_992.0)
    }

    /// `getrandbits(k)` pour `k ≤ 64` : mots de 32 bits, poids faible en premier, le dernier
    /// tronqué par la gauche.
    ///
    /// # Panics
    ///
    /// Panique si `k > 64`.
    pub fn getrandbits(&mut self, k: u32) -> u64 {
        assert!(k <= 64, "getrandbits limité à 64 bits");
        let mut remaining = k;
        let mut shift = 0;
        let mut out = 0_u64;
        while remaining > 0 {
            let mut word = self.mt.next_u32();
            if remaining < 32 {
                word >>= 32 - remaining;
            }
            out |= u64::from(word) << shift;
            shift += 32;
            remaining = remaining.saturating_sub(32);
        }
        out
    }

    /// `_randbelow(n)` : entier uniforme de [0, n), par rejet sur `n.bit_length()` bits.
    pub fn randbelow(&mut self, n: u64) -> u64 {
        if n == 0 {
            return 0;
        }
        let k = u64::BITS - n.leading_zeros();
        let mut r = self.getrandbits(k);
        while r >= n {
            r = self.getrandbits(k);
        }
        r
    }

    /// `randrange(n)` à un argument (`n > 0`).
    pub fn randrange(&mut self, n: usize) -> usize {
        usize::try_from(self.randbelow(n as u64)).unwrap_or(usize::MAX)
    }

    /// `choice(seq)` ; `None` sur une séquence vide (le Python lève `IndexError`).
    pub fn choice<'a, T>(&mut self, seq: &'a [T]) -> Option<&'a T> {
        if seq.is_empty() {
            return None;
        }
        let index = self.randrange(seq.len());
        seq.get(index)
    }

    /// `sample(population, k)` : `k` éléments distincts, dans l'ordre de tirage, par le même
    /// algorithme que `CPython` (pool si la population est petite, ensemble sinon). `k` est borné à
    /// la taille de la population (le Python lève au-delà).
    pub fn sample<T: Clone>(&mut self, population: &[T], k: usize) -> Vec<T> {
        let n = population.len();
        let k = k.min(n);
        let mut setsize = 21_usize;
        if k > 5 {
            #[allow(clippy::cast_precision_loss)]
            let exponent = ((k * 3) as f64).ln() / 4.0_f64.ln();
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let exponent = exponent.ceil() as u32;
            setsize += 4_usize.pow(exponent);
        }
        let mut result = Vec::with_capacity(k);
        if n <= setsize {
            let mut pool: Vec<T> = population.to_vec();
            for i in 0..k {
                let j = self.randrange(n - i);
                result.push(pool[j].clone());
                pool[j] = pool[n - i - 1].clone();
            }
        } else {
            let mut selected = std::collections::HashSet::with_capacity(k);
            for _ in 0..k {
                let mut j = self.randrange(n);
                while selected.contains(&j) {
                    j = self.randrange(n);
                }
                selected.insert(j);
                result.push(population[j].clone());
            }
        }
        result
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;

    #[test]
    fn py_sum_compense_ce_que_la_somme_naive_perd() {
        let values = [1e16, 1.0, -1e16];
        assert_eq!(values.iter().sum::<f64>(), 0.0);
        assert_eq!(py_sum(values), 1.0);
        assert_eq!(py_sum([0.1; 10]), 1.0);
        assert_eq!(py_sum(std::iter::empty()), 0.0);
    }

    #[test]
    fn variance_d_echantillon() {
        assert_eq!(variance(&[1.0]), None);
        assert_eq!(
            variance(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]),
            Some(32.0 / 7.0)
        );
    }

    #[test]
    fn solve_un_systeme_connu() {
        let a = vec![
            vec![2.0, 1.0, -1.0],
            vec![-3.0, -1.0, 2.0],
            vec![-2.0, 1.0, 2.0],
        ];
        let x = solve(&a, &[8.0, -11.0, -3.0]);
        for (got, want) in x.iter().zip([2.0, 3.0, -1.0]) {
            assert!((got - want).abs() < 1e-12, "{x:?}");
        }
    }

    #[test]
    fn queue_binomiale() {
        assert!((binomial_tail(10, 0.5, 0) - 1.0).abs() < 1e-15);
        assert!((binomial_tail(10, 0.5, 10) - 1.0 / 1024.0).abs() < 1e-15);
        // Exact tant que l'entier tient sur 128 bits ; au-delà, produit flottant (écart relatif
        // de l'ordre de n·ε, très sous la tolérance de parité).
        assert_eq!(comb(60, 30), 118_264_581_564_861_424.0);
        assert!((comb(200, 100) / 9.054_851_465_610_328e58 - 1.0).abs() < 1e-13);
    }

    #[test]
    fn queue_binomiale_sur_des_milliers_de_parties() {
        // Références calculées en fractions exactes.
        for (n, p, k, exact) in [
            (2534, 0.48, 1150, 0.996_082_240_584_987_4),
            (2534, 0.48, 1270, 0.017_262_110_373_916_8),
            (7384, 0.01, 95, 0.009_785_463_563_475_393),
            (7384, 0.5, 0, 1.0),
        ] {
            let tail = binomial_tail(n, p, k);
            assert!((tail - exact).abs() < 1e-9, "{n} {p} {k} : {tail}");
        }
        // Parts extrêmes : une option absente, ou seule de sa catégorie.
        assert_eq!(binomial_tail(7384, 0.0, 1), 0.0);
        assert_eq!(binomial_tail(7384, 1.0, 7384), 1.0);
        assert_eq!(binomial_tail(7384, 0.5, 7385), 0.0);
    }

    #[test]
    fn sigmoid_logit_et_points() {
        assert_eq!(sigmoid(0.0), 0.5);
        assert!(sigmoid(-800.0) >= 0.0 && sigmoid(800.0) <= 1.0);
        assert!((sigmoid(logit(0.3)) - 0.3).abs() < 1e-12);
        assert_eq!(to_points(0.0), 0.0);
        assert_eq!(confidence(500, None), 0.5);
        assert_eq!(confidence(100, Some(100.0)), 0.5);
    }
}
