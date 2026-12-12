//! Meilleur blind pick du pool (`draft/automation.py`, `get_best_champion_from_pool`) : le champion
//! survolé à l'entrée en champ select, avant tout pick.

use ls_domain::{ChampionId, Role};
use ls_model::exposure::{DraftState as DState, d_scores};
use ls_model::shrink::shrunk_lane_winrates;
use ls_model::strategy::WeightedEvaluator;

use crate::recommend::{Context, split_pool};

/// Le champion du pool à survoler quand rien n'est posé ; `None` si le pool est vide.
///
/// Sous Arbre (règle D, SPEC-55) et à poste connu : le n° 1 de la règle D sur une draft vide, `banned`
/// exclus. Sinon la force et la maîtrise aux poids de la stratégie (SPEC-46), corrigées du tirage du
/// vis-à-vis non vu (ADR-004) ; à égalité, le winrate rétréci puis l'ordre du pool. Sans aucun
/// champion exploitable au poste, le premier du pool.
#[must_use]
pub fn best_blind_pick(
    ctx: &Context,
    lane: Option<Role>,
    banned: &[ChampionId],
) -> Option<ChampionId> {
    let first = *ctx.pool().first()?;
    let (eligible, _, _) = split_pool(ctx, lane);
    let models = ctx.models();
    let strategy = ctx.strategy();

    if let Some(lane) = lane.filter(|_| strategy.tree && !eligible.is_empty()) {
        let empty = DState {
            allies: &[],
            enemies: &[],
            unavailable: banned,
        };
        let (matrix, evaluator) = (models.matrix, models.evaluator);
        let scores = d_scores(matrix, evaluator, lane, &eligible, &empty, ctx.popularity());
        if let Some(best) = scores.first() {
            return Some(best.champion);
        }
    }

    let winrates = shrunk_lane_winrates(models.matrix, lane);
    let weighted = WeightedEvaluator::new(models.evaluator, strategy);
    let mut best: Option<(ChampionId, f64, f64)> = None;
    for champion in eligible {
        let Some(&(_, winrate)) = winrates.iter().find(|(id, _)| *id == champion) else {
            continue;
        };
        let placed = (champion, lane);
        let mut score = strategy.force * models.evaluator.intrinsic_logit(placed);
        score += strategy.mastery * ctx.mastery_logit(champion);
        score += weighted.draw_correction(placed, &[]);
        if best.is_none_or(|(_, s, w)| (score, winrate) > (s, w)) {
            best = Some((champion, score, winrate));
        }
    }
    Some(best.map_or(first, |(champion, _, _)| champion))
}
