//! Entraînement et validation du modèle de win chance depuis `crawl.db` (`winprob/train.py`,
//! SPEC-20 §4.3). L'écriture du modèle et la mise en forme de la console restent au binaire
//! `ls-train` ; ici : lecture des parties, tirage des images, découpage, validation croisée.

use ls_db::CrawlDb;
use ls_db::repo::crawl::read_games;
use ls_domain::config::winprob::{
    WINPROB_CV_FOLDS, WINPROB_FRAMES_PER_GAME, WINPROB_MIN_GAME_DURATION_S, WINPROB_TRAIN_SEED,
    WINPROB_VALIDATION_FRACTION,
};

use crate::ModelError;
use crate::raw::Game;
use crate::stats::PyRandom;
use crate::winprob::crawl::unpack;
use crate::winprob::model::{MODEL_INPUTS, Score, WinModel, WinModelError, evaluate, fit, score};
use crate::winprob::state::{State, blue_win, frame_states};

/// Images et victoire bleue (0 ou 1), une entrée par image.
pub type Rows = (Vec<State>, Vec<i64>);
/// Parties lues, de la plus ancienne à la plus récente : images tirées et victoire bleue.
pub type Parts = Vec<(Vec<State>, i64)>;
/// Logit de draft d'une partie (`winprob::draft::game_draft`).
pub type DraftOf<'a> = &'a (dyn Fn(&Game) -> f64 + Sync);

