//! Décision de la build cible à chaque tick (`draft/loadout_import.py`, SPEC-15 §3.2) : la clé
//! `(champion, poste, adversaire)` détermine la build ; elle ne se recalcule que si la clé change, et
//! ne s'écrit que si la build diffère de la dernière écrite.

use ls_domain::{ChampionId, Role};
use serde_json::Value;

use super::build::Build;
use crate::state::DraftState;

/// Ce qui détermine la build cible (`ImportKey`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    /// Champion verrouillé par le joueur local.
    pub champion: ChampionId,
    /// Son poste, s'il est connu.
    pub lane: Option<Role>,
    /// Adversaire direct verrouillé, s'il est le seul ennemi sur la lane.
    pub opponent: Option<ChampionId>,
}

/// Ce qui est écrit dans le client (`_applied`) : le champion, son poste (le libellé du Python est
/// « nom poste », donc déterminé par eux) et la build.
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    /// Champion de la page et du set écrits.
    pub champion: ChampionId,
    /// Poste de la page.
    pub lane: Option<Role>,
    /// La build écrite.
    pub build: Build,
}

/// Égalité Python de deux valeurs JSON optionnelles (`1 == 1.0`).
fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

/// Champion verrouillé par le joueur local, `None` tant qu'il ne fait que survoler.
///
/// Le lock se lit sur l'action `pick` complétée (`completed: true`), jamais sur le champion suivi,
/// renseigné dès le survol. Le champion se lit sur `myTeam` : après un trade, c'est lui qui change,
/// pas l'action.
#[must_use]
pub fn locked_champion(session: &Value) -> Option<ChampionId> {
    let cell = session.get("localPlayerCellId");
    let actions = session.get("actions").and_then(Value::as_array)?;
    let has_locked = actions
        .iter()
        .filter_map(Value::as_array)
        .flatten()
        .any(|action| {
            action.get("type").and_then(Value::as_str) == Some("pick")
                && same(action.get("actorCellId"), cell)
                && action.get("completed").is_some_and(|done| match done {
                    Value::Bool(flag) => *flag,
                    Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
                    Value::Null => false,
                    _ => true,
                })
        });
    if !has_locked {
        return None;
    }
    let me = session
        .get("myTeam")
        .and_then(Value::as_array)?
        .iter()
        .find(|player| same(player.get("cellId"), cell))?;
    let id = me.get("championId")?.as_u64()?;
    u32::try_from(id).ok().filter(|id| *id > 0).map(ChampionId)
}

/// Adversaire direct locké, s'il est le seul ennemi inféré sur notre lane.
#[must_use]
pub fn direct_opponent(state: &DraftState, lane: Option<Role>) -> Option<ChampionId> {
    let lane = lane?;
    let mut rivals = state
        .enemy_picks
        .iter()
        .filter(|champion| state.inferred_roles.get(champion) == Some(&lane));
    let first = rivals.next()?;
    rivals.next().is_none().then_some(*first)
}

impl Target {
    /// La clé de ce tick, `None` si rien n'est verrouillé ou si elle est celle du tick d'avant
    /// (`last`). `fallback_lane` : le poste du joueur quand l'état n'en infère pas au champion.
    #[must_use]
    pub fn next(
        session: &Value,
        state: &DraftState,
        fallback_lane: Option<Role>,
        last: Option<&Target>,
    ) -> Option<Target> {
        let champion = locked_champion(session)?;
        let lane = state
            .inferred_roles
            .get(&champion)
            .copied()
            .or(fallback_lane);
        let target = Target {
            champion,
            lane,
            opponent: direct_opponent(state, lane),
        };
        (last != Some(&target)).then_some(target)
    }
}

/// La cible diffère de ce qui est écrit : on écrit (`target == self._applied` du Python).
#[must_use]
pub fn should_write(target: &Applied, applied: Option<&Applied>) -> bool {
    applied != Some(target)
}
