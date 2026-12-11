//! Maîtrise personnelle par champion (SPEC-41, `analysis/mastery.py`).
//!
//! Fonctions pures, sauf [`MasteryTerm::read`] qui lit les parties du joueur par les dépôts de
//! `ls-db`. Une partie est une paire `(champion, ΔP)` où ΔP est le delta de win chance de la
//! partie, en points. La maîtrise d'un champion est son écart moyen à la référence (moyenne de
//! toutes les parties), rétréci vers 0 selon le nombre de parties : `points = raw × n / (n + k)`.
//!
//! Les champions sont des noms, comme dans le Python : la maîtrise se lit sur des parties
//! capturées, qui ne dépendent pas du référentiel.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ls_db::Db;
use ls_db::repo::games::{list_accounts, list_game_impacts, list_game_metrics, list_games};
use ls_db::repo::reference::list_champions;
use ls_domain::config::analysis::{MASTERY_K, MASTERY_LOGIT_PER_POINT, MASTERY_QUEUE_IDS};

use crate::ModelError;
use crate::stats::{PyRandom, logit, py_sum, sigmoid, solve};

/// Quantile bas du bootstrap (2,5 %) : constante statistique, pas un réglage.
const Q_LOW: f64 = 0.025;
/// Quantile haut du bootstrap (97,5 %).
const Q_HIGH: f64 = 0.975;
/// Critère d'arrêt de Newton (`_NEWTON_TOLERANCE`).
const NEWTON_TOLERANCE: f64 = 1e-10;
/// Itérations maximales de Newton (`_NEWTON_ITERATIONS`).
const NEWTON_ITERATIONS: usize = 50;

/// Valeurs d'un joueur, groupées par champion (ou par adversaire) : un groupe par clé, dans
/// l'ordre d'insertion du dict Python.
pub type Groups = Vec<Vec<f64>>;

/// Maîtrise d'un champion : écart moyen à la référence, puis rétréci.
#[derive(Debug, Clone, PartialEq)]
pub struct Mastery {
    /// Nom du champion.
    pub champion: String,
    /// Parties jouées.
    pub games: usize,
    /// Écart moyen à la référence, en points.
    pub raw_points: f64,
    /// Écart rétréci par `n / (n + k)`.
    pub points: f64,
}

/// `K = σ² / τ²` (ANOVA à un facteur, groupes déséquilibrés), `None` si `τ² ≤ 0`, si moins de deux
/// groupes, ou sans degré de liberté intra-groupe (`shrink_k`).
#[must_use]
pub fn shrink_k(groups: &Groups) -> Option<f64> {
    pooled_shrink_k(std::slice::from_ref(groups))
}

/// `K = σ² / τ²` commun à plusieurs joueurs : variance entre champions à l'intérieur de chaque
/// joueur, regroupée (méthode des moments). `None` si `τ² ≤ 0` ou sans degré de liberté inter ou
/// intra (`pooled_shrink_k`).
#[must_use]
#[allow(clippy::cast_possible_wrap)]
pub fn pooled_shrink_k(players: &[Groups]) -> Option<f64> {
    let (mut within_ss, mut between_ss, mut tau_weight) = (0.0_f64, 0.0_f64, 0.0_f64);
    let (mut within_df, mut between_df) = (0_i64, 0_i64);
    for groups in players {
        let kept: Vec<&Vec<f64>> = groups.iter().filter(|vals| !vals.is_empty()).collect();
        if kept.is_empty() {
            continue;
        }
        let sizes: Vec<i64> = kept.iter().map(|vals| vals.len() as i64).collect();
        #[allow(clippy::cast_precision_loss)]
        let means: Vec<f64> = kept
            .iter()
            .map(|vals| py_sum(vals.iter().copied()) / vals.len() as f64)
            .collect();
        let n_total: i64 = sizes.iter().sum();
        #[allow(clippy::cast_precision_loss)]
        let player_mean =
            py_sum(sizes.iter().zip(&means).map(|(&n, &m)| n as f64 * m)) / n_total as f64;
        within_ss += py_sum(kept.iter().map(|vals| {
            #[allow(clippy::cast_precision_loss)]
            let mean = py_sum(vals.iter().copied()) / vals.len() as f64;
            py_sum(vals.iter().map(|&x| (x - mean).powf(2.0)))
        }));
        #[allow(clippy::cast_precision_loss)]
        {
            between_ss += py_sum(
                sizes
                    .iter()
                    .zip(&means)
                    .map(|(&n, &m)| n as f64 * (m - player_mean).powf(2.0)),
            );
            within_df += n_total - sizes.len() as i64;
            between_df += sizes.len() as i64 - 1;
            let squares: i64 = sizes.iter().map(|n| n * n).sum();
            tau_weight += n_total as f64 - squares as f64 / n_total as f64;
        }
    }
    if within_df < 1 || between_df < 1 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let sigma2 = within_ss / within_df as f64;
    #[allow(clippy::cast_precision_loss)]
    let tau2 = (between_ss - sigma2 * between_df as f64) / tau_weight;
    if tau2 <= 0.0 {
        return None;
    }
    Some(sigma2 / tau2)
}

