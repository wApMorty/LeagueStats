//! Indices mesurés par poste sur `crawl.db` (`analysis/lane_indices.py`, SPEC-58 §4.3).
//!
//! Pour chaque poste, trois écarts entre le champion bleu et le champion rouge : CS à 5 min, kills
//! échangés en lane avant 6 min, XP à 3 min. Un modèle additif apprend un effet par champion,
//! rétréci (somme / (n + K)). Son gain de MSE hors échantillon dit si l'indice vaut d'être affiché.
//! Calcul hors Live Coach, après chaque scrape.

use std::borrow::Cow;
use std::collections::BTreeMap;

use ls_db::repo::crawl::read_games;
use ls_db::repo::derived::{DerivedKey, get_derived};
use ls_db::{CrawlDb, Db};
use ls_domain::Role;
use ls_domain::config::analysis::{
    LANE_INDEX_LABELS, LANE_INDEX_MIN_FRAMES, LANE_INDEX_MIN_GAIN, LANE_INDEX_SHRINK_K,
};
use serde::{Deserialize, Serialize};

use crate::ModelError;
use crate::coaching::metrics::{ROLES, events, frame, is_remake, participant_roles};
use crate::raw::{Game, ParticipantFrame, Timeline};
use crate::winprob::crawl::unpack;
use crate::winprob::state::{BLUE, RED};

/// Image de la timeline (une par minute) du CS mesuré.
const CS_FRAME: usize = 5;
/// Image de la timeline de l'XP mesurée.
const XP_FRAME: usize = 3;
/// Borne des kills de lane, en ms de partie.
const KILLS_CUTOFF_MS: i64 = 6 * 60_000;

/// Un indice de lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    /// Écart de sbires à 5 min.
    Cs5,
    /// Kills échangés avant 6 min.
    Kills6,
    /// Écart d'XP à 3 min.
    Xp3,
}

impl Metric {
    /// Les trois indices, dans l'ordre de `METRICS` du Python.
    pub const ALL: [Metric; 3] = [Metric::Cs5, Metric::Kills6, Metric::Xp3];

    /// Clé du JSON publié (`cs_5`, `kills_6`, `xp_3`).
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Metric::Cs5 => "cs_5",
            Metric::Kills6 => "kills_6",
            Metric::Xp3 => "xp_3",
        }
    }

    /// Libellé affiché (`LANE_INDEX_LABELS`).
    #[must_use]
    pub fn label(self) -> &'static str {
        LANE_INDEX_LABELS
            .iter()
            .find(|(key, _)| *key == self.key())
            .map_or("", |&(_, label)| label)
    }

    const fn index(self) -> usize {
        match self {
            Metric::Cs5 => 0,
            Metric::Kills6 => 1,
            Metric::Xp3 => 2,
        }
    }
}

/// Une partie et un poste : champions bleu et rouge, écarts bleu − rouge (ordre de [`Metric::ALL`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    /// Identifiant de partie (pair : apprentissage, impair : test).
    pub game_id: i64,
    /// Champion bleu.
    pub blue: i64,
    /// Champion rouge.
    pub red: i64,
    /// Écarts bleu − rouge.
    pub diffs: [f64; 3],
}

/// Valeur d'un joueur à l'image `minute` (0 si l'image ou le joueur manque).
fn stat(timeline: &Timeline, minute: usize, pid: i64, field: fn(&ParticipantFrame) -> f64) -> f64 {
    frame(Some(timeline), minute)
        .and_then(|frames| frames.get(&pid.to_string()))
        .map_or(0.0, field)
}

/// Kills entre les deux adversaires de lane avant 6:00 : +1 par kill bleu, −1 par kill rouge.
fn lane_kills(timeline: &Timeline, blue_pid: i64, red_pid: i64) -> f64 {
    let mut total = 0.0;
    for event in events(Some(timeline), "CHAMPION_KILL") {
        if event.timestamp >= KILLS_CUTOFF_MS {
            continue;
        }
        let pair = (event.killer_id, event.victim_id);
        if pair == (blue_pid, red_pid) {
            total += 1.0;
        } else if pair == (red_pid, blue_pid) {
            total -= 1.0;
        }
    }
    total
}

