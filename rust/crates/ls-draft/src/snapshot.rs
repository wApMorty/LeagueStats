//! L'état de la draft, structuré (`draft/snapshot.py`, SPEC-21 §4.5) : ce que le client dessine.
//!
//! Données seulement, sans mise en forme ni appel au LCU. Chaque struct se sérialise dans la forme de
//! `dataclasses.asdict` du Python : c'est la charge utile de l'IPC de la phase 6. Les identifiants et
//! les postes sortent en entiers et en chaînes ; `Option<Role>` passe par [`wire::opt_role`].
//!
//! [`build_snapshot`] est pur : le conseil de phase, la victoire prédite de chaque champion libre et
//! la stratégie active se calculent ici, sur le [`Context`] ; ce que le Python lit du moniteur
//! (pool, build écrite, bans conseillés, conseils d'échange et de place, liste des stratégies) est
//! dans [`SnapshotInput`], rempli par l'appelant (phase 5).

use std::borrow::Cow;
use std::collections::BTreeMap;

use ls_domain::config::draft::GRIMOIRE_ROLE_SHARE;
use ls_domain::{ChampionId, Role};
use ls_model::MatchupMatrix;
use ls_model::game_eval::Placed;
use ls_model::mastery::with_term;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bans::BanAdvice;
use crate::phases;
use crate::recommend::{Context, Recommendation};
use crate::roles::RoleSource;
use crate::state::{Cell, DraftState, wire};

/// Sujet du bus (`TOPIC`).
pub const TOPIC: &str = "draft";

/// Équipe alliée (`ALLY`).
pub const ALLY: &str = "ally";

/// Équipe ennemie (`ENEMY`).
pub const ENEMY: &str = "enemy";

/// Un emplacement d'équipe (`SnapshotPlayer`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotPlayer {
    /// `"ally"` ou `"enemy"`.
    pub team: Cow<'static, str>,
    /// Cellule de l'emplacement.
    pub cell_id: Option<i64>,
    /// Champion verrouillé (0 : aucun).
    pub champion_id: u32,
    /// Nom du champion verrouillé.
    pub champion: Option<String>,
    /// Champion survolé, pas encore verrouillé (0 : aucun).
    pub hover_id: u32,
    /// Nom du champion survolé.
    pub hover: Option<String>,
    /// Skin choisi.
    pub skin_id: u32,
    /// Poste inféré, sinon poste assigné par la file.
    #[serde(serialize_with = "wire::opt_role")]
    pub role: Option<Role>,
    /// Origine du poste (`lcu`, `inferred`, `user`).
    pub role_source: Option<RoleSource>,
    /// Confiance du poste, dans [0, 1].
    pub role_confidence: Option<f64>,
    /// L'emplacement est le mien.
    pub is_local: bool,
    /// L'emplacement a une action en cours.
    pub is_acting: bool,
    /// Rang de pick (1 à 10), `None` sans actions du LCU.
    pub pick_order: Option<u32>,
}

/// Un échange que la session liste avec `cell_id` (`SnapshotSwap`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotSwap {
    /// `"pick_order"` ou `"position"`.
    pub kind: String,
    /// Cellule de l'autre joueur.
    pub cell_id: Option<i64>,
    /// `AVAILABLE`, `SENT`, `RECEIVED` ou `INVALID`.
    pub state: String,
}

/// Un échange de rôle que le modèle conseille (`SnapshotSwapAdvice`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotSwapAdvice {
    /// `"position"`.
    pub kind: Cow<'static, str>,
    /// L'autre joueur.
    pub cell_id: i64,
    /// Son champion.
    pub champion: String,
    /// Ce que gagne la victoire prédite, en points.
    pub gain_pts: f64,
    /// Les deux rôles après l'échange, en phrase.
    pub reason: String,
}