/// Valeurs corrigées des décalages `offsets` (variante b), dans l'ordre des parties.
fn corrected(
    games: &[(String, f64)],
    offsets: Option<&BTreeMap<String, f64>>,
) -> Vec<(String, f64)> {
    games
        .iter()
        .map(|(champion, value)| {
            let offset = offsets
                .and_then(|o| o.get(champion))
                .copied()
                .unwrap_or(0.0);
            (champion.clone(), value - offset)
        })
        .collect()
}

/// Une [`Mastery`] par champion joué, depuis des parties `(champion, ΔP)` (`masteries`).
///
/// Référence : moyenne de toutes les valeurs (variante a). Avec `norms`, chaque valeur est d'abord
/// diminuée de `norms[champion]` (0 par défaut), puis référence et moyennes sont recalculées sur
/// les valeurs corrigées (variante b). Liste vide : aucune maîtrise.
#[must_use]
pub fn masteries(
    games: &[(String, f64)],
    k: f64,
    norms: Option<&BTreeMap<String, f64>>,
) -> BTreeMap<String, Mastery> {
    if games.is_empty() {
        return BTreeMap::new();
    }
    let corrected = corrected(games, norms);
    #[allow(clippy::cast_precision_loss)]
    let reference = py_sum(corrected.iter().map(|(_, v)| *v)) / corrected.len() as f64;
    let mut by_champion: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for (champion, value) in &corrected {
        by_champion.entry(champion).or_default().push(*value);
    }
    by_champion
        .into_iter()
        .map(|(champion, vals)| {
            #[allow(clippy::cast_precision_loss)]
            let n = vals.len() as f64;
            let raw = py_sum(vals.iter().copied()) / n - reference;
            (
                champion.to_owned(),
                Mastery {
                    champion: champion.to_owned(),
                    games: vals.len(),
                    raw_points: raw,
                    points: raw * n / (n + k),
                },
            )
        })
        .collect()
}

/// Maîtrise de @pj35 par champion, prête pour le moteur de draft (SPEC-41 §4.4). Le logit
/// s'ajoute au logit de mon pick seulement ; un champion jamais joué vaut 0.
#[derive(Debug, Clone, Default)]
pub struct MasteryTerm {
    table: HashMap<String, Mastery>,
}

impl MasteryTerm {
    /// Terme depuis une table de maîtrises, clés comparées sans casse.
    #[must_use]
    pub fn new(table: BTreeMap<String, Mastery>) -> Self {
        MasteryTerm {
            table: table
                .into_iter()
                .map(|(name, mastery)| (name.to_lowercase(), mastery))
                .collect(),
        }
    }

    /// Maîtrise tirée des parties capturées (`MASTERY_QUEUE_IDS`) du compte de `puuid` `account`
    /// (`None` : tous les comptes), rétrécie à `MASTERY_K`. Un compte inconnu donne un terme vide.
    ///
    /// # Errors
    ///
    /// Erreur de lecture de la base : à l'appelant de garder le terme qu'il a déjà, ou de partir
    /// d'un terme vide.
    pub async fn read(db: &Db, account: Option<&str>) -> Result<Self, ModelError> {
        let names: HashMap<i64, String> = list_champions(db)
            .await?
            .into_iter()
            .map(|c| (c.id, c.name))
            .collect();
        let games = player_champion_impacts(db, account, MASTERY_QUEUE_IDS)
            .await?
            .into_iter()
            .map(|(champion_id, points)| {
                let name = names
                    .get(&champion_id)
                    .cloned()
                    .unwrap_or_else(|| champion_id.to_string());
                (name, points)
            })
            .collect::<Vec<_>>();
        Ok(Self::new(masteries(&games, MASTERY_K, None)))
    }