/// Poste → champions bleu et rouge et écarts bleu − rouge, dans l'ordre des postes.
///
/// Postes par `participant_roles` (sans écran de fin). Exclut une partie remake, une timeline de
/// moins de `LANE_INDEX_MIN_FRAMES` images, et un poste qui n'a pas exactement un joueur par équipe.
/// `cs_5` : sbires à l'image 5 ; `xp_3` : XP à l'image 3 ; `kills_6` : kills échangés avant 6:00.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn lane_rows(game: &Game, timeline: Option<&Timeline>) -> Vec<(Role, Row)> {
    let Some(timeline) = timeline.filter(|t| t.frames.len() >= LANE_INDEX_MIN_FRAMES) else {
        return Vec::new();
    };
    if is_remake(game) {
        return Vec::new();
    }
    let roles = participant_roles(game, None);
    let mut rows = Vec::new();
    for lane in ROLES {
        let side = |team: i64| {
            game.participants
                .iter()
                .filter(|p| p.team_id == team && roles.get(&p.participant_id) == Some(&Some(lane)))
                .collect::<Vec<_>>()
        };
        let (blue, red) = (side(BLUE), side(RED));
        let ([b], [r]) = (blue.as_slice(), red.as_slice()) else {
            continue;
        };
        let (bp, rp) = (b.participant_id, r.participant_id);
        let minions = |f: &ParticipantFrame| f.minions_killed as f64;
        let xp = |f: &ParticipantFrame| f.xp;
        let diffs = [
            stat(timeline, CS_FRAME, bp, minions) - stat(timeline, CS_FRAME, rp, minions),
            lane_kills(timeline, bp, rp),
            stat(timeline, XP_FRAME, bp, xp) - stat(timeline, XP_FRAME, rp, xp),
        ];
        rows.push((
            lane,
            Row {
                game_id: 0,
                blue: b.champion_id,
                red: r.champion_id,
                diffs,
            },
        ));
    }
    rows
}

/// Ajustement : somme des écarts vus du côté de chaque champion, et nombre de parties.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fit {
    sums: BTreeMap<i64, [f64; 3]>,
    counts: BTreeMap<i64, i64>,
}

/// Somme des écarts vus du côté de chaque champion (bleu +1, rouge −1), et parties par champion.
#[must_use]
pub fn fit(rows: &[Row]) -> Fit {
    let mut fitted = Fit::default();
    for row in rows {
        for (champion, side) in [(row.blue, 1.0), (row.red, -1.0)] {
            *fitted.counts.entry(champion).or_insert(0) += 1;
            let acc = fitted.sums.entry(champion).or_insert([0.0; 3]);
            for (sum, diff) in acc.iter_mut().zip(row.diffs) {
                *sum += side * diff;
            }
        }
    }
    fitted
}

/// Effet rétréci d'un champion sur une indice ; 0 si le champion n'est pas dans l'ajustement.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn effect(fitted: &Fit, champion: i64, metric: Metric) -> f64 {
    match (fitted.counts.get(&champion), fitted.sums.get(&champion)) {
        (Some(&n), Some(sums)) => sums[metric.index()] / (n + LANE_INDEX_SHRINK_K) as f64,
        _ => 0.0,
    }
}

/// Gain de MSE hors échantillon contre la prédiction nulle ; 0 sans test ou sans écart.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn gain(fitted: &Fit, test: &[Row], metric: Metric) -> f64 {
    if test.is_empty() {
        return 0.0;
    }
    let n = test.len() as f64;
    let i = metric.index();
    let mse0 = test.iter().map(|r| r.diffs[i].powi(2)).sum::<f64>() / n;
    if mse0 == 0.0 {
        return 0.0;
    }
    let mse: f64 = test
        .iter()
        .map(|r| {
            let predicted = effect(fitted, r.blue, metric) - effect(fitted, r.red, metric);
            (r.diffs[i] - predicted).powi(2)
        })
        .sum();
    1.0 - (mse / n) / mse0
}

