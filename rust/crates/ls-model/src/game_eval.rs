//! Probabilité de victoire d'une composition 5v5, décomposée en termes de paires
//! (`analysis/game_eval.py`, `GameEvaluator`).
//!
//! ```text
//! logit(P_alliés) = Σ w(i,j) · c(i,j) · K_MATCHUP · δ(i,j)
//!                 + K_SYNERGY   · (Σ s_alliés − Σ s_ennemis)
//!                 + K_INTRINSIC · (Σ f_alliés − Σ f_ennemis)
//! ```
//!
//! Trois propriétés : antisymétrie (échanger les camps retourne le signe), décomposition
//! (`contribution` donne le log-odds qu'ajoute un champion aux paires déjà posées) et indépendance
//! de l'ordre des contributions.
//!
//! Écart avec le Python : tables, forces et tirages sont préchargés à la construction (pas de
//! chargement paresseux), l'évaluateur est donc immuable (`&self` partout, `Send + Sync`), et les
//! termes de paires ne sont pas mémorisés.

use std::collections::HashMap;

use ls_db::Db;
use ls_domain::config::analysis::{OTHER_LANE_WEIGHT, SAME_LANE_WEIGHT};
use ls_domain::{ChampionId, Role};

use crate::ModelError;
use crate::blindability::draw_shifts;
use crate::calibration::Calibration;
use crate::matrix::{MatchupMatrix, PairTable};
use crate::shrink::{lane_strength, read_shrink_k};
use crate::stats::{confidence, py_sum, sigmoid, winrate_points_to_logit};

/// Un champion posé sur le board : `(champion, poste)`, poste `None` quand il est inconnu.
pub type Placed = (ChampionId, Option<Role>);

/// Périmètres de table : chaque poste, puis `None` (toutes lanes).
fn scopes() -> impl Iterator<Item = Option<Role>> {
    Role::ALL.into_iter().map(Some).chain(std::iter::once(None))
}

/// Évalue une composition 5v5 (même partielle) en probabilité de victoire.
///
/// Les postes sont facultatifs partout : sans poste, la paire est cherchée dans la table toutes
/// lanes et pondérée par `OTHER_LANE_WEIGHT`. Les K du logit sont ceux de sa [`Calibration`].
#[derive(Debug, Clone)]
pub struct GameEvaluator {
    calibration: Calibration,
    k_matchup: f64,
    k_synergy: f64,
    matchups: HashMap<Option<Role>, PairTable>,
    synergies: HashMap<Option<Role>, PairTable>,
    strength: HashMap<Option<Role>, HashMap<ChampionId, f64>>,
    draws: HashMap<Role, HashMap<ChampionId, f64>>,
}

impl GameEvaluator {
    /// Construit l'évaluateur sur `matrix`, avec les demi-poids de shrink des matchups et des
    /// synergies (SPEC-13), et les K du code ; précharge toutes les tables.
    #[must_use]
    pub fn new(matrix: &MatchupMatrix, k_matchup: f64, k_synergy: f64) -> Self {
        let mut matchups = HashMap::new();
        let mut synergies = HashMap::new();
        let mut strength = HashMap::new();
        for scope in scopes() {
            matchups.insert(scope, matrix.pair_table(scope));
            synergies.insert(scope, matrix.synergy_pair_table(scope));
            strength.insert(scope, lane_strength(matrix, scope).into_iter().collect());
        }
        GameEvaluator {
            calibration: Calibration::default(),
            k_matchup,
            k_synergy,
            matchups,
            synergies,
            strength,
            draws: draw_shifts(matrix),
        }
    }

    /// Remplace les K du logit et la version du modèle par ceux de `calibration`.
    #[must_use]
    pub fn with_calibration(mut self, calibration: Calibration) -> Self {
        self.calibration = calibration;
        self
    }

    /// Les K du logit et la version du modèle en vigueur.
    #[must_use]
    pub fn calibration(&self) -> &Calibration {
        &self.calibration
    }

    /// Comme [`GameEvaluator::new`], avec les K stockés dans `derived_values` (`read_shrink_k`,
    /// repli `CONFIDENCE_K`) et la calibration en vigueur ([`Calibration::load`]).
    ///
    /// # Errors
    ///
    /// Erreur de lecture de la base ou valeur stockée illisible.
    pub async fn load(db: &Db, matrix: &MatchupMatrix) -> Result<Self, ModelError> {
        let k = read_shrink_k(db).await?;
        let evaluator = Self::new(matrix, k.matchup_or_fallback(), k.synergy_or_fallback());
        Ok(evaluator.with_calibration(Calibration::load(db).await))
    }

    fn matchup_table(&self, role: Option<Role>) -> Option<&PairTable> {
        self.matchups.get(&role)
    }

    fn synergy_table(&self, role: Option<Role>) -> Option<&PairTable> {
        self.synergies.get(&role)
    }

    /// SPEC-04 §4.3 : l'adversaire de notre poste pèse plus que les autres.
    fn lane_weight(a: Option<Role>, b: Option<Role>) -> f64 {
        if a.is_some() && a == b {
            SAME_LANE_WEIGHT
        } else {
            OTHER_LANE_WEIGHT
        }
    }

    /// Log-odds apporté aux alliés par la paire (champion allié, ennemi) (`matchup_logit`).
    #[must_use]
    pub fn matchup_logit(&self, champion: Placed, enemy: Placed) -> f64 {
        let weight = Self::lane_weight(champion.1, enemy.1);
        let points = self.duel_points(champion, enemy) * self.calibration.k_matchup;
        winrate_points_to_logit(points) * weight
    }

