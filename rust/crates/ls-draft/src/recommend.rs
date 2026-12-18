//! Recommandation de champions pendant la draft (`draft/recommendations.py`, partie calcul de
//! `DraftRecommender._provide`).
//!
//! Approche sans état (SPEC-65 §3, A) : [`Context`] porte la matrice, l'évaluateur, la maîtrise, le
//! pool et la stratégie, construit une fois par draft ; [`recommend`] est pur sur `(&Context,
//! &DraftState)`. Ni console, ni survol automatique, ni journal d'adhérence : ils relèvent de la
//! phase 5. Les `try/except` best-effort du Python deviennent des `Option` et des replis, jamais
//! une panique.

use std::collections::BTreeMap;

use ls_db::Db;
use ls_db::repo::games::list_accounts;
use ls_domain::config::draft::{MIN_CHAMPION_GAMES, SEARCH_TOP_N};
use ls_domain::{ChampionId, Role};
use ls_model::MatchupMatrix;
use ls_model::calibration::Calibration;
use ls_model::exposure::{DraftState as DState, Popularity, d_scores, lane_popularity};
use ls_model::game_eval::{GameEvaluator, Placed};
use ls_model::mastery::{MasteryTerm, to_win_points, with_term};
use ls_model::shrink::read_shrink_k;
use ls_model::strategy::{Strategy, WeightedEvaluator};

use crate::error::DraftError;
use crate::pool::{Pool, load_pools, load_prefs};
use crate::roles::LaneDistributions;
use crate::search::{CandidatePool, DraftSearch, Evaluator, SearchResult, descending};
use crate::state::{DraftState, PickTurn};

/// Tout ce que le classement lit, construit une fois par draft : changer de pool, de stratégie ou
/// de maîtrise reconstruit le contexte (rare).
#[derive(Debug, Clone)]
pub struct Context {
    matrix: MatchupMatrix,
    evaluator: GameEvaluator,
    popularity: Popularity,
    candidates: CandidatePool,
    distributions: LaneDistributions,
    pool: Vec<ChampionId>,
    named_pool: Option<Pool>,
    strategy: Strategy,
    mastery: MasteryTerm,
}

impl Context {
    /// Contexte sur `matrix`, avec les demi-poids de shrink des matchups et des synergies, le pool
    /// du poste (l'ordre est conservé), la stratégie active et ma maîtrise.
    #[must_use]
    pub fn new(
        matrix: MatchupMatrix,
        k_matchup: f64,
        k_synergy: f64,
        pool: Vec<ChampionId>,
        strategy: Strategy,
        mastery: MasteryTerm,
    ) -> Self {
        let evaluator = GameEvaluator::new(&matrix, k_matchup, k_synergy);
        let popularity = lane_popularity(&matrix);
        let candidates = CandidatePool::new(&matrix, SEARCH_TOP_N);
        let distributions = matrix.lane_distributions();
        Self {
            matrix,
            evaluator,
            popularity,
            candidates,
            distributions,
            pool,
            named_pool: None,
            strategy,
            mastery,
        }
    }

    /// Lit la base : matrice, K de shrink (`read_shrink_k`), calibration en vigueur, pool du poste
    /// (`lane`, sinon le pool par défaut), stratégie active et maîtrise du compte local `account`
    /// (`None` : tous les comptes).
    ///
    /// La maîtrise vide est le repli d'une lecture en échec ou d'un compte inconnu, comme
    /// `MasteryTerm.load` ; un pool introuvable donne un pool vide.
    ///
    /// # Errors
    ///
    /// Erreur de lecture de la matrice, des K, des pools ou des réglages.
    pub async fn load(
        db: &Db,
        account: Option<i64>,
        lane: Option<Role>,
    ) -> Result<Self, DraftError> {
        let matrix = MatchupMatrix::load(db).await?;
        let k = read_shrink_k(db).await?;
        let pools = load_pools(db).await?;
        let (pool, _) = pools.resolve_pool_for_lane(lane);
        let named_pool = pool.cloned();
        let pool = pool.map(|pool| pool.champions.clone()).unwrap_or_default();
        let strategy = load_prefs(db).await?.strategy;
        let mastery = read_mastery(db, account).await;
        let (k_matchup, k_synergy) = (k.matchup_or_fallback(), k.synergy_or_fallback());
        let calibration = Calibration::load(db).await;
        let mut ctx = Self::new(matrix, k_matchup, k_synergy, pool, strategy, mastery);
        ctx.evaluator = ctx.evaluator.with_calibration(calibration);
        Ok(Self { named_pool, ..ctx })
    }

