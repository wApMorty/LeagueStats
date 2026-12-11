//! Recalculs après un scrape (`pipeline.py`, étapes 3, 4, 4c et 4d ; SPEC-64 §4.4) : scores des
//! champions, K du shrink, ordre de pick et indices par poste. Les bans de pool (phase 4) et la
//! réparation ciblée (4b) n'en font pas partie.
//!
//! Chaque étape est indépendante : un échec est consigné dans le [`RefreshReport`], les autres
//! étapes tournent, et la valeur déjà stockée reste en place.

use std::time::{SystemTime, UNIX_EPOCH};

use ls_db::repo::derived::{DerivedKey, get_derived, put_derived};
use ls_db::repo::reference::{ChampionScoreRow, replace_champion_scores};
use ls_db::{CrawlDb, Db, DbError};
use serde_json::{Value, json};

use crate::blindability::compute_blindability;
use crate::champion_scores::compute_all;
use crate::lane_indices;
use crate::matrix::MatchupMatrix;
use crate::pick_order::{pick_order, to_meta};
use crate::shrink::shrink_k_values;

/// Issue d'une étape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepStatus {
    /// Étape faite : valeur écrite.
    Done,
    /// Rien à écrire (source absente, signal non mesurable) : la valeur précédente reste.
    Skipped,
    /// Erreur : la valeur précédente reste.
    Failed(String),
}

/// Bilan d'une étape : issue et taille de ce qui a été écrit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepReport {
    /// Issue de l'étape.
    pub status: StepStatus,
    /// Lignes de scores, tables de K, picks ou parties du poste top écrits ; 0 hors `Done`.
    pub count: usize,
}

impl StepReport {
    fn done(count: usize) -> Self {
        Self {
            status: StepStatus::Done,
            count,
        }
    }

    fn skipped() -> Self {
        Self {
            status: StepStatus::Skipped,
            count: 0,
        }
    }

    fn failed(error: impl std::fmt::Display) -> Self {
        Self {
            status: StepStatus::Failed(error.to_string()),
            count: 0,
        }
    }
}

/// Bilan des quatre étapes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshReport {
    /// `champion_scores` : lignes écrites.
    pub scores: StepReport,
    /// K du shrink : tables dont le K a été écrit (0, 1 ou 2).
    pub shrink_k: StepReport,
    /// Ordre de pick : picks de la ligne écrite.
    pub pick_order: StepReport,
    /// Indices par poste : parties mesurées au poste top.
    pub lane_indices: StepReport,
}

/// Recalcule tout ce qui dérive des matchups après un scrape. `crawl` absent : les indices sont
/// sautés. Ne renvoie jamais d'erreur : chaque échec est dans le bilan.
pub async fn after_scrape(db: &Db, crawl: Option<&CrawlDb>) -> RefreshReport {
    let matrix = MatchupMatrix::load(db).await;
    let (scores, shrink_k, pick_order) = match &matrix {
        Ok(matrix) => (
            scores_step(db, matrix).await,
            shrink_step(db, matrix).await,
            pick_order_step(db, matrix).await,
        ),
        Err(err) => (
            StepReport::failed(err),
            StepReport::failed(err),
            StepReport::failed(err),
        ),
    };
    let lane_indices = match crawl {
        Some(crawl) => lane_indices_step(db, crawl).await,
        None => StepReport::skipped(),
    };
    RefreshReport {
        scores,
        shrink_k,
        pick_order,
        lane_indices,
    }
}

/// `champion_scores`, remplacés d'un bloc dans une transaction.
async fn scores_step(db: &Db, matrix: &MatchupMatrix) -> StepReport {
    let rows: Vec<ChampionScoreRow> = compute_all(matrix)
        .into_iter()
        .map(|row| ChampionScoreRow {
            champion_id: i64::from(row.champion.0),
            scope: row.lane_key().to_owned(),
            avg_delta2: Some(row.avg_delta2),
            variance: Some(row.variance),
            coverage: Some(row.coverage),
            peak_impact: Some(row.peak_impact),
            volatility: Some(row.volatility),
            target_ratio: Some(row.target_ratio),
        })
        .collect();
    let write = async {
        let mut tx = db.begin().await?;
        replace_champion_scores(&mut tx, &rows).await?;
        tx.commit().await?;
        Ok::<(), DbError>(())
    };
    match write.await {
        Ok(()) => StepReport::done(rows.len()),
        Err(err) => StepReport::failed(err),
    }
}

/// K de chaque table, arrondi à une décimale (`f"{k:.1f}"` du Python). Une table sans signal
/// mesurable garde sa clé précédente (`refresh_shrink_k`).
async fn shrink_step(db: &Db, matrix: &MatchupMatrix) -> StepReport {
    let measured = shrink_k_values(matrix);
    let fresh = [
        ("matchups", measured.matchup),
        ("synergies", measured.synergy),
    ];
    if fresh.iter().all(|(_, k)| k.is_none()) {
        return StepReport::skipped();
    }
    let result = async {
        let mut value = match get_derived(db, DerivedKey::ShrinkK).await?.map(|d| d.value) {
            Some(Value::Object(map)) => Value::Object(map),
            _ => json!({}),
        };
        let mut written = 0;
        for (table, k) in fresh {
            if let Some(k) = k {
                let rounded: f64 = format!("{k:.1}").parse().unwrap_or(k);
                value[table] = json!(rounded);
                written += 1;
            }
        }
        put(db, DerivedKey::ShrinkK, &value).await?;
        Ok::<usize, DbError>(written)
    };
    match result.await {
        Ok(written) => StepReport::done(written),
        Err(err) => StepReport::failed(err),
    }
}

/// Ligne principale de l'ordre de pick ; une matrice sans paires ne donne aucune ligne.
async fn pick_order_step(db: &Db, matrix: &MatchupMatrix) -> StepReport {
    let blindability = compute_blindability(matrix);
    let line = pick_order(&blindability.matchups, &blindability.synergies);
    if line.is_empty() {
        return StepReport::failed("aucune ligne de pick (matrice sans matchups)");
    }
    let Ok(value) = serde_json::from_str::<Value>(&to_meta(&line)) else {
        return StepReport::failed("ligne de pick non sérialisable");
    };
    match put(db, DerivedKey::PickOrder, &value).await {
        Ok(()) => StepReport::done(line.len()),
        Err(err) => StepReport::failed(err),
    }
}

/// Indices par poste mesurés sur le crawl.
async fn lane_indices_step(db: &Db, crawl: &CrawlDb) -> StepReport {
    let indices = match lane_indices::compute(crawl).await {
        Ok(indices) => indices,
        Err(err) => return StepReport::failed(err),
    };
    let top = indices.games.get("top").copied().unwrap_or(0);
    let value = match serde_json::to_value(&indices) {
        Ok(value) => value,
        Err(err) => return StepReport::failed(err),
    };
    match put(db, DerivedKey::LaneIndices, &value).await {
        Ok(()) => StepReport::done(usize::try_from(top).unwrap_or(0)),
        Err(err) => StepReport::failed(err),
    }
}

/// Écrit une valeur dérivée, datée de maintenant, dans sa propre transaction.
async fn put(db: &Db, key: DerivedKey, value: &Value) -> Result<(), DbError> {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let mut tx = db.begin().await?;
    put_derived(&mut tx, key, value, now_ms).await?;
    tx.commit().await?;
    Ok(())
}