/// La place de pick conseillée pour mon poste et mon côté (`SnapshotPickAdvice`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotPickAdvice {
    /// Mon poste.
    pub lane: Cow<'static, str>,
    /// `"blue"` ou `"red"`.
    pub side: Cow<'static, str>,
    /// `"blind"` ou `"counter"`.
    pub mode: Cow<'static, str>,
    /// Rang visé, de 1 à 10.
    pub target: u32,
    /// Mon rang.
    pub current: u32,
    /// Allié avec qui demander l'échange d'ordre.
    pub cell_id: Option<i64>,
    /// L'échange conseillé donne exactement la place visée.
    pub target_cell: bool,
    /// Cellule -> `"closer"` ou `"farther"`.
    pub request_effects: BTreeMap<i64, Cow<'static, str>>,
}

/// Un ban posé ou survolé (`SnapshotBan`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotBan {
    /// Champion banni.
    pub champion_id: u32,
    /// Son nom.
    pub champion: String,
    /// `"ally"` ou `"enemy"`.
    pub team: Cow<'static, str>,
}

/// La réponse attendue du vis-à-vis (SPEC-48).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotReply {
    /// Nom du champion.
    pub champion: String,
    /// Son poste.
    #[serde(serialize_with = "wire::opt_role")]
    pub lane: Option<Role>,
}

/// Un candidat du classement de pick (`SnapshotRecommendation`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotRecommendation {
    /// Nom du champion.
    pub champion: String,
    /// Son identifiant.
    pub champion_id: Option<u32>,
    /// Son poste dans la recherche.
    #[serde(serialize_with = "wire::opt_role")]
    pub lane: Option<Role>,
    /// Victoire prédite, de 0 à 1.
    pub win_probability: f64,
    /// Points de victoire face à la position actuelle.
    pub delta: Option<f64>,
    /// Parties du candidat au poste.
    pub games: Option<i64>,
    /// Réponse attendue du vis-à-vis.
    pub reply: Option<SnapshotReply>,
    /// Ma maîtrise du champion, en points (SPEC-41).
    pub personal_points: Option<f64>,
    /// Mes parties capturées sur ce champion (SPEC-41).
    pub personal_games: usize,
    /// Ce que chaque terme de la stratégie lui apporte, en points (SPEC-46).
    pub parts: BTreeMap<String, f64>,
    /// SPEC-55 : valeur sur la draft connue, en points, `None` hors règle D.
    pub known_points: Option<f64>,
    /// SPEC-55 : exposition aux picks à venir, en points, `None` hors règle D.
    pub exposure_points: Option<f64>,
}

/// Un champion du pool écarté du classement (`SnapshotSkipped`, SPEC-09).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotSkipped {
    /// Nom du champion.
    pub champion: String,
    /// Ses parties.
    pub games: i64,
    /// Toujours `"no_data"`.
    pub reason: Cow<'static, str>,
    /// Son identifiant.
    pub champion_id: Option<u32>,
}

/// Un ban conseillé (`SnapshotBanAdvice`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotBanAdvice {
    /// Nom du champion.
    pub champion: String,
    /// Son identifiant.
    pub champion_id: Option<u32>,
    /// Points gagnés s'il est banni.
    pub gain: f64,
    /// Meilleure réponse du pool face à lui.
    pub best_response: String,
    /// Sa valeur contre lui, en points.
    pub best_response_value: f64,
    /// Matchups mesurés derrière le chiffre.
    pub matchups: usize,
}

/// Un champion du grimoire (`SnapshotChampion`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotChampion {
    /// Identifiant.
    pub champion_id: u32,
    /// Nom.
    pub champion: String,
    /// Postes joués, du plus au moins fréquent.
    pub roles: Vec<Cow<'static, str>>,
    /// Ma lane, ce champion verrouillé, de 0 à 1.
    pub win_probability: Option<f64>,
    /// Points gagnés s'il est banni (phase de bans).
    pub ban_gain: Option<f64>,
}

