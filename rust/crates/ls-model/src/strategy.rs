//! Stratégies de draft (SPEC-46, `analysis/strategy.py`) : poids par terme du classement de pick.
//!
//! Une stratégie règle le poids de chaque terme de [`GameEvaluator`] (force, duel de lane,
//! matchups hors lane, synergie, maîtrise) et le mode de calcul. Elle ne touche ni aux
//! probabilités affichées ni au modèle calibré : [`WeightedEvaluator`] applique les poids
//! par-dessus les termes de `GameEvaluator`, qui reste la référence.
//!
//! La stratégie système « Arbre » (SPEC-54) classe les champions par l'arbre du pool ; c'est la
//! stratégie par défaut. Une stratégie perso n'est jamais un arbre.

use std::collections::HashSet;
use std::sync::LazyLock;

use ls_domain::config::analysis::{STRATEGY_DEFAULT, STRATEGY_NAME_MAX, STRATEGY_WEIGHT_MAX};
use serde_json::{Map, Value, json};

use crate::casefold;
use crate::game_eval::{GameEvaluator, Placed};
use crate::stats::{py_sum, winrate_points_to_logit};

/// Termes pondérés, dans l'ordre de l'écran. La maîtrise est appliquée par le moteur, pas ici.
pub const WEIGHTS: [&str; 5] = ["force", "duel", "other", "synergy", "mastery"];

/// Stratégie invalide : le message est celui, en français, du Python.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum StrategyError {
    /// Le nom n'est pas du texte.
    #[error("le nom de la stratégie doit être du texte")]
    NameNotText,
    /// Le nom est vide après suppression des espaces.
    #[error("le nom de la stratégie est vide")]
    NameEmpty,
    /// Le nom dépasse `STRATEGY_NAME_MAX` caractères.
    #[error("le nom fait plus de {max} caractères")]
    NameTooLong {
        /// Longueur maximale.
        max: usize,
    },
    /// Le nom est celui d'une stratégie système.
    #[error("« {0} » est le nom d'une stratégie de base")]
    NameIsSystem(String),
    /// Un poids est absent (ou `null`).
    #[error("le poids « {0} » est absent")]
    WeightMissing(&'static str),
    /// Un poids n'est pas un nombre.
    #[error("le poids « {0} » doit être un nombre")]
    WeightNotNumber(&'static str),
    /// Un poids n'est pas fini.
    #[error("le poids « {0} » n'est pas un nombre fini")]
    WeightNotFinite(&'static str),
    /// Un poids sort de `[0, STRATEGY_WEIGHT_MAX]`.
    #[error("le poids « {weight} » doit être entre 0 et {max}")]
    WeightOutOfRange {
        /// Terme concerné.
        weight: &'static str,
        /// Poids maximal.
        max: f64,
    },
    /// Tous les poids sont nuls.
    #[error("au moins un poids doit être non nul")]
    AllZero,
}

/// Poids par terme (0 à `STRATEGY_WEIGHT_MAX`) et mode de calcul d'une stratégie.
#[derive(Debug, Clone, PartialEq)]
pub struct Strategy {
    /// Nom affiché.
    pub name: String,
    /// Poids de la force intrinsèque.
    pub force: f64,
    /// Poids du duel de lane.
    pub duel: f64,
    /// Poids des matchups hors lane.
    pub other: f64,
    /// Poids des synergies.
    pub synergy: f64,
    /// Poids de la maîtrise.
    pub mastery: f64,
    /// `false` : calcul immédiat ; `true` : réponse du vis-à-vis.
    pub search: bool,
    /// Stratégie système (non modifiable).
    pub system: bool,
    /// Classement par l'arbre du pool (SPEC-54), jamais une stratégie perso.
    pub tree: bool,
}

impl Strategy {
    /// Les cinq poids, dans l'ordre de [`WEIGHTS`].
    fn weights(&self) -> [f64; 5] {
        [
            self.force,
            self.duel,
            self.other,
            self.synergy,
            self.mastery,
        ]
    }

    /// Tous les poids à 1 : le logit de la stratégie est celui de `GameEvaluator`
    /// (`is_calibrated`).
    #[must_use]
    #[allow(clippy::float_cmp)]
    pub fn is_calibrated(&self) -> bool {
        self.weights().iter().all(|&w| w == 1.0)
    }
}

fn system(name: &str, weights: [f64; 5], search: bool, tree: bool) -> Strategy {
    Strategy {
        name: name.to_owned(),
        force: weights[0],
        duel: weights[1],
        other: weights[2],
        synergy: weights[3],
        mastery: weights[4],
        search,
        system: true,
        tree,
    }
}

/// Les quatre stratégies système.
pub static SYSTEM_STRATEGIES: LazyLock<[Strategy; 4]> = LazyLock::new(|| {
    [
        system("Simple", [1.0, 1.0, 1.0, 0.0, 1.0], false, false),
        system("Counter", [0.5, 2.0, 1.0, 0.0, 0.25], false, false),
        system("Complet", [1.0, 1.0, 1.0, 1.0, 1.0], true, false),
        // Les poids ne servent qu'au repli « poste inconnu » et à la victoire calibrée (SPEC-54 §2).
        system("Arbre", [1.0, 1.0, 0.0, 0.0, 0.0], false, true),
    ]
});

/// Stratégie perso validée depuis un objet JSON (préférences ou formulaire). Le pas des curseurs
/// n'est pas contrôlé : c'est un réglage de l'interface (`strategy_from_dict`).
///
/// # Errors
///
/// [`StrategyError`] si le nom ou un poids est invalide.
pub fn strategy_from_dict(raw: &Map<String, Value>) -> Result<Strategy, StrategyError> {
    let Some(Value::String(name)) = raw.get("name") else {
        return Err(StrategyError::NameNotText);
    };
    // `str.strip()` du Python : les espaces Unicode et les séparateurs ASCII 0x1C à 0x1F.
    let name = name.trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c));
    if name.is_empty() {
        return Err(StrategyError::NameEmpty);
    }
    if name.chars().count() > STRATEGY_NAME_MAX {
        return Err(StrategyError::NameTooLong {
            max: STRATEGY_NAME_MAX,
        });
    }
    let folded = casefold(name);
    if SYSTEM_STRATEGIES
        .iter()
        .any(|s| casefold(&s.name) == folded)
    {
        return Err(StrategyError::NameIsSystem(name.to_owned()));
    }

    let mut weights = [0.0_f64; 5];
    for (slot, weight) in weights.iter_mut().zip(WEIGHTS) {
        let value = match raw.get(weight) {
            None | Some(Value::Null) => return Err(StrategyError::WeightMissing(weight)),
            Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
            Some(_) => return Err(StrategyError::WeightNotNumber(weight)),
        };
        if !value.is_finite() {
            return Err(StrategyError::WeightNotFinite(weight));
        }
        if !(0.0..=STRATEGY_WEIGHT_MAX).contains(&value) {
            return Err(StrategyError::WeightOutOfRange {
                weight,
                max: STRATEGY_WEIGHT_MAX,
            });
        }
        *slot = value;
    }
    if weights.iter().all(|&w| w == 0.0) {
        return Err(StrategyError::AllZero);
    }
    Ok(Strategy {
        name: name.to_owned(),
        force: weights[0],
        duel: weights[1],
        other: weights[2],
        synergy: weights[3],
        mastery: weights[4],
        search: raw.get("search") == Some(&Value::Bool(true)),
        system: false,
        tree: false,
    })
}