    /// Log-odds qu'ajoute ma maîtrise de `name` à mon pick (`0.0` si jamais joué).
    #[must_use]
    pub fn logit(&self, name: &str) -> f64 {
        self.table
            .get(&name.to_lowercase())
            .map_or(0.0, |m| MASTERY_LOGIT_PER_POINT * m.points)
    }

    /// Le même terme en points de victoire autour de 50 % (`points`).
    #[must_use]
    pub fn points(&self, name: &str) -> f64 {
        to_win_points(self.logit(name))
    }

    /// Parties capturées de @pj35 sur `name`.
    #[must_use]
    pub fn games(&self, name: &str) -> usize {
        self.table.get(&name.to_lowercase()).map_or(0, |m| m.games)
    }
}

/// `(championId, 100 × Σ ΔP du joueur)` par partie capturée des files `queue_ids`, de la plus
/// ancienne à la plus récente (`CoachingRepository.player_champion_impacts`). `account` est un
/// `puuid` ; un `puuid` inconnu ne retient aucune partie.
async fn player_champion_impacts(
    db: &Db,
    account: Option<&str>,
    queue_ids: &[i64],
) -> Result<Vec<(i64, f64)>, ModelError> {
    let account_id = match account {
        None => None,
        Some(puuid) => {
            let found = list_accounts(db)
                .await?
                .into_iter()
                .find(|a| a.puuid == puuid)
                .map(|a| a.id);
            if found.is_none() {
                return Ok(Vec::new());
            }
            found
        }
    };
    let mut impacts: HashMap<(i64, i64), Vec<f64>> = HashMap::new();
    for row in list_game_impacts(db).await? {
        impacts
            .entry((row.game_id, row.participant_id))
            .or_default()
            .push(row.delta_p);
    }
    // Champions du joueur par partie (`SELECT DISTINCT game_id, champion_id ... is_player = 1`).
    let mut played: HashMap<i64, BTreeSet<i64>> = HashMap::new();
    for row in list_game_metrics(db).await? {
        if let (true, Some(champion)) = (row.is_player, row.champion_id) {
            played.entry(row.game_id).or_default().insert(champion);
        }
    }
    let mut games: Vec<_> = list_games(db)
        .await?
        .into_iter()
        .filter(|g| account_id.is_none_or(|id| g.account_id == id))
        .collect();
    games.sort_by_key(|g| (g.created_ms, g.id));
    let mut out = Vec::new();
    for game in games {
        let Some(participant) = game.participant_id else {
            continue;
        };
        let Some(deltas) = impacts.get(&(game.id, participant)) else {
            continue;
        };
        if !queue_ids.contains(&game.queue_id) {
            continue;
        }
        let points = 100.0 * py_sum(deltas.iter().copied());
        for &champion in played.get(&game.id).into_iter().flatten() {
            out.push((champion, points));
        }
    }
    Ok(out)
}

/// Log-odds d'un terme vers points de victoire autour de 50 % (`to_win_points`).
#[must_use]
pub fn to_win_points(term: f64) -> f64 {
    100.0 * (sigmoid(term) - 0.5)
}

/// `probability` avec le terme ajouté en log-odds ; inchangée, au bit près, si le terme est nul
/// (`with_term`).
#[must_use]
pub fn with_term(probability: f64, term: f64) -> f64 {
    if term == 0.0 {
        probability
    } else {
        sigmoid(logit(probability) + term)
    }
}

// ---------- étude du terme (SPEC-41 §4.3, tâche 199) ----------