/// L'état de la draft à ce tick (`DraftSnapshot`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DraftSnapshot {
    /// Phase du minuteur.
    pub phase: String,
    /// `"ban"` ou `"pick"` : ce qui se joue maintenant.
    pub kind: Option<Cow<'static, str>>,
    /// C'est à moi.
    pub my_turn: bool,
    /// Cellule qui joue.
    pub acting_cell: Option<i64>,
    /// Ma cellule.
    pub local_cell: Option<i64>,
    /// Mon poste assigné.
    #[serde(serialize_with = "wire::opt_role")]
    pub local_role: Option<Role>,
    /// L'adversaire de ma lane, s'il est connu.
    pub versus: Option<String>,
    /// Temps restant de la phase, en ms.
    pub time_left_ms: Option<i64>,
    /// Durée de la phase, en ms.
    pub time_total_ms: Option<i64>,
    /// Mon ban posé.
    pub my_ban: Option<SnapshotBan>,
    /// Mon ban survolé.
    pub my_ban_hover: Option<SnapshotBan>,
    /// Les cinq emplacements alliés.
    pub allies: Vec<SnapshotPlayer>,
    /// Les cinq emplacements ennemis.
    pub enemies: Vec<SnapshotPlayer>,
    /// Bans alliés.
    pub ally_bans: Vec<SnapshotBan>,
    /// Bans ennemis.
    pub enemy_bans: Vec<SnapshotBan>,
    /// Le classement de pick.
    pub recommendations: Vec<SnapshotRecommendation>,
    /// Les champions du pool sans données.
    pub skipped: Vec<SnapshotSkipped>,
    /// Victoire de la position actuelle, côté allié.
    pub base_probability: Option<f64>,
    /// Victoire si l'on joue le premier du classement.
    pub projected_probability: Option<f64>,
    /// Bans conseillés (phase de bans).
    pub ban_advice: Vec<SnapshotBanAdvice>,
    /// Échanges que la session liste.
    pub swaps: Vec<SnapshotSwap>,
    /// Échanges de rôle conseillés.
    pub swap_advice: Vec<SnapshotSwapAdvice>,
    /// Le grimoire : tous les champions, par nom.
    pub champions: Vec<SnapshotChampion>,
    /// Nom du pool actif.
    pub pool_name: Option<String>,
    /// Noms des champions du pool.
    pub pool: Vec<String>,
    /// Conseil propre à la phase.
    pub advice: Option<String>,
    /// Build écrite dans le client.
    pub loadout: Option<Value>,
    /// Nom de la stratégie active.
    pub strategy: Option<String>,
    /// Noms des stratégies du sélecteur.
    pub strategies: Vec<String>,
    /// Place de pick conseillée.
    pub pick_advice: Option<SnapshotPickAdvice>,
    /// Le classement vient de la règle D (SPEC-55).
    pub exposure: bool,
}

/// Ce que `build_snapshot` lit du moniteur et de l'analyse, hors de l'état et du classement.
#[derive(Debug, Clone, Default)]
pub struct SnapshotInput {
    /// Échanges de rôle conseillés ([`crate::swap_advice::for_state`]).
    pub swap_advice: Vec<SnapshotSwapAdvice>,
    /// Place de pick conseillée ([`crate::pick_advice::for_state`]).
    pub pick_advice: Option<SnapshotPickAdvice>,
    /// Bans conseillés (`BanAdvisor.advice`) ; lus seulement pendant la phase de bans.
    pub ban_advice: Vec<BanAdvice>,
    /// Gain de chaque menace lue, qui annote le grimoire ; lus seulement pendant la phase de bans.
    pub ban_gains: BTreeMap<ChampionId, f64>,
    /// Nom du pool actif (`pool_name`).
    pub pool_name: Option<String>,
    /// Champions du pool (`current_pool`).
    pub pool: Vec<ChampionId>,
    /// Build écrite dans le client (`loadout.state()`).
    pub loadout: Option<Value>,
    /// Noms des stratégies du sélecteur (`strategy_names`).
    pub strategies: Vec<String>,
}