/// Forme persistée d'une stratégie : nom, poids et mode de calcul (`strategy_to_dict`).
#[must_use]
pub fn strategy_to_dict(strategy: &Strategy) -> Value {
    let mut data = Map::new();
    data.insert("name".to_owned(), json!(strategy.name));
    for (weight, value) in WEIGHTS.into_iter().zip(strategy.weights()) {
        data.insert(weight.to_owned(), json!(value));
    }
    data.insert("search".to_owned(), json!(strategy.search));
    Value::Object(data)
}

/// Stratégies perso lues de `user_prefs.json` ; une entrée invalide ou un doublon (nom sans casse)
/// est écarté (`parse_strategies`). Pas de bornage sur `STRATEGY_MAX_COUNT` : il s'applique à
/// l'écriture.
#[must_use]
pub fn parse_strategies(raw: &Value) -> Vec<Strategy> {
    let Value::Array(entries) = raw else {
        return Vec::new();
    };
    let mut strategies = Vec::new();
    let mut seen = HashSet::new();
    for entry in entries {
        let Value::Object(entry) = entry else {
            continue;
        };
        let Ok(strategy) = strategy_from_dict(entry) else {
            continue;
        };
        if seen.insert(casefold(&strategy.name)) {
            strategies.push(strategy);
        }
    }
    strategies
}

/// Les stratégies système, puis les perso (`all_strategies`).
#[must_use]
pub fn all_strategies(custom: &[Strategy]) -> Vec<Strategy> {
    SYSTEM_STRATEGIES.iter().chain(custom).cloned().collect()
}