/// Gradient et hessienne (opposée) de la log-vraisemblance logistique en `coef`
/// (`_gradient_hessian`).
// Les boucles indexées suivent celles du Python (même ordre d'opérations).
#[allow(clippy::needless_range_loop)]
fn gradient_hessian(xs: &[&[f64]], ys: &[i64], coef: &[f64]) -> (Vec<f64>, Vec<Vec<f64>>) {
    let d = coef.len();
    let mut grad = vec![0.0; d];
    let mut hess = vec![vec![0.0; d]; d];
    for (x, &y) in xs.iter().zip(ys) {
        let p = sigmoid(py_sum(coef.iter().zip(*x).map(|(c, v)| c * v)));
        let weight = p * (1.0 - p);
        #[allow(clippy::cast_precision_loss)]
        let y = y as f64;
        for a in 0..d {
            grad[a] += (y - p) * x[a];
            for b in a..d {
                hess[a][b] += weight * x[a] * x[b];
            }
        }
    }
    for a in 0..d {
        for b in 0..a {
            hess[a][b] = hess[b][a];
        }
    }
    (grad, hess)
}

/// Régression logistique par Newton (IRLS) : `xs` une ligne de variables par observation (biais
/// compris), `ys` les issues 0 ou 1. Rend les coefficients dans l'ordre des colonnes
/// (`fit_logistic`). Sans observation, rend un vecteur vide.
#[must_use]
pub fn fit_logistic(xs: &[Vec<f64>], ys: &[i64]) -> Vec<f64> {
    let Some(first) = xs.first() else {
        return Vec::new();
    };
    let rows: Vec<&[f64]> = xs.iter().map(Vec::as_slice).collect();
    let mut coef = vec![0.0; first.len()];
    for _ in 0..NEWTON_ITERATIONS {
        let (grad, hess) = gradient_hessian(&rows, ys, &coef);
        let step = solve(&hess, &grad);
        coef = coef.iter().zip(&step).map(|(c, s)| c + s).collect();
        // `max(abs(s))` du Python : le premier gagne tant qu'aucun n'est strictement plus grand.
        let mut largest = step.first().map_or(0.0, |s| s.abs());
        for s in &step {
            if s.abs() > largest {
                largest = s.abs();
            }
        }
        if largest < NEWTON_TOLERANCE {
            break;
        }
    }
    coef
}

/// Probabilité prédite par [`fit_logistic`] pour la ligne `x` (`predict_logistic`).
#[must_use]
pub fn predict_logistic(coef: &[f64], x: &[f64]) -> f64 {
    sigmoid(py_sum(coef.iter().zip(x).map(|(c, v)| c * v)))
}

/// IC95 percentile d'un échantillon bootstrap (`ci95`) ; `None` sur un échantillon vide.
#[must_use]
pub fn ci95(samples: &[f64]) -> Option<(f64, f64)> {
    let mut ranked = samples.to_vec();
    ranked.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = ranked.len();
    if n == 0 {
        return None;
    }
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let (low, high) = ((Q_LOW * n as f64) as usize, (Q_HIGH * n as f64) as usize);
    // `ranked[high - 1]` : l'indice -1 du Python est le dernier élément.
    Some((ranked[low], ranked[high.checked_sub(1).unwrap_or(n - 1)]))
}

/// Tirages de joueurs avec remise : pour chacun, `(indice du joueur, nombre de fois tiré)` dans
/// l'ordre de première apparition (`_player_draws`). Les joueurs sont triés et dédoublonnés.
fn player_draws(unique: usize, resamples: usize, seed: u64) -> Vec<Vec<(usize, i64)>> {
    let mut rng = PyRandom::new(seed);
    let mut draws = Vec::with_capacity(resamples);
    for _ in 0..resamples {
        let mut counts: Vec<(usize, i64)> = Vec::new();
        for _ in 0..unique {
            let player = rng.randrange(unique);
            match counts.iter_mut().find(|(p, _)| *p == player) {
                Some(entry) => entry.1 += 1,
                None => counts.push((player, 1)),
            }
        }
        draws.push(counts);
    }
    draws
}