    /// Les K du logit et la version du modèle de cette draft : une prédiction est journalisée sous la
    /// version qui l'a produite.
    #[must_use]
    pub fn calibration(&self) -> &Calibration {
        self.evaluator.calibration()
    }

    /// La matrice du référentiel.
    #[must_use]
    pub fn matrix(&self) -> &MatchupMatrix {
        &self.matrix
    }

    /// La stratégie active.
    #[must_use]
    pub fn strategy(&self) -> &Strategy {
        &self.strategy
    }

    /// Parts de poste par champion, pour `parse_session`.
    #[must_use]
    pub fn distributions(&self) -> &LaneDistributions {
        &self.distributions
    }

    /// Champions du pool, dans son ordre.
    #[must_use]
    pub fn pool(&self) -> &[ChampionId] {
        &self.pool
    }

    /// Le pool du poste, avec son nom et son rôle ; `None` hors de [`Self::load`] ou si aucun pool ne
    /// couvre le poste.
    #[must_use]
    pub fn named_pool(&self) -> Option<&Pool> {
        self.named_pool.as_ref()
    }

    /// Parts des champions par poste (règle D).
    pub(crate) fn popularity(&self) -> &Popularity {
        &self.popularity
    }

    /// Évaluateur, matrice et maîtrise, pour l'analyse de fin de draft.
    #[must_use]
    pub fn models(&self) -> crate::final_analysis::Models<'_> {
        crate::final_analysis::Models {
            evaluator: &self.evaluator,
            matrix: &self.matrix,
            mastery: &self.mastery,
        }
    }

    /// Ma maîtrise de `champion`, en log-odds (0 si inconnu ou jamais joué).
    pub(crate) fn mastery_logit(&self, champion: ChampionId) -> f64 {
        self.matrix
            .name(champion)
            .map_or(0.0, |name| self.mastery.logit(name))
    }
}

/// Maîtrise du compte `account` (identifiant local), vide en cas d'erreur ou de compte inconnu.
async fn read_mastery(db: &Db, account: Option<i64>) -> MasteryTerm {
    let puuid = match account {
        None => None,
        Some(id) => match list_accounts(db).await {
            Ok(accounts) => match accounts.into_iter().find(|a| a.id == id) {
                Some(found) => Some(found.puuid),
                None => return MasteryTerm::default(),
            },
            Err(error) => {
                tracing::warn!("[ALERTE] Maîtrise personnelle non chargée ({error})");
                return MasteryTerm::default();
            }
        },
    };
    match MasteryTerm::read(db, puuid.as_deref()).await {
        Ok(term) => term,
        Err(error) => {
            tracing::warn!("[ALERTE] Maîtrise personnelle non chargée ({error})");
            MasteryTerm::default()
        }
    }
}

/// `(connu, exposition)` en points de victoire de chaque candidat (règle D).
pub type Exposure = BTreeMap<ChampionId, (f64, f64)>;

/// Pool séparé par [`split_pool`] : classables, écartés (avec leurs parties), parties des classables.
pub(crate) type SplitPool = (
    Vec<ChampionId>,
    Vec<(ChampionId, i64)>,
    BTreeMap<ChampionId, i64>,
);

/// Ce que `_provide` calcule avant d'afficher (`Analysis`) : le classement et ce qui l'explique.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recommendation {
    /// Poste du joueur local, lu dans la session.
    pub player_lane: Option<Role>,
    /// L'ennemi qui partage ce poste, s'il est posé.
    pub direct_counter: Option<ChampionId>,
    /// Le classement, n° 1 d'abord.
    pub results: Vec<SearchResult>,
    /// Ce que chaque terme de la stratégie apporte à chaque candidat, en points de victoire.
    pub parts: BTreeMap<ChampionId, BTreeMap<String, f64>>,
    /// SPEC-55 : `(connu, exposition)` en points, quand la règle D a ordonné le classement.
    pub exposure: Option<Exposure>,
    /// Parties du candidat au poste, pour les champions classables du pool.
    pub games_by_champion: BTreeMap<ChampionId, i64>,
    /// Champions du pool sans données exploitables, avec leur total de parties.
    pub skipped: Vec<(ChampionId, i64)>,
    /// Victoire prédite de la position actuelle, référence des écarts du classement.
    pub base_probability: Option<f64>,
}

