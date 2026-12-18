//! Rapprochement des prédictions en attente et des parties jouées (`draft/outcome_tracker.py`, SPEC-08
//! et SPEC-12).

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use ls_db::DbError;
use ls_db::repo::predictions::{
    labelled_game_ids, labelled_rows, pending_predictions, set_outcome,
};
use ls_domain::ChampionId;
use ls_domain::config::draft::OUTCOME_HISTORY_DEPTH;
use ls_draft::calibration_notice::{diagnose, should_trigger};
use ls_draft::outcome::{
    PendingPrediction, RecentMatch, closest_first, composition_confirms, temporal_candidates,
};
use ls_lcu::Lcu;
use ls_lcu::history::{TeamPicks, end_of_game_match, match_participants, recent_matches};
use ls_model::calibration::Calibration;

use crate::account::played_account;
use crate::event::Event;
use crate::post_game::PostGameEvent;
use crate::shared::Shared;

/// Donne leur issue aux `limit` dernières prédictions en attente, lues dans l'écran de fin et
/// l'historique du client ; rend le nombre de prédictions résolues. N'échoue jamais : une erreur de base
/// s'annonce une fois.
pub async fn resolve_pending<L: Lcu>(shared: &Shared, lcu: &L, limit: i64) -> usize {
    match try_resolve(shared, lcu, limit).await {
        Ok(resolved) => resolved,
        Err(error) => {
            shared.alert_once("issues", format!("Issues des parties non lues ({error})"));
            0
        }
    }
}

/// Champions d'une partie ou d'une prédiction ; un identifiant impossible n'entre dans aucune équipe.
fn champions(ids: &[i64]) -> Vec<ChampionId> {
    let ids = ids.iter().filter_map(|id| u32::try_from(*id).ok());
    ids.map(ChampionId).collect()
}

fn teams(picks: &TeamPicks) -> Vec<(i64, Vec<ChampionId>)> {
    picks
        .iter()
        .map(|(team, ids)| (*team, champions(ids)))
        .collect()
}

async fn try_resolve<L: Lcu>(shared: &Shared, lcu: &L, limit: i64) -> Result<usize, DbError> {
    let db = &shared.db;
    let rows = pending_predictions(db, limit).await?;
    if rows.is_empty() {
        return Ok(0);
    }
    // `endIndex` est compris.
    let history = lcu.match_history(OUTCOME_HISTORY_DEPTH - 1).await.value();
    let mut matches = history.as_ref().map(recent_matches).unwrap_or_default();
    let mut participants = BTreeMap::new();
    // L'écran de fin a la partie tout de suite, l'historique environ cinq minutes plus tard.
    let end_of_game = lcu.eog_stats().await.value();
    if let Some((game, picks)) = end_of_game.as_ref().and_then(end_of_game_match) {
        participants.insert(game.game_id, teams(&picks));
        matches.retain(|other| other.game_id != game.game_id);
        matches.insert(0, game);
    }
    let labelled = labelled_game_ids(db).await?;
    let matches: Vec<RecentMatch> = matches
        .into_iter()
        .filter(|game| !labelled.contains(&game.game_id))
        .map(|game| RecentMatch {
            game_id: game.game_id,
            game_creation_ms: Some(game.game_creation_ms),
            team_id: game.team_id,
            win: game.win,
        })
        .collect();
    let pending: Vec<PendingPrediction> = rows
        .iter()
        .map(|row| PendingPrediction {
            id: row.id,
            created_utc: Some(row.created_utc.clone()),
            ally_champions: champions(&row.allies),
            enemy_champions: champions(&row.enemies),
        })
        .collect();
    let mut candidates = temporal_candidates(&pending, &matches);
    if candidates.is_empty() {
        return Ok(0);
    }
    closest_first(&mut candidates);

    let account = played_account(shared, lcu).await;
    // Les issues comptent sous le réglage en vigueur : un réglage appliqué repart de zéro.
    let calibration = Calibration::load(db).await;
    let before = labelled_rows(db, &calibration.version, account)
        .await?
        .len();
    let (mut predictions_done, mut games_done) = (BTreeSet::new(), BTreeSet::new());
    for candidate in candidates {
        let (prediction, game) = (&pending[candidate.prediction], &matches[candidate.game]);
        if predictions_done.contains(&prediction.id) || games_done.contains(&game.game_id) {
            continue;
        }
        // Le détail d'une partie n'est lu que pour une candidate, une fois.
        let played = match participants.entry(game.game_id) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(unknown) => {
                let detail = lcu.game(game.game_id).await.value();
                let picks = detail.as_ref().map(match_participants).unwrap_or_default();
                unknown.insert(teams(&picks))
            }
        };
        if !composition_confirms(prediction, game, played)
            || !set_outcome(db, prediction.id, game.win, game.game_id).await?
        {
            continue;
        }
        predictions_done.insert(prediction.id);
        games_done.insert(game.game_id);
        shared.publish(Event::PostGame(PostGameEvent::Outcome {
            prediction_id: prediction.id,
            game_id: game.game_id,
            win: game.win,
            probability: rows[candidate.prediction].probability,
        }));
    }
    if !predictions_done.is_empty() {
        notify_calibration(shared, &calibration, before, account).await?;
    }
    Ok(predictions_done.len())
}

/// Publie le diagnostic de calibration quand ce lot d'issues franchit un seuil (SPEC-12).
async fn notify_calibration(
    shared: &Shared,
    current: &Calibration,
    before: usize,
    account: Option<i64>,
) -> Result<(), DbError> {
    let version = &current.version;
    let rows = labelled_rows(&shared.db, version, account).await?;
    let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    if !should_trigger(count(before), count(rows.len())) {
        return Ok(());
    }
    let rows: Vec<(f64, i64)> = rows
        .into_iter()
        .map(|(p, win)| (p, i64::from(win)))
        .collect();
    let found = diagnose(&rows, current);
    let mut lines = vec![format!(
        "[CALIBRATE] {} issues sous {version} : facteur d'échelle {:.2} (intervalle {:.2} à {:.2})",
        found.n, found.scale, found.low, found.high
    )];
    lines.extend(found.refusal.map(|reason| format!("[CALIBRATE] {reason}")));
    lines.extend(found.proposal.map(|p| {
        format!(
            "[CALIBRATE] Réglage proposé : K_MATCHUP {:.2}, K_SYNERGY {:.2}, K_INTRINSIC {:.2}, \
             MODEL_VERSION {}",
            p.k_matchup, p.k_synergy, p.k_intrinsic, p.model_version
        )
    }));
    shared.publish(Event::PostGame(PostGameEvent::Report(lines)));
    Ok(())
}