/// Joueurs distincts, triés.
fn unique_players(players: &[String]) -> Vec<&String> {
    players
        .iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Coefficients rééchantillonnés par joueur, bootstrap linéarisé « one-step »
/// (`player_bootstrap`). Gradient et hessienne sont sommés par joueur une fois, au coefficient
/// ajusté `coef` ; un tirage de joueurs avec remise donne `coef + H*⁻¹ g*`.
#[must_use]
pub fn player_bootstrap(
    players: &[String],
    xs: &[Vec<f64>],
    ys: &[i64],
    coef: &[f64],
    resamples: usize,
    seed: u64,
) -> Vec<Vec<f64>> {
    let mut by_player: HashMap<&String, (Vec<&[f64]>, Vec<i64>)> = HashMap::new();
    for ((player, x), &y) in players.iter().zip(xs).zip(ys) {
        let rows = by_player.entry(player).or_default();
        rows.0.push(x);
        rows.1.push(y);
    }
    let parts: HashMap<&String, _> = by_player
        .iter()
        .map(|(&p, (rx, ry))| (p, gradient_hessian(rx, ry, coef)))
        .collect();
    let unique = unique_players(players);
    let d = coef.len();
    let mut out = Vec::with_capacity(resamples);
    for counts in player_draws(unique.len(), resamples, seed) {
        let mut grad = vec![0.0; d];
        let mut hess = vec![vec![0.0; d]; d];
        for (index, times) in counts {
            let (g, h) = &parts[unique[index]];
            #[allow(clippy::cast_precision_loss)]
            let times = times as f64;
            for a in 0..d {
                grad[a] += times * g[a];
                for b in 0..d {
                    hess[a][b] += times * h[a][b];
                }
            }
        }
        let step = solve(&hess, &grad);
        out.push(coef.iter().zip(&step).map(|(c, s)| c + s).collect());
    }
    out
}

/// Moyennes de `values` (une par observation) rééchantillonnées par joueur, avec remise
/// (`player_mean_bootstrap`).
#[must_use]
pub fn player_mean_bootstrap(
    players: &[String],
    values: &[f64],
    resamples: usize,
    seed: u64,
) -> Vec<f64> {
    let mut sums: HashMap<&String, f64> = HashMap::new();
    let mut counts: HashMap<&String, i64> = HashMap::new();
    for (player, &value) in players.iter().zip(values) {
        *sums.entry(player).or_insert(0.0) += value;
        *counts.entry(player).or_insert(0) += 1;
    }
    let unique = unique_players(players);
    player_draws(unique.len(), resamples, seed)
        .into_iter()
        .map(|draw| {
            #[allow(clippy::cast_precision_loss)]
            let total = py_sum(
                draw.iter()
                    .map(|&(p, times)| times as f64 * sums[unique[p]]),
            );
            let n: i64 = draw
                .iter()
                .map(|&(p, times)| times * counts[unique[p]])
                .sum();
            #[allow(clippy::cast_precision_loss)]
            let n = n as f64;
            total / n
        })
        .collect()
}

/// Seuil d'adoption de SPEC-41 §2, généralisé par SPEC-42 §2 : chaque IC95 des coefficients
/// introduits par la variante exclut 0, et l'IC95 du gain de Brier est entièrement positif
/// (`decide`).
#[must_use]
pub fn decide(coef_cis: &[(f64, f64)], gain_ci: (f64, f64)) -> bool {
    let coefs_ok = coef_cis.iter().all(|&(low, high)| low > 0.0 || high < 0.0);
    coefs_ok && gain_ci.0 > 0.0
}

/// Pour chaque partie d'un joueur, `points` de son champion calculé sur ses autres parties, en
/// O(1) par partie grâce aux sommes par champion (`leave_one_out_points`).
#[must_use]
pub fn leave_one_out_points(
    games: &[(String, f64)],
    k: f64,
    norms: Option<&BTreeMap<String, f64>>,
) -> Vec<f64> {
    let corrected = corrected(games, norms);
    let total = py_sum(corrected.iter().map(|(_, v)| *v));
    let n_total = corrected.len();
    let mut sums: HashMap<&str, f64> = HashMap::new();
    let mut counts: HashMap<&str, i64> = HashMap::new();
    for (champion, value) in &corrected {
        *sums.entry(champion).or_insert(0.0) += value;
        *counts.entry(champion).or_insert(0) += 1;
    }
    corrected
        .iter()
        .map(|(champion, value)| {
            let n = counts[champion.as_str()] - 1;
            if n == 0 || n_total == 1 {
                return 0.0;
            }
            #[allow(clippy::cast_precision_loss)]
            let (n, n_total) = (n as f64, n_total as f64);
            let reference = (total - value) / (n_total - 1.0);
            let raw = (sums[champion.as_str()] - value) / n - reference;
            raw * n / (n + k)
        })
        .collect()
}

// ---------- maîtrise par matchup (SPEC-42) ----------

/// K₂ de la maîtrise par matchup : un [`Groups`] par (joueur, champion), adversaire de lane vers
/// valeurs ; c'est [`pooled_shrink_k`] sur ces groupes (`matchup_shrink_k`).
#[must_use]
pub fn matchup_shrink_k(cells: &[Groups]) -> Option<f64> {
    pooled_shrink_k(cells)
}

/// Une partie `(champion, vis-à-vis, valeur)` ; le vis-à-vis peut être inconnu.
pub type MatchupGame = (String, Option<String>, f64);

/// Sommes et comptes par champion (toutes parties) et par case (champion, vis-à-vis connu).
struct Tallies {
    champ_sum: HashMap<String, f64>,
    champ_n: HashMap<String, i64>,
    cell_sum: HashMap<(String, String), f64>,
    cell_n: HashMap<(String, String), i64>,
}

fn matchup_tallies(games: &[MatchupGame]) -> Tallies {
    let mut t = Tallies {
        champ_sum: HashMap::new(),
        champ_n: HashMap::new(),
        cell_sum: HashMap::new(),
        cell_n: HashMap::new(),
    };
    for (champion, opponent, value) in games {
        *t.champ_sum.entry(champion.clone()).or_insert(0.0) += value;
        *t.champ_n.entry(champion.clone()).or_insert(0) += 1;
        if let Some(opponent) = opponent {
            let cell = (champion.clone(), opponent.clone());
            *t.cell_sum.entry(cell.clone()).or_insert(0.0) += value;
            *t.cell_n.entry(cell).or_insert(0) += 1;
        }
    }
    t
}

/// Écart de la case à la moyenne du champion, rétréci : `(case − champion) × n / (n + K₂)`
/// (`_matchup_gap`).
fn matchup_gap(cell_mean: f64, champ_mean: f64, n_cell: i64, k2: f64) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let n = n_cell as f64;
    (cell_mean - champ_mean) * n / (n + k2)
}