/// `(champion, poste inféré)` de chaque pick (`_placed`).
fn placed(ids: &[ChampionId], state: &DraftState) -> Vec<Placed> {
    ids.iter()
        .map(|&id| (id, state.inferred_roles.get(&id).copied()))
        .collect()
}

/// Les tours à partir du nôtre, notre tour en tête (`_turns_from_our_next_pick`). Les tours qui le
/// précèdent sont retirés : exact quand c'est notre tour, approximatif pour un classement par
/// anticipation.
fn turns_from_our_next_pick(state: &DraftState) -> &[PickTurn] {
    state
        .remaining_picks
        .iter()
        .position(|turn| turn.is_local_player)
        .map_or(&[], |index| &state.remaining_picks[index..])
}

/// Sépare le pool en champions exploitables et champions sans données (`_split_pool`) : sans
/// données pour ce poste, un champion est inconnu, pas « un mauvais pick ».
pub(crate) fn split_pool(ctx: &Context, player_lane: Option<Role>) -> SplitPool {
    let mut playable = Vec::new();
    let mut skipped = Vec::new();
    let mut games_by_champion = BTreeMap::new();
    for &champion in &ctx.pool {
        let matchups = ctx.matrix.matchups_for_draft(champion, player_lane);
        let total_games: i64 = matchups.iter().map(|m| m.games).sum();
        if !matchups.is_empty() && total_games >= MIN_CHAMPION_GAMES {
            playable.push(champion);
            games_by_champion.insert(champion, total_games);
        } else {
            skipped.push((champion, total_games));
        }
    }
    (playable, skipped, games_by_champion)
}

/// Le classement de la stratégie, chaque candidat avec sa victoire du modèle calibré (SPEC-46).
///
/// `score` garde la valeur qui a classé ; `win_probability` devient celle de mon pick et de la
/// réponse du vis-à-vis si la stratégie l'anticipe. À score égal, la victoire départage.
fn calibrated(
    ctx: &Context,
    results: Vec<SearchResult>,
    allies: &[Placed],
    enemies: &[Placed],
) -> Vec<SearchResult> {
    let strategy = &ctx.strategy;
    let weighted = WeightedEvaluator::new(&ctx.evaluator, strategy);
    let mut ranked: Vec<SearchResult> = results
        .into_iter()
        .map(|result| {
            let mut probability = result.win_probability;
            if !strategy.is_calibrated() {
                let mut ally_side = allies.to_vec();
                ally_side.push((result.champion, result.lane));
                let mut enemy_side = enemies.to_vec();
                enemy_side.extend(result.reply);
                probability = with_term(
                    ctx.evaluator.win_probability(&ally_side, &enemy_side),
                    ctx.mastery_logit(result.champion),
                );
            }
            let correction = weighted.draw_correction((result.champion, result.lane), enemies);
            let score = with_term(result.win_probability, correction);
            SearchResult {
                win_probability: probability,
                score: Some(score),
                ..result
            }
        })
        .collect();
    ranked.sort_by(|a, b| {
        descending(a.score.unwrap_or(0.0), b.score.unwrap_or(0.0))
            .then_with(|| descending(a.win_probability, b.win_probability))
    });
    ranked
}

/// Ce que chaque terme de la stratégie apporte à chaque candidat, en points de victoire, sans les
/// termes de poids nul (`_parts`).
fn parts(
    ctx: &Context,
    results: &[SearchResult],
    allies: &[Placed],
    enemies: &[Placed],
) -> BTreeMap<ChampionId, BTreeMap<String, f64>> {
    let strategy = &ctx.strategy;
    let weighted = WeightedEvaluator::new(&ctx.evaluator, strategy);
    results
        .iter()
        .map(|result| {
            let p = weighted.parts((result.champion, result.lane), allies, enemies);
            let terms = [
                ("force", strategy.force, p.force),
                ("duel", strategy.duel, p.duel),
                ("other", strategy.other, p.other),
                ("synergy", strategy.synergy, p.synergy),
            ];
            let kept = terms
                .into_iter()
                .filter(|&(_, weight, _)| weight != 0.0)
                .map(|(name, _, logit)| (name.to_owned(), to_win_points(logit)))
                .collect();
            (result.champion, kept)
        })
        .collect()
}