/// Nom affiché d'un champion (`monitor._get_display_name`).
#[must_use]
pub fn display_name(matrix: &MatchupMatrix, champion: ChampionId) -> String {
    matrix
        .name(champion)
        .map_or_else(|| format!("Champion{}", champion.0), str::to_owned)
}

/// `(champion, poste inféré)` de chaque pick (`DraftRecommender._placed`).
#[must_use]
pub fn placed(ids: &[ChampionId], state: &DraftState) -> Vec<Placed> {
    ids.iter()
        .map(|&id| (id, state.inferred_roles.get(&id).copied()))
        .collect()
}

/// Conseil propre à la phase (`DraftRecommender._advice`).
#[must_use]
pub fn phase_advice(state: &DraftState) -> Option<&'static str> {
    match state.phase.as_str() {
        "PLANNING" => Some("[PLAN] Réfléchissez à la composition d'équipe et aux priorités de ban"),
        "BAN_PICK" if phases::is_ban_phase(state) => {
            Some("[BAN] Concentrez-vous sur les bans des forces adverses")
        }
        "BAN_PICK" | "PICK" => Some("[PICK] C'est le moment de sécuriser votre champion !"),
        "FINALIZATION" => Some("[FINAL] Finalisez runes et sorts d'invocateur"),
        _ => None,
    }
}

/// Victoire prédite si je prenais chacun des champions encore libres, sur ma lane, ma maîtrise
/// comprise (`DraftRecommender._fill_candidates`, le grimoire). Vide sans poste assigné, quand ma
/// cellule a déjà un champion verrouillé et pendant la phase de bans. Les champions parcourus sont
/// ceux de la matrice, soit `champion_id_to_name` (`SELECT id, name FROM champions`).
#[must_use]
pub fn candidates(ctx: &Context, state: &DraftState) -> BTreeMap<ChampionId, f64> {
    let Some(lane) = state
        .local_player_cell_id
        .and_then(|cell| state.ally_positions.get(&cell))
        .copied()
    else {
        return BTreeMap::new();
    };
    let locked = state
        .ally_cells
        .iter()
        .any(|cell| cell.cell_id == state.local_player_cell_id && cell.champion_id != 0);
    if locked || phases::is_ban_phase(state) {
        return BTreeMap::new();
    }
    let models = ctx.models();
    let allies = placed(&state.ally_picks, state);
    let enemies = placed(&state.enemy_picks, state);
    let taken = state.all_actions();
    ctx.matrix()
        .champions()
        .filter(|(id, _)| !taken.contains(id))
        .map(|(id, name)| {
            let mut team = allies.clone();
            team.push((id, Some(lane)));
            let probability = with_term(
                models.evaluator.win_probability(&team, &enemies),
                models.mastery.logit(name),
            );
            (id, probability)
        })
        .collect()
}

/// Cette cellule a une action en cours (plusieurs à la fois en bans et par lots de picks).
fn is_acting(state: &DraftState, cell_id: i64) -> bool {
    if state.acting_cells.is_empty() {
        state.current_actor == Some(cell_id)
    } else {
        state.acting_cells.contains(&cell_id)
    }
}

