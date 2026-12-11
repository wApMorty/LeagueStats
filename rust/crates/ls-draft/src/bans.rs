//! Conseil de ban (`draft/ban_advice.py`, partie calcul de `BanAdvisor`) : le poste du ban, les
//! menaces lues dans le cache `pool_bans` ou calculées à la volée, filtrées des champions déjà
//! bannis ou pickés.
//!
//! En soloQ les bans sont simultanés et à l'aveugle : le meilleur ban est la pire menace du poste
//! joué pour le pool. Le survol du ban et l'affichage console relèvent de la phase 5. Le cache est
//! lu par [`load_cached`] ; la décision ([`recommendations`], [`advice`]) est pure.

use std::collections::BTreeMap;

use ls_db::Db;
use ls_db::repo::pool_bans::list_pool_bans;
use ls_domain::config::draft::{GRIMOIRE_BAN_ROWS, PRECALCULATED_BANS_LIMIT};
use ls_domain::{ChampionId, Role};
use ls_model::MatchupMatrix;
use ls_model::bans::{Threat, get_ban_recommendations};
use ls_model::game_eval::GameEvaluator;
use ls_model::pool::value::{PoolEvaluator, dominant_lane};

use crate::error::DraftError;
use crate::state::DraftState;

/// Ce que le conseil lit du moniteur : le pool, le poste joué, le poste déclaré du pool et ses bans
/// précalculés.
#[derive(Debug, Clone, Copy)]
pub struct BanRequest<'a> {
    /// Champions du pool (`current_pool`).
    pub pool: &'a [ChampionId],
    /// Poste joué : le poste assigné par le client, sinon le rôle déclaré du pool (`pool_lane`).
    pub pool_lane: Option<Role>,
    /// Rôle déclaré du pool (`pool_declared_lane`) ; `None` pour un pool « custom ».
    pub declared_lane: Option<Role>,
    /// Bans précalculés du pool nommé, tels que [`load_cached`] les lit ; `None` sans pool nommé.
    pub cached: Option<&'a [Threat]>,
}

/// Un ban conseillé (`SnapshotBanAdvice`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BanAdvice {
    /// Champion à bannir.
    pub champion: ChampionId,
    /// Points de victoire pour 100 parties gagnés si le champion est banni.
    pub gain: f64,
    /// Meilleure réponse du pool face à lui.
    pub best_response: ChampionId,
    /// Valeur de cette réponse contre lui, en points.
    pub best_response_value: f64,
    /// Matchups mesurés derrière le chiffre.
    pub matchups: usize,
}

/// Lit les bans précalculés de `pool_id` (`get_pool_ban_recommendations`, limite
/// `PRECALCULATED_BANS_LIMIT`), la pire menace d'abord ; vide si le pool n'a pas de cache.
///
/// # Errors
///
/// Erreur de lecture de la base.
pub async fn load_cached(db: &Db, pool_id: i64) -> Result<Vec<Threat>, DraftError> {
    let limit = i64::try_from(PRECALCULATED_BANS_LIMIT).unwrap_or(i64::MAX);
    Ok(list_pool_bans(db, pool_id, limit)
        .await?
        .into_iter()
        .filter_map(|row| {
            Some(Threat {
                enemy: ChampionId(u32::try_from(row.champion_id).ok()?),
                threat: row.score,
                best_response_value: row.best_response_value,
                best_response_champion: ChampionId(u32::try_from(row.best_response_champion).ok()?),
                matchups_count: usize::try_from(row.matchups_count).ok()?,
            })
        })
        .collect())
}

/// Poste pour lequel bannir (`_ban_lane`) : le poste joué du pool, sinon le poste assigné au joueur
/// local par le client, sinon le poste dominant des champions du pool.
#[must_use]
pub fn ban_lane(
    matrix: &MatchupMatrix,
    request: &BanRequest<'_>,
    state: Option<&DraftState>,
) -> Option<Role> {
    request
        .pool_lane
        .or_else(|| {
            let state = state?;
            state
                .ally_positions
                .get(&state.local_player_cell_id?)
                .copied()
        })
        .or_else(|| dominant_lane(matrix, request.pool))
}

/// Les `limit` meilleurs bans disponibles pour le pool, pire menace d'abord (`_recommendations`).
///
/// Les bans précalculés ne servent que si le poste joué est le rôle déclaré du pool : c'est le seul
/// pour lequel ils ont été calculés (un pool top servi au poste mid les recalcule à la volée, SPEC-44).
/// Ils ne connaissent pas l'état de la draft : les champions déjà bannis ou pickés en sont retirés ;
/// s'il n'en reste aucun, le calcul se fait à la volée.
#[must_use]
pub fn recommendations(
    matrix: &MatchupMatrix,
    game: &GameEvaluator,
    request: &BanRequest<'_>,
    state: Option<&DraftState>,
    limit: usize,
) -> Vec<Threat> {
    let unavailable = state.map(DraftState::all_actions).unwrap_or_default();
    if let (Some(cached), Some(lane)) = (request.cached, request.pool_lane)
        && Some(lane) == request.declared_lane
    {
        let usable: Vec<Threat> = cached
            .iter()
            .filter(|row| !unavailable.contains(&row.enemy))
            .copied()
            .take(limit)
            .collect();
        if !usable.is_empty() {
            return usable;
        }
    }
    let lane = ban_lane(matrix, request, state);
    let evaluator = PoolEvaluator::new(matrix, game, lane);
    get_ban_recommendations(matrix, &evaluator, request.pool, limit, &unavailable)
}

/// Les `limit` bans conseillés, et le gain de chaque menace lue (champion -> points) qui annote le
/// grimoire (`advice`). Lit au moins `GRIMOIRE_BAN_ROWS` menaces.
#[must_use]
pub fn advice(
    matrix: &MatchupMatrix,
    game: &GameEvaluator,
    request: &BanRequest<'_>,
    state: &DraftState,
    limit: usize,
) -> (Vec<BanAdvice>, BTreeMap<ChampionId, f64>) {
    let rows = recommendations(
        matrix,
        game,
        request,
        Some(state),
        limit.max(GRIMOIRE_BAN_ROWS),
    );
    let advice = rows
        .iter()
        .take(limit)
        .map(|row| BanAdvice {
            champion: row.enemy,
            gain: row.threat,
            best_response: row.best_response_champion,
            best_response_value: row.best_response_value,
            matchups: row.matchups_count,
        })
        .collect();
    let gains = rows.iter().map(|row| (row.enemy, row.threat)).collect();
    (advice, gains)
}