/// Le classement dans l'ordre de la règle D (SPEC-55), et `(connu, exposition)` en points. Les
/// champions hors de D passent après, dans l'ordre reçu. Sans poste, l'ordre reçu et `None`.
fn exposure_order(
    ctx: &Context,
    results: Vec<SearchResult>,
    allies: &[Placed],
    enemies: &[Placed],
    banned: &[ChampionId],
    player_lane: Option<Role>,
) -> (Vec<SearchResult>, Option<Exposure>) {
    let Some(lane) = player_lane else {
        return (results, None);
    };
    let candidates: Vec<ChampionId> = results.iter().map(|r| r.champion).collect();
    let scores = d_scores(
        &ctx.matrix,
        &ctx.evaluator,
        lane,
        &candidates,
        &DState {
            allies,
            enemies,
            unavailable: banned,
        },
        &ctx.popularity,
    );
    let rank: BTreeMap<ChampionId, usize> = scores
        .iter()
        .enumerate()
        .map(|(index, score)| (score.champion, index))
        .collect();
    let mut ordered: Vec<(usize, SearchResult)> = results.into_iter().enumerate().collect();
    ordered.sort_by_key(|(index, result)| {
        (
            rank.get(&result.champion).copied().unwrap_or(rank.len()),
            *index,
        )
    });
    let exposure = scores
        .iter()
        .map(|score| {
            (
                score.champion,
                (to_win_points(score.known), to_win_points(score.exposure)),
            )
        })
        .collect();
    (
        ordered.into_iter().map(|(_, result)| result).collect(),
        Some(exposure),
    )
}