/// Effets d'un poste : championId (texte) → indice → `(effet, n)`.
pub type Effects = BTreeMap<String, BTreeMap<String, (f64, i64)>>;

/// Effets publiés pour chaque champion de l'ajustement.
#[must_use]
pub fn publish(fitted: &Fit) -> Effects {
    fitted
        .counts
        .iter()
        .map(|(&champion, &n)| {
            let metrics = Metric::ALL
                .into_iter()
                .map(|m| (m.key().to_owned(), (effect(fitted, champion, m), n)))
                .collect();
            (champion.to_string(), metrics)
        })
        .collect()
}

/// Indices publiés (JSON de `derived_values.lane_indices`, même forme que le Python sans
/// `computed_utc` : la date vit dans `computed_ms`). Un JSON partiel se lit comme vide.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LaneIndices {
    /// Parties mesurées par poste.
    #[serde(default)]
    pub games: BTreeMap<String, i64>,
    /// Gain de MSE hors échantillon : poste → indice → gain.
    #[serde(default)]
    pub gain: BTreeMap<String, BTreeMap<String, f64>>,
    /// Effets appris sur toutes les parties : poste → champion → indice → `(effet, n)`.
    #[serde(default)]
    pub effects: BTreeMap<String, Effects>,
}

/// Mesure les indices de chaque poste sur les parties lues de `crawl`.
///
/// Apprend les effets sur les `game_id` pairs, mesure le gain sur les impairs, puis publie les
/// effets appris sur toutes les parties. Une partie illisible est sautée.
///
/// # Errors
///
/// Erreur de lecture de `crawl.db`.
pub async fn compute(crawl: &CrawlDb) -> Result<LaneIndices, ModelError> {
    let mut records: BTreeMap<Role, Vec<Row>> =
        ROLES.into_iter().map(|r| (r, Vec::new())).collect();
    let mut after = None;
    loop {
        let batch = read_games(crawl, after).await.map_err(ModelError::Db)?;
        let Some(last) = batch.last() else { break };
        after = Some((last.created_ms, last.game_id));
        for game in &batch {
            let Ok(packed) = unpack(&game.json) else {
                continue;
            };
            for (lane, mut row) in lane_rows(&packed.game, packed.timeline.as_ref()) {
                row.game_id = game.game_id;
                records.entry(lane).or_default().push(row);
            }
        }
    }

    let mut indices = LaneIndices::default();
    for lane in ROLES {
        let mut rows = records.remove(&lane).unwrap_or_default();
        // Ordre du `SELECT` du Python (clé primaire) : l'ordre des sommes en dépend.
        rows.sort_by_key(|r| r.game_id);
        let (train, test): (Vec<Row>, Vec<Row>) =
            rows.iter().partition(|r| r.game_id.rem_euclid(2) == 0);
        let fitted = fit(&train);
        let key = lane.as_str().to_owned();
        indices
            .games
            .insert(key.clone(), i64::try_from(rows.len()).unwrap_or(i64::MAX));
        indices.gain.insert(
            key.clone(),
            Metric::ALL
                .into_iter()
                .map(|m| (m.key().to_owned(), gain(&fitted, &test, m)))
                .collect(),
        );
        indices.effects.insert(key, publish(&fit(&rows)));
    }
    Ok(indices)
}

/// Un indice à afficher pour un champion contre son adversaire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Expected {
    /// Clé de l'indice.
    pub metric: Cow<'static, str>,
    /// Libellé affiché.
    pub label: Cow<'static, str>,
    /// Effet(moi) − effet(lui).
    pub value: f64,
    /// Parties du champion.
    pub n_me: i64,
    /// Parties de l'adversaire.
    pub n_them: i64,
}

