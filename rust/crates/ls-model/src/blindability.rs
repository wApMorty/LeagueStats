//! Tirage d'un champion dans la draft (`analysis/blindability.py`, partie tirage) :
//!
//! `tirage(c) = Σ_e (P(e | c) − P(e)) · delta2(c, e)`, ce que les adversaires réellement
//! rencontrés rapportent à un champion par rapport à ceux de la méta. Chaque champion est rangé à
//! son poste principal ; un champion trop partagé entre deux postes est écarté.
//!
//! Les matrices de postes (`role_spreads`, `compute_blindability`) mesurent de quels postes un poste
//! dépend : l'écart-type du signal des paires, hors bruit d'échantillonnage.

use std::collections::{BTreeMap, HashMap, HashSet};

use ls_domain::config::analysis::{BLINDABILITY_MAIN_SHARE, BLINDABILITY_MIN_GAMES};
use ls_domain::{ChampionId, Role};

use crate::matrix::MatchupMatrix;
use crate::shrink::{PairKind, Sample, estimate_signal_variance};
use crate::stats::py_sum;

/// Parties par (champion, poste) : somme des `games` de ses lignes de matchups (`_LANE_GAMES`).
pub type LaneGames = HashMap<(ChampionId, Role), i64>;

/// Couples (champion, poste) assez joués pour entrer dans les tirages.
pub type Played = HashSet<(ChampionId, Role)>;

/// Poste principal de chaque champion.
pub type MainRoles = HashMap<ChampionId, Role>;

/// Matrice de postes : `{poste: {autre poste: écart-type du signal en points de winrate}}`.
pub type RoleMatrix = BTreeMap<Role, BTreeMap<Role, f64>>;

/// Tirages par poste : `{poste: {champion: points de winrate}}`.
pub type Draws = HashMap<Role, HashMap<ChampionId, f64>>;

/// Matrices des postes et tirages (`compute_blindability`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Blindability {
    /// Matrice des postes adverses.
    pub matchups: RoleMatrix,
    /// Matrice des postes alliés (paires à poste égal exclues).
    pub synergies: RoleMatrix,
    /// Tirage de chaque champion assez joué, par poste.
    pub draws: Draws,
}

/// `(adversaire, delta2, games)` des matchups de chaque (champion, poste).
type PairRows = HashMap<(ChampionId, Role), Vec<(ChampionId, f64, i64)>>;

/// Parties par (champion, poste), toutes lignes de matchups comprises (`_LANE_GAMES`).
#[must_use]
pub fn lane_games(matrix: &MatchupMatrix) -> LaneGames {
    let mut out = LaneGames::new();
    for row in matrix.raw_matchups() {
        *out.entry((row.champion, row.role)).or_default() += row.games;
    }
    out
}

/// Poste principal de chaque champion ; absent s'il n'atteint pas `BLINDABILITY_MAIN_SHARE`
/// (`_main_roles`). Deux postes à égalité exacte : le dernier dans l'ordre alphabétique des postes
/// l'emporte, comme le `GROUP BY` du Python qui alimente un dict.
#[must_use]
pub fn main_roles(lane_games: &LaneGames) -> MainRoles {
    let mut totals: HashMap<ChampionId, i64> = HashMap::new();
    for (&(champion, _), &games) in lane_games {
        *totals.entry(champion).or_default() += games;
    }
    let mut entries: Vec<((ChampionId, Role), i64)> = lane_games
        .iter()
        .map(|(&key, &games)| (key, games))
        .collect();
    entries.sort_by_key(|&((champion, role), _)| (champion, role.as_str()));
    let mut out = HashMap::new();
    for ((champion, role), games) in entries {
        #[allow(clippy::cast_precision_loss)]
        let (games, total) = (games as f64, totals[&champion] as f64);
        if games >= BLINDABILITY_MAIN_SHARE * total {
            out.insert(champion, role);
        }
    }
    out
}

/// Parties par (champion, poste), postes principaux et couples assez joués (`_context`).
#[must_use]
pub fn context(matrix: &MatchupMatrix) -> (LaneGames, MainRoles, Played) {
    let games = lane_games(matrix);
    let played = games
        .iter()
        .filter(|&(_, &g)| g >= BLINDABILITY_MIN_GAMES)
        .map(|(&key, _)| key)
        .collect();
    let roles = main_roles(&games);
    (games, roles, played)
}