/// Les emplacements d'une équipe ; sans cellules (LCU ancien, tests), les picks seuls.
fn team(
    team: &'static str,
    cells: &[Cell],
    picks: &[ChampionId],
    state: &DraftState,
    matrix: &MatchupMatrix,
) -> Vec<SnapshotPlayer> {
    let fallback: Vec<Cell>;
    let cells = if cells.is_empty() {
        fallback = picks
            .iter()
            .map(|id| Cell {
                cell_id: None,
                champion_id: id.0,
                hover_id: 0,
                position: None,
                skin_id: 0,
            })
            .collect();
        &fallback
    } else {
        cells
    };
    cells
        .iter()
        .map(|cell| {
            let champion = ChampionId(cell.champion_id);
            let locked = cell.champion_id != 0;
            SnapshotPlayer {
                team: team.into(),
                cell_id: cell.cell_id,
                champion_id: cell.champion_id,
                champion: locked.then(|| display_name(matrix, champion)),
                hover_id: if locked { 0 } else { cell.hover_id },
                hover: (cell.hover_id != 0 && !locked)
                    .then(|| display_name(matrix, ChampionId(cell.hover_id))),
                skin_id: cell.skin_id,
                role: state
                    .inferred_roles
                    .get(&champion)
                    .copied()
                    .or(cell.position),
                role_source: locked
                    .then(|| state.role_source.get(&champion).copied())
                    .flatten(),
                role_confidence: locked
                    .then(|| state.role_confidence.get(&champion).copied())
                    .flatten(),
                is_local: cell.cell_id.is_some() && cell.cell_id == state.local_player_cell_id,
                is_acting: cell.cell_id.is_some_and(|id| is_acting(state, id)),
                pick_order: cell
                    .cell_id
                    .and_then(|id| state.pick_order.get(&id).copied()),
            }
        })
        .collect()
}

/// Un ban en `SnapshotBan`.
fn ban(champion: u32, team: &'static str, matrix: &MatchupMatrix) -> SnapshotBan {
    SnapshotBan {
        champion_id: champion,
        champion: display_name(matrix, ChampionId(champion)),
        team: team.into(),
    }
}

/// Tous les champions connus, annotés pour le grimoire (`_champion_table`).
fn champion_table(
    ctx: &Context,
    candidates: &BTreeMap<ChampionId, f64>,
    ban_gains: &BTreeMap<ChampionId, f64>,
) -> Vec<SnapshotChampion> {
    let mut rows: Vec<SnapshotChampion> = ctx
        .matrix()
        .champions()
        .map(|(id, name)| {
            let mut shares: Vec<(Role, f64)> = ctx
                .distributions()
                .get(&id)
                .map(|lanes| lanes.iter().map(|(&lane, &share)| (lane, share)).collect())
                .unwrap_or_default();
            shares.sort_by(|a, b| b.1.total_cmp(&a.1));
            SnapshotChampion {
                champion_id: id.0,
                champion: name.to_owned(),
                roles: shares
                    .into_iter()
                    .filter(|&(_, share)| share >= GRIMOIRE_ROLE_SHARE)
                    .map(|(lane, _)| lane.as_str())
                    .map(Into::into)
                    .collect(),
                win_probability: candidates.get(&id).copied(),
                ban_gain: ban_gains.get(&id).copied(),
            }
        })
        .collect();
    rows.sort_by_cached_key(|row| row.champion.to_lowercase());
    rows
}

/// Le classement de pick en `SnapshotRecommendation`, l'écart de chaque candidat étant mesuré à `base`.
fn recommendation_rows(
    ctx: &Context,
    recommendation: &Recommendation,
    base: Option<f64>,
) -> Vec<SnapshotRecommendation> {
    let matrix = ctx.matrix();
    let exposure = recommendation.exposure.as_ref();
    recommendation
        .results
        .iter()
        .map(|r| {
            let champion = display_name(matrix, r.champion);
            let known = exposure.and_then(|e| e.get(&r.champion));
            SnapshotRecommendation {
                champion_id: Some(r.champion.0),
                lane: r.lane,
                win_probability: r.win_probability,
                delta: base.map(|base| (r.win_probability - base) * 100.0),
                games: recommendation.games_by_champion.get(&r.champion).copied(),
                reply: r.reply.map(|(champion, lane)| SnapshotReply {
                    champion: display_name(matrix, champion),
                    lane,
                }),
                personal_points: Some(r.personal_points),
                personal_games: ctx.models().mastery.games(&champion),
                parts: recommendation
                    .parts
                    .get(&r.champion)
                    .cloned()
                    .unwrap_or_default(),
                known_points: known.map(|&(known, _)| known),
                exposure_points: known.map(|&(_, exposed)| exposed),
                champion,
            }
        })
        .collect()
}