/// Échec de l'entraînement.
#[derive(Debug, thiserror::Error)]
pub enum TrainError {
    /// Lecture de `crawl.db`.
    #[error("{0}")]
    Model(#[from] ModelError),
    /// Ajustement impossible.
    #[error("ajustement : {0}")]
    Fit(#[from] WinModelError),
}

/// Parties lues dont le brut n'est pas vide (le `length(raw) > 0` du Python).
async fn usable_games(crawl: &CrawlDb) -> Result<usize, ModelError> {
    let (mut total, mut after) = (0, None);
    loop {
        let batch = read_games(crawl, after).await?;
        let Some(last) = batch.last() else {
            return Ok(total);
        };
        after = Some((last.created_ms, last.game_id));
        total += batch.len();
    }
}

/// Parties lues, de la plus ancienne à la plus récente : `(images tirées, victoire bleue)`.
///
/// Les images sont tirées au hasard si elles dépassent `max_rows` (une partie compte environ 28
/// images) : un tirage `random()` par image, même quand toutes sont gardées, comme le Python. Les
/// parties sans timeline, sans issue ou de moins de 5 min (remakes) sont écartées. `draft_of`
/// renseigne la variable `draft` de chaque image ; sans lui elle reste à 0.
///
/// # Errors
///
/// Erreur de lecture de `crawl.db`.
#[allow(clippy::cast_precision_loss)]
pub async fn games(
    crawl: &CrawlDb,
    seed: u64,
    max_rows: usize,
    draft_of: Option<DraftOf<'_>>,
) -> Result<Parts, ModelError> {
    let estimate = (usable_games(crawl).await? * WINPROB_FRAMES_PER_GAME).max(1);
    let keep = (max_rows as f64 / estimate as f64).min(1.0);
    let mut rng = PyRandom::new(seed);
    let mut out = Vec::new();
    let mut after = None;
    loop {
        let batch = read_games(crawl, after).await?;
        let Some(last) = batch.last() else {
            return Ok(out);
        };
        after = Some((last.created_ms, last.game_id));
        for stored in &batch {
            let Ok(packed) = unpack(&stored.json) else {
                continue;
            };
            let (Some(win), Some(timeline)) = (blue_win(&packed.game), packed.timeline.as_ref())
            else {
                continue;
            };
            if packed.game.game_duration.unwrap_or(0.0) < WINPROB_MIN_GAME_DURATION_S {
                continue;
            }
            let mut states: Vec<State> = frame_states(&packed.game, timeline)
                .into_iter()
                .filter(|_| rng.random() < keep)
                .collect();
            if let Some(draft_of) = draft_of {
                let draft = draft_of(&packed.game);
                for state in &mut states {
                    state.draft = draft;
                }
            }
            out.push((states, i64::from(win)));
        }
    }
}

/// Images et issues à plat, une issue par image.
#[must_use]
pub fn flatten(parts: &[(Vec<State>, i64)]) -> Rows {
    let states = parts.iter().flat_map(|(s, _)| s.iter().copied()).collect();
    let wins = parts
        .iter()
        .flat_map(|(s, win)| std::iter::repeat_n(*win, s.len()))
        .collect();
    (states, wins)
}

/// Découpe par partie (jamais par image) : entraînement, puis validation sur les parties les plus
/// récentes (`WINPROB_VALIDATION_FRACTION`).
#[must_use]
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
pub fn split(parts: &[(Vec<State>, i64)]) -> (Rows, Rows) {
    let cut = (parts.len() as f64 * (1.0 - WINPROB_VALIDATION_FRACTION)) as usize;
    (flatten(&parts[..cut]), flatten(&parts[cut..]))
}

/// `(entraînement, validation)` : la validation prend les parties les plus récentes.
///
/// # Errors
///
/// Erreur de lecture de `crawl.db`.
pub async fn load(
    crawl: &CrawlDb,
    seed: u64,
    max_rows: usize,
    draft_of: Option<DraftOf<'_>>,
) -> Result<(Rows, Rows), ModelError> {
    Ok(split(&games(crawl, seed, max_rows, draft_of).await?))
}

/// Validation croisée par blocs contigus de parties, prédictions poolées : chaque bloc est prédit
/// par un modèle entraîné sur les autres, et le décile se mesure sur toutes les parties à la fois.
///
/// # Errors
///
/// Ajustement impossible (aucune image d'entraînement).
pub fn cross_validate_parts(
    parts: &[(Vec<State>, i64)],
    folds: usize,
) -> Result<Option<Score>, WinModelError> {
    let n = parts.len();
    let mut pooled = Vec::new();
    for k in 0..folds {
        let (lo, hi) = (k * n / folds, (k + 1) * n / folds);
        let rest = [&parts[..lo], &parts[hi..]].concat();
        let (states, wins) = flatten(&rest);
        let model = fit(&states, &wins, &MODEL_INPUTS)?;
        for (frames, win) in &parts[lo..hi] {
            pooled.extend(frames.iter().map(|s| (model.predict(s), *win, s.time_min)));
        }
    }
    Ok(score(pooled))
}

/// [`cross_validate_parts`] sur les parties lues de `crawl` (graine `WINPROB_TRAIN_SEED`).
///
/// # Errors
///
/// Erreur de lecture, ou ajustement impossible.
pub async fn cross_validate(
    crawl: &CrawlDb,
    folds: usize,
    max_rows: usize,
    draft_of: Option<DraftOf<'_>>,
) -> Result<Option<Score>, TrainError> {
    let parts = games(crawl, WINPROB_TRAIN_SEED, max_rows, draft_of).await?;
    Ok(cross_validate_parts(&parts, folds)?)
}

/// Résultat de [`report`] : le modèle et ses mesures, à imprimer par l'appelant.
#[derive(Debug, Clone)]
pub struct TrainReport {
    /// Images d'entraînement.
    pub train_images: usize,
    /// Images de validation (parties récentes).
    pub validation_images: usize,
    /// Mesure du modèle sans l'or sur la validation.
    pub without_gold: Option<Score>,
    /// Mesure du modèle avec l'or sur la validation.
    pub with_gold: Option<Score>,
    /// Taux de victoire bleue de la validation ; `None` si elle est vide.
    pub base_rate: Option<f64>,
    /// Validation croisée à 5 blocs.
    pub cross_validation: Option<Score>,
    /// Le modèle sans l'or : celui qu'on garde.
    pub model: WinModel,
}

/// Entraîne le modèle (sans l'or, puis avec l'or pour comparaison) et le mesure : validation sur
/// les parties récentes, puis validation croisée. Les parties ne sont lues qu'une fois : la
/// validation croisée du Python les relit avec la même graine et le même plafond, donc à
/// l'identique.
///
/// # Errors
///
/// Erreur de lecture de `crawl.db`, ou aucune image d'entraînement.
#[allow(clippy::cast_precision_loss)]
pub async fn report(
    crawl: &CrawlDb,
    max_rows: usize,
    draft_of: Option<DraftOf<'_>>,
) -> Result<TrainReport, TrainError> {
    let parts = games(crawl, WINPROB_TRAIN_SEED, max_rows, draft_of).await?;
    let ((train_x, train_y), (val_x, val_y)) = split(&parts);
    let model = fit(&train_x, &train_y, &MODEL_INPUTS)?;
    let gold_inputs: Vec<&str> = MODEL_INPUTS.iter().copied().chain(["gold"]).collect();
    let with_gold = fit(&train_x, &train_y, &gold_inputs)?;
    let base_rate =
        (!val_y.is_empty()).then(|| val_y.iter().sum::<i64>() as f64 / val_y.len() as f64);
    Ok(TrainReport {
        train_images: train_x.len(),
        validation_images: val_x.len(),
        without_gold: evaluate(&model, &val_x, &val_y),
        with_gold: evaluate(&with_gold, &val_x, &val_y),
        base_rate,
        cross_validation: cross_validate_parts(&parts, WINPROB_CV_FOLDS)?,
        model,
    })
}