/// Tirage de chaque champion assez joué, par poste, en points de winrate (`_draws`).
#[must_use]
pub fn draws(
    matrix: &MatchupMatrix,
    lane_games: &LaneGames,
    main_roles: &MainRoles,
    played: &Played,
) -> Draws {
    // (champion, poste) -> [(adversaire, delta2, games)], lignes à `games > 0` (`_PAIRS`).
    let mut pairs = PairRows::new();
    for row in matrix.raw_matchups().iter().filter(|r| r.games > 0) {
        if played.contains(&(row.champion, row.role))
            && main_roles.get(&row.peer) == Some(&row.role)
            && row.peer != row.champion
        {
            pairs
                .entry((row.champion, row.role))
                .or_default()
                .push((row.peer, row.delta2, row.games));
        }
    }
    let mut out = Draws::new();
    for ((champion, role), rows) in pairs {
        if matrix.name(champion).is_none() {
            continue;
        }
        let faced: i64 = rows.iter().map(|&(_, _, games)| games).sum();
        let meta: i64 = rows
            .iter()
            .map(|&(enemy, _, _)| lane_games.get(&(enemy, role)).copied().unwrap_or(0))
            .sum();
        #[allow(clippy::cast_precision_loss)]
        let value = py_sum(rows.iter().map(|&(enemy, delta2, games)| {
            let in_lane = lane_games.get(&(enemy, role)).copied().unwrap_or(0);
            (games as f64 / faced as f64 - in_lane as f64 / meta as f64) * delta2
        }));
        out.entry(role).or_default().insert(champion, value);
    }
    out
}

/// Tirages seuls, pour le classement de pick : `{poste: {champion: points de winrate}}`
/// (`draw_shifts`).
#[must_use]
pub fn draw_shifts(matrix: &MatchupMatrix) -> Draws {
    let (games, roles, played) = context(matrix);
    draws(matrix, &games, &roles, &played)
}

/// Écart-type du signal des paires entre postes, pour une table (`_role_spreads`) : pour chaque
/// couple (champion, poste) assez joué, ses paires avec un champion rangé à son poste principal.
/// Les paires à poste égal ne sont pas de vrais duos : elles sont écartées des synergies.
#[must_use]
pub fn role_spreads(
    matrix: &MatchupMatrix,
    kind: PairKind,
    main_roles: &MainRoles,
    played: &Played,
) -> RoleMatrix {
    let rows = match kind {
        PairKind::Matchups => matrix.raw_matchups(),
        PairKind::Synergies => matrix.raw_synergies(),
    };
    let mut samples: BTreeMap<Role, BTreeMap<Role, Vec<Sample>>> = BTreeMap::new();
    for row in rows.iter().filter(|r| r.games > 0) {
        let Some(&other_role) = main_roles.get(&row.peer) else {
            continue;
        };
        if !played.contains(&(row.champion, row.role)) {
            continue;
        }
        if kind == PairKind::Synergies && other_role == row.role {
            continue;
        }
        samples
            .entry(row.role)
            .or_default()
            .entry(other_role)
            .or_default()
            .push((row.delta2, row.winrate, row.games));
    }
    samples
        .into_iter()
        .map(|(role, cells)| {
            let spreads = cells
                .into_iter()
                .map(|(other, cell)| (other, estimate_signal_variance(&cell).sqrt()))
                .collect();
            (role, spreads)
        })
        .collect()
}

/// Matrices des postes et tirages d'une matrice de matchups (`compute_blindability`) ; vides sans
/// paires.
#[must_use]
pub fn compute_blindability(matrix: &MatchupMatrix) -> Blindability {
    let (games, roles, played) = context(matrix);
    Blindability {
        matchups: role_spreads(matrix, PairKind::Matchups, &roles, &played),
        synergies: role_spreads(matrix, PairKind::Synergies, &roles, &played),
        draws: draws(matrix, &games, &roles, &played),
    }
}