    /// Avantage de `champion` sur `enemy`, en points de winrate rétrécis (SPEC-13), sans pondération
    /// de poste (`duel_points`). Quand un seul côté a des données, on le prend tel quel : une
    /// absence de mesure n'est pas un avantage nul mesuré.
    #[must_use]
    pub fn duel_points(&self, champion: Placed, enemy: Placed) -> f64 {
        let forward = self
            .matchup_table(champion.1)
            .and_then(|t| t.get(&(champion.0, enemy.0)));
        let reverse = self
            .matchup_table(enemy.1)
            .and_then(|t| t.get(&(enemy.0, champion.0)));
        let (delta2, games) = match (forward, reverse) {
            (Some(f), Some(r)) => ((f.0 - r.0) / 2.0, f.1.min(r.1)),
            (Some(f), None) => *f,
            (None, Some(r)) => (-r.0, r.1),
            (None, None) => return 0.0,
        };
        delta2 * confidence(games, Some(self.k_matchup))
    }

    /// Vrai si au moins un des deux points de vue de la paire est mesuré (`has_matchup_data`).
    #[must_use]
    pub fn has_matchup_data(&self, champion: Placed, enemy: Placed) -> bool {
        self.matchup_table(champion.1)
            .is_some_and(|t| t.contains_key(&(champion.0, enemy.0)))
            || self
                .matchup_table(enemy.1)
                .is_some_and(|t| t.contains_key(&(enemy.0, champion.0)))
    }

    /// Log-odds apporté à l'équipe qui possède les deux champions (`synergy_logit`). Symétrique :
    /// le signe est appliqué par l'appelant.
    #[must_use]
    pub fn synergy_logit(&self, champion: Placed, ally: Placed) -> f64 {
        winrate_points_to_logit(self.synergy_points(champion, ally) * self.calibration.k_synergy)
    }

    /// Synergie de la paire en points de winrate rétrécis, sans `K_SYNERGY` (`synergy_points`).
    #[must_use]
    pub fn synergy_points(&self, champion: Placed, ally: Placed) -> f64 {
        let forward = self
            .synergy_table(champion.1)
            .and_then(|t| t.get(&(champion.0, ally.0)));
        let reverse = self
            .synergy_table(ally.1)
            .and_then(|t| t.get(&(ally.0, champion.0)));
        let (delta2, games) = match (forward, reverse) {
            // Écrit comme le Python : `f64::midpoint` peut différer d'un ulp.
            #[allow(clippy::manual_midpoint)]
            (Some(f), Some(r)) => ((f.0 + r.0) / 2.0, f.1.min(r.1)),
            (Some(p), None) | (None, Some(p)) => *p,
            (None, None) => return 0.0,
        };
        delta2 * confidence(games, Some(self.k_synergy))
    }

    /// Force de `champion` sur son poste, en points de winrate au-dessus de la moyenne du poste,
    /// sans `K_INTRINSIC` (`strength_points`). `0.0` sans données.
    #[must_use]
    pub fn strength_points(&self, champion: Placed) -> f64 {
        self.strength
            .get(&champion.1)
            .and_then(|t| t.get(&champion.0))
            .copied()
            .unwrap_or(0.0)
    }

    /// Log-odds apporté à son camp par la force de `champion` (`intrinsic_logit`).
    #[must_use]
    pub fn intrinsic_logit(&self, champion: Placed) -> f64 {
        winrate_points_to_logit(self.strength_points(champion) * self.calibration.k_intrinsic)
    }

    /// Points de winrate que `champion` tire de ses adversaires habituels (ADR-004). `0.0` sans
    /// mesure ; sert au classement seul, jamais au logit (`draw_points`).
    #[must_use]
    pub fn draw_points(&self, champion: Placed) -> f64 {
        champion
            .1
            .and_then(|role| self.draws.get(&role))
            .and_then(|t| t.get(&champion.0))
            .copied()
            .unwrap_or(0.0)
    }

    /// Log-odds qu'ajoute `champion` aux paires déjà posées, du point de vue de son propre camp
    /// (`contribution`). `own_team` et `opposing_team` ne contiennent pas déjà `champion`.
    #[must_use]
    pub fn contribution(
        &self,
        champion: Placed,
        own_team: &[Placed],
        opposing_team: &[Placed],
    ) -> f64 {
        let mut total = self.intrinsic_logit(champion);
        total += py_sum(
            opposing_team
                .iter()
                .map(|&e| self.matchup_logit(champion, e)),
        );
        total += py_sum(own_team.iter().map(|&a| self.synergy_logit(champion, a)));
        total
    }

    /// Log-odds de victoire alliée pour une composition, même partielle (`team_logit`).
    #[must_use]
    pub fn team_logit(&self, allies: &[Placed], enemies: &[Placed]) -> f64 {
        let mut total = 0.0;
        for (index, &champion) in allies.iter().enumerate() {
            total += self.contribution(champion, &allies[..index], enemies);
        }
        for (index, &champion) in enemies.iter().enumerate() {
            total -= self.contribution(champion, &enemies[..index], &[]);
        }
        total
    }

    /// Probabilité de victoire alliée, dans ]0, 1[ (`win_probability`).
    #[must_use]
    pub fn win_probability(&self, allies: &[Placed], enemies: &[Placed]) -> f64 {
        sigmoid(self.team_logit(allies, enemies))
    }

    /// Conversion logit vers probabilité, pour les appelants qui composent eux-mêmes leur logit
    /// par `contribution` (`probability`).
    #[must_use]
    pub fn probability(logit: f64) -> f64 {
        sigmoid(logit)
    }
}
