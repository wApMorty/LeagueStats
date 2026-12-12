//! Forme récente et impact par fenêtre des joueurs en partie (`winprob/form.py`, SPEC-33 §4.2).
//!
//! Fonctions pures : historique brut LCU vers parties classées ; parties vers forme sur une
//! fenêtre. Aucune base, aucun réseau. Les fenêtres et les files sont passées en paramètres.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::coaching::metrics::participant_roles;
use crate::raw::{Game, Timeline};
use crate::stats::py_sum;
use crate::winprob::impact::impacts;
use crate::winprob::model::WinModel;

/// Une partie classée de l'historique LCU, normalisée.
#[derive(Debug, Clone, PartialEq)]
pub struct RankedGame {
    /// Identifiant de partie.
    pub game_id: i64,
    /// Création, en ms depuis l'époque Unix.
    pub creation_ms: i64,
    /// File de jeu.
    pub queue_id: i64,
    /// Champion joué.
    pub champion_id: i64,
    /// Victoire.
    pub win: bool,
    /// Kills.
    pub kills: i64,
    /// Morts.
    pub deaths: i64,
    /// Assistances.
    pub assists: i64,
    /// Sbires et monstres de la jungle tués.
    pub cs: i64,
    /// Durée, en secondes.
    pub duration_s: i64,
}

/// Valeur de vérité d'un JSON, comme `bool(...)` du Python.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// Une entrée de l'historique vers une partie normalisée ; `None` hors des files demandées ou
/// mal formée (le `KeyError`/`TypeError` du Python).
fn game_of(entry: &Value, queue_ids: &[i64]) -> Option<RankedGame> {
    let queue_id = entry.get("queueId")?.as_i64()?;
    if !queue_ids.contains(&queue_id) {
        return None;
    }
    let participant = entry.get("participants")?.as_array()?.first()?;
    let stats = participant.get("stats")?;
    let int = |value: &Value, key: &str| value.get(key)?.as_i64();
    Some(RankedGame {
        game_id: int(entry, "gameId")?,
        creation_ms: int(entry, "gameCreation")?,
        queue_id,
        champion_id: int(participant, "championId")?,
        win: truthy(stats.get("win")?),
        kills: int(stats, "kills")?,
        deaths: int(stats, "deaths")?,
        assists: int(stats, "assists")?,
        cs: int(stats, "totalMinionsKilled")? + int(stats, "neutralMinionsKilled")?,
        duration_s: int(entry, "gameDuration")?,
    })
}

/// Entrées brutes de l'historique LCU vers les parties des files `queue_ids`, plus récentes
/// d'abord.
///
/// `history` est `payload["games"]["games"]` de
/// `/lol-match-history/v1/products/lol/{puuid}/matches`. Une entrée mal formée est ignorée ; un
/// historique qui n'est pas une liste donne une liste vide.
#[must_use]
pub fn ranked_games(history: &Value, queue_ids: &[i64]) -> Vec<RankedGame> {
    let Some(entries) = history.as_array() else {
        return Vec::new();
    };
    let mut games: Vec<RankedGame> = entries
        .iter()
        .filter_map(|entry| game_of(entry, queue_ids))
        .collect();
    games.sort_by_key(|g| std::cmp::Reverse(g.creation_ms));
    games
}

/// Forme sur une fenêtre de parties (`form`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Form {
    /// Parties de la fenêtre.
    pub n: usize,
    /// Taux de victoire, dans 0..1 ; `None` sans partie.
    pub win_rate: Option<f64>,
    /// (Σ kills + Σ assistances) / max(Σ morts, 1) ; `None` sans partie.
    pub kda: Option<f64>,
    /// CS par minute de jeu ; `None` si la durée est nulle.
    pub cs_min: Option<f64>,
    /// Parties jouées sur le champion demandé.
    pub on_champion: usize,
    /// Moyenne des impacts des parties de la fenêtre qui en ont un ; `None` si aucune.
    pub impact: Option<f64>,
    /// Nombre de ces parties.
    pub impact_n: usize,
}

/// Forme sur les `window` premières parties (déjà classées). `impacts` : `game_id` vers points.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn form(
    games: &[RankedGame],
    impacts: &BTreeMap<i64, f64>,
    champion_id: i64,
    window: usize,
) -> Form {
    let recent = &games[..window.min(games.len())];
    let n = recent.len();
    let duration_min = recent.iter().map(|g| g.duration_s).sum::<i64>() as f64 / 60.0;
    let points: Vec<f64> = recent
        .iter()
        .filter_map(|g| impacts.get(&g.game_id).copied())
        .collect();
    let deaths: i64 = recent.iter().map(|g| g.deaths).sum();
    let involved: i64 = recent.iter().map(|g| g.kills + g.assists).sum();
    Form {
        n,
        win_rate: (n > 0).then(|| recent.iter().filter(|g| g.win).count() as f64 / n as f64),
        kda: (n > 0).then(|| involved as f64 / deaths.max(1) as f64),
        cs_min: (duration_min != 0.0)
            .then(|| recent.iter().map(|g| g.cs).sum::<i64>() as f64 / duration_min),
        on_champion: recent
            .iter()
            .filter(|g| g.champion_id == champion_id)
            .count(),
        impact: (!points.is_empty()).then(|| py_sum(points.iter().copied()) / points.len() as f64),
        impact_n: points.len(),
    }
}

/// Impact du joueur `puuid` sur une partie, en points (100 × Σ ΔP de ses lignes d'impact).
///
/// Calculé comme [`impacts`] (SPEC-20) avec les rôles de [`participant_roles`]. `None` si le
/// joueur n'est pas dans `participantIdentities` ou si la timeline n'a pas de `frames`.
#[must_use]
pub fn player_impact(
    model: &WinModel,
    game: &Game,
    timeline: Option<&Timeline>,
    puuid: &str,
) -> Option<f64> {
    let timeline = timeline.filter(|t| !t.frames.is_empty())?;
    let pid = game
        .participant_identities
        .iter()
        .find(|i| {
            i.player
                .as_ref()
                .and_then(|p| p.puuid.as_deref())
                .is_some_and(|p| p == puuid)
        })?
        .participant_id;
    let roles = participant_roles(game, None);
    let result = impacts(model, game, timeline, Some(&roles));
    Some(
        100.0
            * py_sum(
                result
                    .rows
                    .iter()
                    .filter(|r| r.participant_id == pid)
                    .map(|r| r.delta_p),
            ),
    )
}