/// L'état de la draft de ce tick (`build_snapshot`).
///
/// Sans victoire de base dans `recommendation` (phase de bans, aucun ennemi), la position actuelle
/// est évaluée ici, comme `DraftRecommender._publish`.
#[must_use]
pub fn build_snapshot(
    ctx: &Context,
    state: &DraftState,
    recommendation: &Recommendation,
    input: SnapshotInput,
) -> DraftSnapshot {
    let matrix = ctx.matrix();
    let models = ctx.models();
    let name = |id: ChampionId| display_name(matrix, id);
    let is_ban = phases::is_ban_phase(state);
    let base = recommendation.base_probability.or_else(|| {
        Some(models.evaluator.win_probability(
            &placed(&state.ally_picks, state),
            &placed(&state.enemy_picks, state),
        ))
    });
    let results = &recommendation.results;
    let (ban_advice, ban_gains) = if is_ban {
        (input.ban_advice, input.ban_gains)
    } else {
        (Vec::new(), BTreeMap::new())
    };
    DraftSnapshot {
        phase: state.phase.clone(),
        kind: if is_ban {
            Some("ban".into())
        } else {
            (!state.phase.is_empty()).then(|| "pick".into())
        },
        my_turn: phases::is_player_turn(state),
        acting_cell: state.current_actor,
        local_cell: state.local_player_cell_id,
        local_role: state
            .local_player_cell_id
            .and_then(|cell| state.ally_positions.get(&cell))
            .copied(),
        versus: recommendation.direct_counter.map(name),
        time_left_ms: state.time_left_ms,
        time_total_ms: state.time_total_ms,
        my_ban: (state.my_ban_id != 0).then(|| ban(state.my_ban_id, ALLY, matrix)),
        my_ban_hover: (state.my_ban_hover_id != 0)
            .then(|| ban(state.my_ban_hover_id, ALLY, matrix)),
        allies: team(ALLY, &state.ally_cells, &state.ally_picks, state, matrix),
        enemies: team(ENEMY, &state.enemy_cells, &state.enemy_picks, state, matrix),
        ally_bans: state
            .ally_bans
            .iter()
            .map(|id| ban(id.0, ALLY, matrix))
            .collect(),
        enemy_bans: state
            .enemy_bans
            .iter()
            .map(|id| ban(id.0, ENEMY, matrix))
            .collect(),
        recommendations: recommendation_rows(ctx, recommendation, base),
        skipped: recommendation
            .skipped
            .iter()
            .map(|&(champion, games)| SnapshotSkipped {
                champion: name(champion),
                games,
                reason: "no_data".into(),
                champion_id: Some(champion.0),
            })
            .collect(),
        base_probability: base,
        projected_probability: results.first().map_or(base, |r| Some(r.win_probability)),
        ban_advice: ban_advice
            .iter()
            .map(|row| SnapshotBanAdvice {
                champion: name(row.champion),
                champion_id: Some(row.champion.0),
                gain: row.gain,
                best_response: name(row.best_response),
                best_response_value: row.best_response_value,
                matchups: row.matchups,
            })
            .collect(),
        swaps: state
            .swaps
            .iter()
            .map(|s| SnapshotSwap {
                kind: s.kind.clone(),
                cell_id: s.cell_id,
                state: s.state.clone(),
            })
            .collect(),
        swap_advice: input.swap_advice,
        champions: champion_table(ctx, &candidates(ctx, state), &ban_gains),
        pool_name: input.pool_name,
        pool: input.pool.iter().map(|&id| name(id)).collect(),
        advice: phase_advice(state).map(str::to_owned),
        loadout: input.loadout,
        strategy: Some(ctx.strategy().name.clone()),
        strategies: input.strategies,
        pick_advice: input.pick_advice,
        exposure: recommendation.exposure.is_some(),
    }
}