/// La stratégie `name` (casse ignorée), sinon `STRATEGY_DEFAULT` (`find_strategy`).
#[must_use]
pub fn find_strategy(name: Option<&str>, custom: &[Strategy]) -> Strategy {
    if let Some(name) = name {
        let wanted = casefold(name);
        if let Some(found) = all_strategies(custom)
            .into_iter()
            .find(|s| casefold(&s.name) == wanted)
        {
            return found;
        }
    }
    let default = casefold(STRATEGY_DEFAULT);
    SYSTEM_STRATEGIES
        .iter()
        .find(|s| casefold(&s.name) == default)
        .unwrap_or(&SYSTEM_STRATEGIES[0])
        .clone()
}

/// Vrai si les deux champions sont sur le même poste connu (duel, sinon hors lane).
fn same_lane(champion: Placed, enemy: Placed) -> bool {
    champion.1.is_some() && champion.1 == enemy.1
}

/// Log-odds pondérés par terme de [`WeightedEvaluator::parts`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parts {
    /// Force intrinsèque pondérée.
    pub force: f64,
    /// Duel de lane pondéré.
    pub duel: f64,
    /// Matchups hors lane pondérés.
    pub other: f64,
    /// Synergies pondérées.
    pub synergy: f64,
}

/// L'interface de [`GameEvaluator`] dont la recherche a besoin, avec les poids d'une stratégie.
/// Les termes restent ceux de `GameEvaluator` ; seuls les poids changent.
#[derive(Debug, Clone, Copy)]
pub struct WeightedEvaluator<'a> {
    /// Évaluateur de référence.
    pub base: &'a GameEvaluator,
    /// Poids appliqués.
    pub strategy: &'a Strategy,
}

impl<'a> WeightedEvaluator<'a> {
    /// Applique `strategy` par-dessus `base`.
    #[must_use]
    pub fn new(base: &'a GameEvaluator, strategy: &'a Strategy) -> Self {
        WeightedEvaluator { base, strategy }
    }

    /// Log-odds pondérés par terme ; somme égale à `contribution` à l'arrondi près (`parts`).
    #[must_use]
    pub fn parts(&self, champion: Placed, own_team: &[Placed], opposing_team: &[Placed]) -> Parts {
        let strategy = self.strategy;
        let mut duel = 0.0;
        let mut other = 0.0;
        for &enemy in opposing_team {
            let logit = self.base.matchup_logit(champion, enemy);
            if same_lane(champion, enemy) {
                duel += logit;
            } else {
                other += logit;
            }
        }
        let synergy = py_sum(
            own_team
                .iter()
                .map(|&a| self.base.synergy_logit(champion, a)),
        );
        Parts {
            force: strategy.force * self.base.intrinsic_logit(champion),
            duel: strategy.duel * duel,
            other: strategy.other * other,
            synergy: strategy.synergy * synergy,
        }
    }

    /// Log-odds à ajouter au score de classement de `champion`, jamais à ses probabilités
    /// (ADR-004). La force contient déjà les adversaires que le champion rencontre d'habitude :
    /// vis-à-vis vu, le duel le compte aussi, on retire tout le tirage ; vis-à-vis non vu, un
    /// contre-pick perd le gain qu'il ne tirera pas (`draw_correction`).
    #[must_use]
    pub fn draw_correction(&self, champion: Placed, opposing_team: &[Placed]) -> f64 {
        let mut points = self.base.draw_points(champion);
        if !opposing_team.iter().any(|&e| same_lane(champion, e)) {
            points = points.max(0.0);
        }
        -self.strategy.force * winrate_points_to_logit(points * self.base.calibration().k_intrinsic)
    }

    /// Log-odds pondérés qu'ajoute `champion`, du point de vue de son camp (`contribution`).
    /// Sommé en ligne, dans l'ordre de `GameEvaluator` : à poids 1, le résultat est identique bit
    /// à bit à `GameEvaluator::contribution`.
    #[must_use]
    pub fn contribution(
        &self,
        champion: Placed,
        own_team: &[Placed],
        opposing_team: &[Placed],
    ) -> f64 {
        let strategy = self.strategy;
        let mut matchups = 0.0;
        for &enemy in opposing_team {
            let weight = if same_lane(champion, enemy) {
                strategy.duel
            } else {
                strategy.other
            };
            matchups += weight * self.base.matchup_logit(champion, enemy);
        }
        let mut synergies = 0.0;
        for &ally in own_team {
            synergies += strategy.synergy * self.base.synergy_logit(champion, ally);
        }
        strategy.force * self.base.intrinsic_logit(champion) + matchups + synergies
    }

    /// Log-odds pondérés de victoire alliée : même double boucle que
    /// `GameEvaluator::team_logit` (`team_logit`).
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

    /// Conversion logit vers probabilité (`probability`).
    #[must_use]
    pub fn probability(logit: f64) -> f64 {
        GameEvaluator::probability(logit)
    }
}