/// Classe le pool pour la draft `state` (`DraftRecommender._provide`, partie calcul).
///
/// Sans ennemi posé, rien n'est calculé : la recommandation est vide, comme dans le Python où le
/// bloc entier est conditionné à `enemy_picks`.
#[must_use]
pub fn recommend(ctx: &Context, state: &DraftState) -> Recommendation {
    if state.enemy_picks.is_empty() {
        return Recommendation::default();
    }
    let strategy = &ctx.strategy;
    // Notre poste (LCU) et ceux inférés côté ennemi, qui pondèrent les paires dans l'évaluateur.
    let player_lane = state
        .local_player_cell_id
        .and_then(|cell| state.ally_positions.get(&cell))
        .copied();
    let allies = placed(&state.ally_picks, state);
    let enemies = placed(&state.enemy_picks, state);
    let banned: Vec<ChampionId> = state
        .ally_bans
        .iter()
        .chain(&state.enemy_bans)
        .copied()
        .collect();
    let direct_counter = enemies
        .iter()
        .find(|&&(_, lane)| lane.is_some() && lane == player_lane)
        .map(|&(champion, _)| champion);

    let (playable, skipped, games_by_champion) = split_pool(ctx, player_lane);
    let turns = turns_from_our_next_pick(state);

    let mut recommendation = Recommendation {
        player_lane,
        direct_counter,
        games_by_champion,
        skipped,
        base_probability: Some(ctx.evaluator.win_probability(&allies, &enemies)),
        ..Recommendation::default()
    };
    if playable.is_empty() || turns.is_empty() {
        return recommendation;
    }

    let evaluator = if strategy.is_calibrated() {
        Evaluator::Calibrated(&ctx.evaluator)
    } else {
        Evaluator::Weighted(WeightedEvaluator::new(&ctx.evaluator, strategy))
    };
    let search = DraftSearch::new(evaluator, &ctx.candidates);
    let ranked = search.rank(
        &allies,
        &enemies,
        &playable,
        turns,
        &banned,
        player_lane,
        &|champion| strategy.mastery * ctx.mastery_logit(champion),
        strategy.search,
    );
    let mut results = calibrated(ctx, ranked, &allies, &enemies);
    recommendation.parts = parts(ctx, &results, &allies, &enemies);
    if strategy.tree {
        (results, recommendation.exposure) =
            exposure_order(ctx, results, &allies, &enemies, &banned, player_lane);
    }
    recommendation.results = results;
    recommendation
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_db::repo::pools::{
        PoolChampionRow, PoolRow, RolePoolRow, insert_pool_champions, insert_pools,
        insert_role_pools,
    };
    use ls_db::repo::reference::{ChampionRow, MatchupRow, insert_champions, insert_matchups};
    use ls_db::repo::settings::{SettingsRow, insert_settings};

    use super::*;

    /// Zed(3), Ahri(1) au mid contre Annie(2), assez de parties pour être classés ; pool « Mes
    /// mids » (Zed puis Ahri) désigné pour le mid ; stratégie active « Simple ».
    async fn base() -> Db {
        let db = Db::open_in_memory().await.unwrap();
        let mut tx = db.begin().await.unwrap();
        let champion = |id: i64, name: &str| ChampionRow {
            id,
            slug: name.to_lowercase(),
            name: name.to_owned(),
            title: None,
        };
        insert_champions(
            &mut tx,
            &[
                champion(1, "Ahri"),
                champion(2, "Annie"),
                champion(3, "Zed"),
            ],
        )
        .await
        .unwrap();
        let matchup = |champion_id, enemy_id, delta2| MatchupRow {
            champion_id,
            enemy_id,
            role: "middle".to_owned(),
            winrate: 50.0,
            delta1: 0.0,
            delta2,
            pickrate: 5.0,
            games: 500,
        };
        insert_matchups(
            &mut tx,
            &[matchup(3, 2, 2.0), matchup(1, 2, 1.0), matchup(2, 3, -1.0)],
        )
        .await
        .unwrap();
        insert_pools(
            &mut tx,
            &[PoolRow {
                id: 1,
                name: "Mes mids".to_owned(),
                role: Some("middle".to_owned()),
                description: None,
            }],
        )
        .await
        .unwrap();
        let member = |position, champion_id| PoolChampionRow {
            pool_id: 1,
            position,
            champion_id,
        };
        insert_pool_champions(&mut tx, &[member(0, 3), member(1, 1)])
            .await
            .unwrap();
        insert_role_pools(
            &mut tx,
            &[RolePoolRow {
                role: "middle".to_owned(),
                pool_id: 1,
            }],
        )
        .await
        .unwrap();
        insert_settings(
            &mut tx,
            &SettingsRow {
                id: 1,
                auto_hover: None,
                auto_accept_queue: None,
                auto_ban_hover: None,
                active_pool_id: None,
                motion: None,
                active_strategy: Some("Simple".to_owned()),
                meta_role: None,
                scrape_tier: None,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        db
    }

    #[tokio::test]
    async fn load_lit_le_pool_la_strategie_et_une_maitrise_vide() {
        let ctx = Context::load(&base().await, None, Some(Role::Middle))
            .await
            .unwrap();
        assert_eq!(ctx.pool, vec![ChampionId(3), ChampionId(1)]);
        assert_eq!(ctx.strategy.name, "Simple");
        assert!(ctx.mastery_logit(ChampionId(3)).abs() < f64::EPSILON);
        // Un compte inconnu n'a pas de maîtrise : repli sur le terme vide, jamais d'erreur.
        let ctx = Context::load(&base().await, Some(42), None).await.unwrap();
        assert!(ctx.mastery_logit(ChampionId(3)).abs() < f64::EPSILON);
        assert!(ctx.pool.is_empty());
    }

    #[test]
    fn sans_ennemi_pose_la_recommandation_est_vide() {
        let ctx = Context::new(
            MatchupMatrix::default(),
            1.0,
            1.0,
            vec![ChampionId(3)],
            ls_model::strategy::find_strategy(None, &[]),
            MasteryTerm::default(),
        );
        let state = DraftState {
            ally_picks: vec![ChampionId(1)],
            ..DraftState::default()
        };
        assert_eq!(recommend(&ctx, &state), Recommendation::default());
    }
}
