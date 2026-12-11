//! Classement des candidats de mon pool pour le prochain pick (`draft/search.py`, SPEC-12, SPEC-48).
//!
//! Chaque candidat est noté sur la draft telle qu'elle est. Une stratégie à anticipation
//! (`Strategy::search`) ajoute un pli : si mon vis-à-vis n'est pas vu et qu'un tour ennemi reste à
//! venir, il joue sa meilleure réponse parmi les `SEARCH_TOP_N` champions les plus joués de ma
//! lane. Le calcul s'arrête à ce pli.
//!
//! Convention de signe : tous les logits manipulés ici sont du point de vue allié.

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BTreeSet};

use ls_domain::{ChampionId, Role};
use ls_model::MatchupMatrix;
use ls_model::game_eval::{GameEvaluator, Placed};
use ls_model::mastery::to_win_points;
use ls_model::strategy::WeightedEvaluator;

use crate::state::PickTurn;

/// Évaluateur de la recherche : le modèle calibré, ou ses termes pondérés par une stratégie.
///
/// Le Python met le premier quand tous les poids valent 1 (`Strategy.is_calibrated`), le second
/// sinon : les deux sommes ne s'arrondissent pas toujours pareil, le choix fait partie de la parité.
#[derive(Debug, Clone, Copy)]
pub enum Evaluator<'a> {
    /// `GameEvaluator` seul.
    Calibrated(&'a GameEvaluator),
    /// `GameEvaluator` pondéré par une stratégie.
    Weighted(WeightedEvaluator<'a>),
}

impl Evaluator<'_> {
    /// Log-odds qu'ajoute `champion` à son camp.
    fn contribution(&self, champion: Placed, own_team: &[Placed], opposing: &[Placed]) -> f64 {
        match self {
            Evaluator::Calibrated(evaluator) => {
                evaluator.contribution(champion, own_team, opposing)
            }
            Evaluator::Weighted(evaluator) => evaluator.contribution(champion, own_team, opposing),
        }
    }

    /// Log-odds de victoire alliée d'une composition, même partielle.
    fn team_logit(&self, allies: &[Placed], enemies: &[Placed]) -> f64 {
        match self {
            Evaluator::Calibrated(evaluator) => evaluator.team_logit(allies, enemies),
            Evaluator::Weighted(evaluator) => evaluator.team_logit(allies, enemies),
        }
    }
}

/// Issue du classement pour un candidat de notre pool (`SearchResult`).
#[derive(Debug, Clone, PartialEq)]
pub struct SearchResult {
    /// Candidat.
    pub champion: ChampionId,
    /// Poste du candidat dans la recherche.
    pub lane: Option<Role>,
    /// Probabilité de victoire alliée.
    pub win_probability: f64,
    /// SPEC-48 : réponse attendue du vis-à-vis, `None` sans anticipation.
    pub reply: Option<Placed>,
    /// SPEC-41 : part de ma maîtrise du champion dans `win_probability`, en points de victoire.
    pub personal_points: f64,
    /// SPEC-46 : valeur qui a classé le candidat sous la stratégie ; `win_probability` reste calibrée.
    pub score: Option<f64>,
}

/// Les champions qu'un adversaire jouerait vraiment : les plus joués de la lane (SPEC-17 §4.1), pas
/// ceux de la tier list, dont le haut est occupé par des picks hors rôle à faible échantillon.
#[derive(Debug, Clone)]
pub struct CandidatePool {
    by_lane: BTreeMap<Role, Vec<ChampionId>>,
    top_n: usize,
}

impl CandidatePool {
    /// Les champions de chaque poste, du plus joué au moins joué (somme des `games`, `get_lane_popularity`),
    /// `top_n` au plus par `best`. Pas de seuil de popularité : celui de la règle D n'est pas le
    /// sien. À égalité, l'identifiant croissant reste devant (tri stable sur l'ordre de
    /// `lane_winrates`, comme le `GROUP BY m.champion` de `SQLite`).
    #[must_use]
    pub fn new(matrix: &MatchupMatrix, top_n: usize) -> Self {
        let by_lane = Role::ALL
            .into_iter()
            .map(|role| {
                let mut ranked = matrix.lane_winrates(Some(role));
                ranked.sort_by_key(|&(_, _, games)| Reverse(games));
                (role, ranked.into_iter().map(|(id, _, _)| id).collect())
            })
            .collect();
        Self { by_lane, top_n }
    }

    /// Les `top_n` champions les plus joués encore disponibles sur `lane`.
    #[must_use]
    pub fn best(&self, lane: Role, taken: &BTreeSet<ChampionId>) -> Vec<ChampionId> {
        self.by_lane.get(&lane).map_or_else(Vec::new, |ranked| {
            ranked
                .iter()
                .copied()
                .filter(|champion| !taken.contains(champion))
                .take(self.top_n)
                .collect()
        })
    }
}

/// Classe mon pool, avec au plus la réponse du vis-à-vis (SPEC-48).
#[derive(Debug, Clone, Copy)]
pub struct DraftSearch<'a> {
    evaluator: Evaluator<'a>,
    candidates: &'a CandidatePool,
}

/// Premier poste sans champion dans `team`, dans l'ordre de [`Role::ALL`] (`_free_lanes`).
fn first_free_lane(team: &[Placed]) -> Option<Role> {
    Role::ALL
        .into_iter()
        .find(|&role| !team.iter().any(|&(_, lane)| lane == Some(role)))
}

