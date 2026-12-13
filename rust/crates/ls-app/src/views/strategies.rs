//! L'écran Stratégies (`strategies_view` de `src/client/strategies.py`) : la liste des stratégies, celle
//! qui est ouverte (l'active à défaut) et ses poids.
//!
//! Fonction pure : la stratégie active et les stratégies perso entrent, la vue de [`ls_domain::view`] sort
//! (sonde de parité `client_plans`).

use ls_db::repo::settings::StrategyRow;
use ls_domain::config::analysis::{
    STRATEGY_MAX_COUNT, STRATEGY_NAME_MAX, STRATEGY_WEIGHT_MAX, STRATEGY_WEIGHT_STEP,
};
use ls_domain::view::{StrategiesView, StrategyItem, StrategyLimits, StrategyOpen, StrategyWeight};
use ls_model::casefold;
use ls_model::strategy::{Strategy, all_strategies, find_strategy, parse_strategies};
use serde_json::{Value, json};

use super::text::fr;

/// L'aide sous le titre de la stratégie.
const HELP: &str = "1 = valeur calibrée, 0 = terme coupé. Les % de victoire ne changent pas.";

/// Libellé de chaque terme, dans l'ordre de l'écran (`TERM_LABELS`).
pub const TERM_LABELS: [(&str, &str); 5] = [
    ("force", "Force"),
    ("duel", "Duel de lane"),
    ("other", "Matchups hors lane"),
    ("synergy", "Synergie"),
    ("mastery", "Maîtrise"),
];

/// Les stratégies perso lues en base ; une ligne invalide est écartée (`parse_strategies`).
#[must_use]
pub fn custom_of(rows: &[StrategyRow]) -> Vec<Strategy> {
    let entries = rows
        .iter()
        .map(|row| {
            json!({
                "name": row.name, "force": row.force, "duel": row.duel, "other": row.other,
                "synergy": row.synergy, "mastery": row.mastery, "search": row.search,
            })
        })
        .collect();
    parse_strategies(&Value::Array(entries))
}

/// La stratégie de ce nom (casse ignorée) parmi `everything`.
#[must_use]
pub fn named<'a>(everything: &'a [Strategy], name: &str) -> Option<&'a Strategy> {
    let wanted = casefold(name);
    everything.iter().find(|s| casefold(&s.name) == wanted)
}

/// Le poids d'un terme.
#[must_use]
pub fn weight_of(strategy: &Strategy, key: &str) -> f64 {
    match key {
        "force" => strategy.force,
        "duel" => strategy.duel,
        "other" => strategy.other,
        "synergy" => strategy.synergy,
        _ => strategy.mastery,
    }
}

/// `Arbre`, `Anticipation` ou `Immédiat`.
fn mode(strategy: &Strategy) -> String {
    if strategy.tree {
        "Arbre"
    } else if strategy.search {
        "Anticipation"
    } else {
        "Immédiat"
    }
    .to_owned()
}

/// L'écran : `selected` est la stratégie ouverte (une stratégie inconnue ouvre celle par défaut, comme
/// `find_strategy`), l'active si vide ou absente.
#[must_use]
pub fn strategies_view(
    active_raw: Option<&str>,
    custom: &[Strategy],
    selected: Option<&str>,
    notice: Option<String>,
) -> StrategiesView {
    let active = find_strategy(active_raw, custom);
    let everything = all_strategies(custom);
    let chosen = match selected.filter(|name| !name.is_empty()) {
        Some(name) => find_strategy(Some(name), custom),
        None => active.clone(),
    };
    let weights = TERM_LABELS
        .iter()
        .map(|&(key, label)| {
            let value = weight_of(&chosen, key);
            StrategyWeight {
                key: key.to_owned(),
                label: label.to_owned(),
                value,
                text: fr(value, 2),
            }
        })
        .collect();
    StrategiesView {
        notice,
        help: HELP.to_owned(),
        limits: StrategyLimits {
            weight_max: STRATEGY_WEIGHT_MAX,
            weight_step: STRATEGY_WEIGHT_STEP,
            name_max: STRATEGY_NAME_MAX,
            max_count: STRATEGY_MAX_COUNT,
        },
        count: everything.len(),
        active: active.name.clone(),
        selected: StrategyOpen {
            name: chosen.name.clone(),
            system: chosen.system,
            editable: !chosen.system,
            active: chosen.name == active.name,
            search: chosen.search,
            tree: chosen.tree,
            mode: mode(&chosen),
            weights,
        },
        strategies: everything
            .iter()
            .map(|s| StrategyItem {
                name: s.name.clone(),
                system: s.system,
                active: s.name == active.name,
                open: s.name == chosen.name,
                mode: mode(s),
            })
            .collect(),
    }
}