/// Pour chaque partie `(champion, vis-à-vis, valeur)` d'un joueur, D calculé sur ses autres
/// parties : `(moyenne de la case − moyenne du champion) × n_case / (n_case + k2)`. `0` si le
/// vis-à-vis est inconnu ou si la case n'a pas d'autre partie (`leave_one_out_matchup_deviation`).
#[must_use]
pub fn leave_one_out_matchup_deviation(games: &[MatchupGame], k2: f64) -> Vec<f64> {
    let t = matchup_tallies(games);
    games
        .iter()
        .map(|(champion, opponent, value)| {
            let Some(opponent) = opponent else {
                return 0.0;
            };
            let cell = (champion.clone(), opponent.clone());
            let n_cell = t.cell_n[&cell] - 1;
            if n_cell == 0 {
                return 0.0;
            }
            let n_champ = t.champ_n[champion] - 1;
            #[allow(clippy::cast_precision_loss)]
            let champ_mean = (t.champ_sum[champion] - value) / n_champ as f64;
            #[allow(clippy::cast_precision_loss)]
            let cell_mean = (t.cell_sum[&cell] - value) / n_cell as f64;
            matchup_gap(cell_mean, champ_mean, n_cell, k2)
        })
        .collect()
}

/// `(champion, vis-à-vis) -> (parties, D)` sur toutes les parties (`matchup_deviations`).
#[must_use]
pub fn matchup_deviations(
    games: &[MatchupGame],
    k2: f64,
) -> BTreeMap<(String, String), (i64, f64)> {
    let t = matchup_tallies(games);
    t.cell_n
        .iter()
        .map(|(cell, &n_cell)| {
            #[allow(clippy::cast_precision_loss)]
            let (cell_mean, champ_mean) = (
                t.cell_sum[cell] / n_cell as f64,
                t.champ_sum[&cell.0] / t.champ_n[&cell.0] as f64,
            );
            (
                cell.clone(),
                (n_cell, matchup_gap(cell_mean, champ_mean, n_cell, k2)),
            )
        })
        .collect()
}