/// Indices à afficher pour `champion` contre `opponent` au poste `role` : une entrée par indice
/// dont le gain atteint `LANE_INDEX_MIN_GAIN`, dans l'ordre de [`Metric::ALL`]. Liste vide si le
/// poste ou l'un des deux champions n'a pas d'effet.
#[must_use]
pub fn expected(indices: &LaneIndices, role: Role, champion: i64, opponent: i64) -> Vec<Expected> {
    let lane = role.as_str();
    let (Some(effects), Some(gains)) = (indices.effects.get(lane), indices.gain.get(lane)) else {
        return Vec::new();
    };
    let mine = effects.get(&champion.to_string()).filter(|m| !m.is_empty());
    let theirs = effects.get(&opponent.to_string()).filter(|m| !m.is_empty());
    let (Some(mine), Some(theirs)) = (mine, theirs) else {
        return Vec::new();
    };
    Metric::ALL
        .into_iter()
        .filter(|m| gains.get(m.key()).copied().unwrap_or(0.0) >= LANE_INDEX_MIN_GAIN)
        .filter_map(|m| {
            let (me, them) = (mine.get(m.key())?, theirs.get(m.key())?);
            Some(Expected {
                metric: m.key().into(),
                label: m.label().into(),
                value: me.0 - them.0,
                n_me: me.1,
                n_them: them.1,
            })
        })
        .collect()
}

/// Indices publiés dans `derived_values`, ou des indices vides si la clé est absente, la base
/// illisible ou le JSON invalide (best-effort comme `load_indices` du Python).
pub async fn load_indices(db: &Db) -> LaneIndices {
    match get_derived(db, DerivedKey::LaneIndices).await {
        Ok(Some(derived)) => serde_json::from_value(derived.value).unwrap_or_default(),
        _ => LaneIndices::default(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn row(game_id: i64, blue: i64, red: i64, cs: f64) -> Row {
        Row {
            game_id,
            blue,
            red,
            diffs: [cs, 1.0, -cs],
        }
    }

    #[test]
    fn effet_retreci_et_signe_par_camp() {
        let fitted = fit(&[row(2, 10, 20, 30.0)]);
        // Bleu : +30 / (1 + 30) ; rouge : −30 / (1 + 30) ; inconnu : 0.
        assert!((effect(&fitted, 10, Metric::Cs5) - 30.0 / 31.0).abs() < 1e-12);
        assert!((effect(&fitted, 20, Metric::Cs5) + 30.0 / 31.0).abs() < 1e-12);
        assert!((effect(&fitted, 10, Metric::Xp3) + 30.0 / 31.0).abs() < 1e-12);
        assert!(effect(&fitted, 99, Metric::Cs5).abs() < f64::EPSILON);
    }

    #[test]
    fn gain_nul_sans_test_ou_sans_ecart() {
        let fitted = fit(&[row(2, 10, 20, 30.0)]);
        assert!(gain(&fitted, &[], Metric::Cs5).abs() < f64::EPSILON);
        assert!(gain(&fitted, &[row(1, 10, 20, 0.0)], Metric::Cs5).abs() < f64::EPSILON);
        let g = gain(&fitted, &[row(1, 10, 20, 30.0)], Metric::Cs5);
        assert!(g > 0.0 && g < 1.0, "{g}");
    }

    #[test]
    fn expected_filtre_par_gain_et_champion() {
        let fitted = fit(&[row(2, 10, 20, 30.0)]);
        let mut indices = LaneIndices::default();
        indices.effects.insert("top".to_owned(), publish(&fitted));
        let gains = [("cs_5", 0.5), ("kills_6", 0.0), ("xp_3", 0.01)];
        indices.gain.insert(
            "top".to_owned(),
            gains.iter().map(|&(k, v)| (k.to_owned(), v)).collect(),
        );
        let out = expected(&indices, Role::Top, 10, 20);
        let keys: Vec<&str> = out.iter().map(|e| &*e.metric).collect();
        assert_eq!(keys, ["cs_5", "xp_3"]);
        assert!((out[0].value - 60.0 / 31.0).abs() < 1e-12);
        assert_eq!((out[0].n_me, out[0].n_them), (1, 1));
        assert!(expected(&indices, Role::Top, 10, 99).is_empty());
        assert!(expected(&indices, Role::Jungle, 10, 20).is_empty());
    }
}