/// Ordre décroissant de `a` à `b` ; `Equal` si l'un n'est pas un nombre (`sort(key=-x)`).
pub(crate) fn descending(a: f64, b: f64) -> Ordering {
    (-a).partial_cmp(&-b).unwrap_or(Ordering::Equal)
}

impl<'a> DraftSearch<'a> {
    /// Recherche sur `evaluator` et les candidats de la réponse du vis-à-vis.
    #[must_use]
    pub fn new(evaluator: Evaluator<'a>, candidates: &'a CandidatePool) -> Self {
        Self {
            evaluator,
            candidates,
        }
    }

    /// Meilleure réponse du vis-à-vis à `me`, et ce qu'elle change au logit allié (`_reply`). Le
    /// premier candidat est retenu même s'il aide mon camp ; ensuite le plus bas gagne, le premier
    /// l'emporte à égalité.
    fn reply(
        &self,
        me: Placed,
        allies: &[Placed],
        enemies: &[Placed],
        taken: &BTreeSet<ChampionId>,
    ) -> (Option<Placed>, f64) {
        let Some(lane) = me.1 else {
            return (None, 0.0);
        };
        let mut team = allies.to_vec();
        team.push(me);
        let mut unavailable = taken.clone();
        unavailable.insert(me.0);
        let mut best: Option<Placed> = None;
        let mut worst = 0.0;
        for champion in self.candidates.best(lane, &unavailable) {
            let value = -self
                .evaluator
                .contribution((champion, Some(lane)), enemies, &team);
            if best.is_none() || value < worst {
                best = Some((champion, Some(lane)));
                worst = value;
            }
        }
        (best, worst)
    }

    /// Classe les champions de `pool` pour notre prochain pick, du meilleur au pire.
    ///
    /// `remaining[0]` est notre propre tour : l'appelant écarte ceux qui le précèdent.
    /// `personal(champion)` est le log-odds de ma maîtrise (SPEC-41), ajouté à mon seul pick.
    /// `anticipate` ajoute la réponse du vis-à-vis non vu (SPEC-48). Un candidat déjà pris ou
    /// banni n'est pas classé ; sans tour restant, la liste est vide.
    #[must_use]
    #[allow(clippy::too_many_arguments)] // signature de `DraftSearch.rank`, fixée par le plan
    pub fn rank(
        &self,
        allies: &[Placed],
        enemies: &[Placed],
        pool: &[ChampionId],
        remaining: &[PickTurn],
        banned: &[ChampionId],
        player_lane: Option<Role>,
        personal: &dyn Fn(ChampionId) -> f64,
        anticipate: bool,
    ) -> Vec<SearchResult> {
        if remaining.is_empty() {
            return Vec::new();
        }
        let base_logit = self.evaluator.team_logit(allies, enemies);
        let mut taken: BTreeSet<ChampionId> = allies
            .iter()
            .chain(enemies)
            .map(|&(champion, _)| champion)
            .collect();
        taken.extend(banned);

        let lane = player_lane.or_else(|| first_free_lane(allies));
        let expects_reply = anticipate
            && lane.is_some()
            && remaining[1..].iter().any(|turn| !turn.is_ally)
            && enemies.iter().all(|&(_, enemy_lane)| enemy_lane != lane);

        let mut results = Vec::new();
        for &champion in pool {
            if taken.contains(&champion) {
                continue;
            }
            let me = (champion, lane);
            let term = personal(champion);
            let mut value = base_logit + self.evaluator.contribution(me, allies, enemies) + term;
            let mut reply = None;
            if expects_reply {
                let (best, change) = self.reply(me, allies, enemies, &taken);
                reply = best;
                value += change;
            }
            results.push(SearchResult {
                champion,
                lane,
                win_probability: GameEvaluator::probability(value),
                reply,
                personal_points: to_win_points(term),
                score: None,
            });
        }
        results.sort_by(|a, b| descending(a.win_probability, b.win_probability));
        results
    }
}

#[cfg(test)]
mod tests {
    use ls_model::matrix::RawPair;

    use super::*;

    fn pair(champion: u32, games: i64) -> RawPair {
        RawPair {
            champion: ChampionId(champion),
            peer: ChampionId(99),
            role: Role::Middle,
            winrate: 50.0,
            delta1: 0.0,
            delta2: 0.0,
            pickrate: 1.0,
            games,
        }
    }

    /// Le champion 5 joue 0,05 % des parties du mid : sous le seuil de la règle D (1 %), il reste un
    /// candidat quand les plus joués sont pris. Les égalités gardent l'identifiant croissant.
    #[test]
    fn best_ne_filtre_pas_les_champions_rares() {
        let mut rows: Vec<RawPair> = (1..=4).map(|id| pair(id, 100_000)).collect();
        rows.push(pair(5, 50));
        rows.push(pair(6, 100_000));
        let matrix = MatchupMatrix::from_rows(Vec::new(), Vec::new(), rows, Vec::new());
        let pool = CandidatePool::new(&matrix, 3);
        let ids = |taken: &[u32]| -> Vec<u32> {
            let taken = taken.iter().map(|&id| ChampionId(id)).collect();
            pool.best(Role::Middle, &taken)
                .into_iter()
                .map(|c| c.0)
                .collect()
        };
        assert_eq!(ids(&[]), vec![1, 2, 3]);
        assert_eq!(ids(&[1, 2, 3, 4]), vec![6, 5]);
        assert!(pool.best(Role::Top, &BTreeSet::new()).is_empty());
    }
}
