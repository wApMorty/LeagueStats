//! Panneau latéral de la Méta du poste (`aside_view` de `src/client/pool_swipe.py`) : le générateur de pool,
//! les champions exclus, le pool du poste et la première carte d'échange de sa pile.
//!
//! [`read_inputs`] lit tout ce qu'il faut en base ; [`Inputs::aside`] construit la vue sans rien lire ni
//! calculer du générateur : il ne montre que ce qui est déjà dans le [`GenCache`]. Le calcul du générateur
//! est [`generate`]. Les calculs lourds sont sans async : l'appelant les lance hors du fil des commandes.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use ls_db::Db;
use ls_db::repo::pools::{list_pool_exclusions, list_pool_swipes};
use ls_db::repo::reference::list_champions;
use ls_db::repo::scrape_archives::{list_archive_versions, list_archives};
use ls_db::repo::scrape_runs::list_scrape_runs;
use ls_domain::config::analysis::{
    POOL_GEN_CACHE_MAX, POOL_GEN_DEFAULT_SIZE, POOL_GEN_MAX_SIZE, POOL_GEN_MIN_SIZE,
    POOL_SWIPE_DRAG_PX,
};
use ls_domain::view::{
    AsidePool, Duel, GeneratedChampion, GeneratedView, MetaAside, Portrait, Refusal, SwapCardView,
};
use ls_domain::{ChampionId, Role};
use ls_draft::pool::{Pool, Pools, load_pools};
use ls_model::blindability::draw_shifts;
use ls_model::casefold;
use ls_model::exposure::{exposure_tree, lane_popularity};
use ls_model::game_eval::GameEvaluator;
use ls_model::matrix::MatchupMatrix;
use ls_model::pool::generator::{GeneratedPool, generate_pool, mean_score};
use ls_model::pool::swipe::{PoolScorer, SwapCard, swap_cards};
use ls_model::pool::tree::PoolTree;
use ls_model::pool::value::PoolEvaluator;
use ls_model::shrink::read_shrink_k;

use super::Champions;
use super::pool::{Names, by_id, label, read_names, tree_payload};
use super::text::{date_fr, fr, signed};

/// Pourquoi le panneau n'a ni arbre ni pile : la base n'a pas pu être lue (`DB_UNAVAILABLE`).
pub const DB_UNAVAILABLE: &str = "Base de données indisponible";
/// Pourquoi il n'y a pas de carte : le poste n'a pas de pool.
const NO_POOL: &str = "Aucun pool pour ce poste";
/// Pourquoi il n'y a pas de carte : un pool système ne reçoit pas de suggestions.
const SYSTEM_POOL: &str =
    "Pool système : duplique-le sur l'écran Pool pour recevoir des suggestions";
/// Le poste d'une demande dont le poste est inconnu (`DEFAULT_LANE`).
const DEFAULT_LANE: Role = Role::Top;

/// Mode de calcul du générateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Moyenne des scrapes distincts : la base et ses archives (`moyenne`).
    Average,
    /// La base seule (`actuel`).
    Current,
}

impl Mode {
    /// Le mode demandé ; `moyenne` s'il est inconnu (`_mode`).
    #[must_use]
    pub fn parse(text: &str) -> Self {
        if text == "actuel" {
            Self::Current
        } else {
            Self::Average
        }
    }

    /// Le mode, tel que le formulaire l'envoie.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Average => "moyenne",
            Self::Current => "actuel",
        }
    }
}

/// Le poste demandé, ou le poste par défaut s'il est inconnu (`_lane`).
#[must_use]
pub fn lane_of(text: &str) -> Role {
    text.parse().unwrap_or(DEFAULT_LANE)
}

/// La taille de pool demandée ; `POOL_GEN_DEFAULT_SIZE` si ce n'est pas un entier dans la plage (`_size`).
#[must_use]
pub fn size_of(text: &str) -> usize {
    text.trim()
        .parse::<usize>()
        .ok()
        .filter(|size| (POOL_GEN_MIN_SIZE..=POOL_GEN_MAX_SIZE).contains(size))
        .unwrap_or(POOL_GEN_DEFAULT_SIZE)
}

/// Une lecture que la base a refusée : détaillée au journal, résumée à l'écran.
pub(crate) fn failed(what: &str, error: &impl std::fmt::Display) -> Refusal {
    tracing::warn!("[ALERTE] {what} : {error}");
    Refusal::new(format!("{what} : {error}"))
}

/// Le référentiel courant, prêt à scorer.
#[derive(Debug)]
pub struct Base {
    /// Les matrices du scrape actuel.
    pub matrix: MatchupMatrix,
    /// L'évaluateur de duels sur ces matrices.
    pub evaluator: GameEvaluator,
}

/// Tout ce que le panneau et la page lisent en base pour un poste.
#[derive(Debug)]
pub struct Inputs {
    /// Les champions de la base.
    pub names: Names,
    /// Les pools de l'utilisateur et ceux du système.
    pub pools: Pools,
    /// Les champions exclus du générateur sur ce poste.
    pub excluded: Vec<ChampionId>,
    /// Les cartes passées sur ce poste, pour la version courante des données.
    pub passed: Vec<ChampionId>,
    /// Fin du dernier scrape `ok` ou `partial`, en ms ; 0 sans scrape.
    pub version_ms: i64,
    /// Les versions des archives, de la plus récente à la plus ancienne.
    pub archive_versions: Vec<i64>,
    /// Le référentiel courant ; `None` si la base est illisible.
    pub base: Option<Base>,
}

/// Lit les entrées du poste `lane`. Le référentiel illisible ne fait pas échouer la lecture : le panneau
/// le dit à la place de l'arbre.
///
/// # Errors
///
/// [`Refusal`] si les champions, les pools ou les réglages ne se lisent pas.
pub async fn read_inputs(db: &Db, lane: Role) -> Result<Inputs, Refusal> {
    let names = read_names(db)
        .await
        .map_err(|error| failed("Champions non lus", &error))?;
    let pools = load_pools(db)
        .await
        .map_err(|error| failed("Pools non lus", &error))?;
    let version_ms = data_version(db)
        .await
        .map_err(|error| failed("Version des données non lue", &error))?;
    let role = lane.as_str();
    let ids = |rows: Vec<(String, i64)>| -> Vec<ChampionId> {
        rows.into_iter()
            .filter(|(known, _)| known == role)
            .filter_map(|(_, id)| Some(ChampionId(u32::try_from(id).ok()?)))
            .collect()
    };
    let excluded = list_pool_exclusions(db)
        .await
        .map_err(|error| failed("Exclusions non lues", &error))?
        .into_iter()
        .map(|row| (row.role, row.champion_id))
        .collect();
    let passed = list_pool_swipes(db)
        .await
        .map_err(|error| failed("Cartes passées non lues", &error))?
        .into_iter()
        .filter(|row| row.data_version_ms == version_ms)
        .map(|row| (row.role, row.champion_id))
        .collect();
    let archive_versions = list_archive_versions(db)
        .await
        .map_err(|error| failed("Archives non lues", &error))?;
    Ok(Inputs {
        names,
        pools,
        excluded: ids(excluded),
        passed: ids(passed),
        version_ms,
        archive_versions,
        base: read_base(db).await,
    })
}

/// La version des données : la fin du dernier scrape `ok` ou `partial`, 0 sans scrape.
///
/// # Errors
///
/// Erreur de lecture de la base.
pub async fn data_version(db: &Db) -> Result<i64, ls_db::DbError> {
    Ok(list_scrape_runs(db)
        .await?
        .iter()
        .rev()
        .find(|run| matches!(run.status.as_str(), "ok" | "partial"))
        .map_or(0, |run| run.finished_ms))
}

/// Les matrices et l'évaluateur du scrape actuel ; `None`, avec une alerte, si la base ne se lit pas.
async fn read_base(db: &Db) -> Option<Base> {
    let loaded = async {
        let matrix = MatchupMatrix::load(db).await?;
        let evaluator = GameEvaluator::load(db, &matrix).await?;
        Ok::<_, ls_model::ModelError>(Base { matrix, evaluator })
    }
    .await;
    loaded
        .inspect_err(|error| tracing::warn!("[ALERTE] Méta du poste, matrices non lues : {error}"))
        .ok()
}

/// Un échange accepté : ce qu'il faut écrire dans le pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swap {
    /// Le pool du poste ; `None` s'il n'est pas en base.
    pub pool_id: Option<i64>,
    /// Son nom.
    pub pool_name: String,
    /// Le champion qui entre.
    pub incoming: ChampionId,
    /// Le champion qui sort.
    pub outgoing: ChampionId,
    /// La note affichée.
    pub notice: String,
}

/// Clé du cache du générateur : tout ce dont le résultat dépend.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GenKey {
    lane: Role,
    size: usize,
    mode: Mode,
    /// Les exclus, triés.
    excluded: Vec<ChampionId>,
    /// Les champions du pool du poste, dans son ordre.
    pool: Vec<ChampionId>,
    /// Les versions des scrapes scorés, la base d'abord.
    versions: Vec<i64>,
}

/// Le résultat du générateur : le pool, `None` s'il manque des candidats, et le score moyen du pool du
/// poste (`None` sans pool).
#[derive(Debug)]
pub struct Generation {
    /// Le pool généré.
    pub generated: Option<GeneratedPool>,
    /// Le score moyen du pool du poste sur les mêmes scrapes.
    pub current: Option<f64>,
}

/// Les résultats du générateur déjà calculés, par clé (`_GENERATED`) ; vidé au-delà de `POOL_GEN_CACHE_MAX`.
#[derive(Debug, Default)]
pub struct GenCache(Mutex<HashMap<GenKey, Arc<Generation>>>);

impl GenCache {
    /// Le résultat déjà calculé pour cette clé.
    #[must_use]
    pub fn get(&self, key: &GenKey) -> Option<Arc<Generation>> {
        let known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        known.get(key).cloned()
    }

    /// Garde un résultat ; le cache plein est d'abord vidé.
    pub fn put(&self, key: GenKey, value: Arc<Generation>) {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if known.len() >= POOL_GEN_CACHE_MAX {
            known.clear();
        }
        known.insert(key, value);
    }
}

/// Les versions des scrapes à scorer, la base d'abord : les scrapes distincts en mode moyenne, la base
/// seule en mode actuel (`distinct_snapshots`). Une archive sans version (données importées) ou déjà vue est
/// écartée.
fn distinct_versions(base: i64, archives: &[i64], mode: Mode) -> Vec<i64> {
    let mut kept = vec![base];
    if mode == Mode::Current {
        return kept;
    }
    let mut seen: HashSet<i64> = HashSet::new();
    if base != 0 {
        seen.insert(base);
    }
    for &version in archives {
        if version != 0 && seen.insert(version) {
            kept.push(version);
        }
    }
    kept
}

/// Le nom d'un champion de la base, « Champion N » s'il n'y est plus.
fn name_of(labels: &HashMap<ChampionId, &str>, champion: ChampionId) -> String {
    label(labels, champion)
}

/// Le nom et le portrait d'un champion (`portrait`).
fn portrait(
    labels: &HashMap<ChampionId, &str>,
    champions: &Champions,
    champion: ChampionId,
) -> Portrait {
    let name = name_of(labels, champion);
    let img = champions.by_name(&name).map(|(_, img)| img);
    Portrait { name, img }
}

/// La carte d'échange prête pour le gabarit (`_card_view`).
fn card_view(
    card: &SwapCard,
    labels: &HashMap<ChampionId, &str>,
    champions: &Champions,
) -> SwapCardView {
    let duels = |list: &[(ChampionId, f64)]| {
        list.iter()
            .map(|&(enemy, delta)| Duel {
                name: name_of(labels, enemy),
                delta: signed(delta, 2),
            })
            .collect()
    };
    SwapCardView {
        incoming: portrait(labels, champions, card.incoming),
        outgoing: portrait(labels, champions, card.outgoing),
        gain: signed(card.gain, 2),
        counter_gain: signed(card.counter_gain, 2),
        blind_gain: signed(card.blind_gain, 2),
        below_noise: card.below_noise,
        wins: duels(&card.wins),
        losses: duels(&card.losses),
    }
}

/// Le pool généré prêt pour le gabarit (`_generated_view`).
fn generated_view(
    entry: &Generation,
    generated: &GeneratedPool,
    base: &Base,
    champions: &Champions,
    labels: &HashMap<ChampionId, &str>,
) -> GeneratedView {
    let blind: HashMap<ChampionId, f64> = generated.blind.iter().copied().collect();
    let share: HashMap<ChampionId, f64> = generated.counter_share.iter().copied().collect();
    GeneratedView {
        champions: generated
            .champions
            .iter()
            .map(|&champion| {
                let Portrait { name, img } = portrait(labels, champions, champion);
                GeneratedChampion {
                    name,
                    img,
                    blind: signed(blind.get(&champion).copied().unwrap_or(0.0), 2),
                    counter_share: format!(
                        "{} %",
                        fr(share.get(&champion).copied().unwrap_or(0.0) * 100.0, 0)
                    ),
                }
            })
            .collect(),
        score: signed(generated.score, 2),
        per_scrape: generated
            .per_scrape
            .iter()
            .map(|&score| signed(score, 2))
            .collect(),
        gap: entry
            .current
            .map(|current| signed(generated.score - current, 2)),
        tree: generated
            .tree
            .as_ref()
            .map(|tree| tree_payload(tree, &base.matrix, champions)),
        candidates: generated.candidates,
    }
}

/// La pile d'échanges et l'arbre du pool sur le poste, sur un seul scorer (`_stack`) ; `with_cards` à faux :
/// l'arbre seul.
fn stack(
    base: &Base,
    lane: Role,
    pool: &[ChampionId],
    passed: &[ChampionId],
    excluded: &[ChampionId],
    with_cards: bool,
) -> (Vec<SwapCard>, PoolTree) {
    let cards = if with_cards {
        let evaluator = PoolEvaluator::new(&base.matrix, &base.evaluator, Some(lane));
        let draws = draw_shifts(&base.matrix);
        let none = HashMap::new();
        let scorer = PoolScorer::new(&evaluator, draws.get(&lane).unwrap_or(&none));
        swap_cards(&base.matrix, &scorer, pool, passed, excluded)
    } else {
        Vec::new()
    };
    let tree = exposure_tree(
        &base.matrix,
        &base.evaluator,
        lane,
        pool,
        &lane_popularity(&base.matrix),
    );
    (cards, tree)
}

impl Inputs {
    /// Le pool résolu du poste, comme sur l'écran Pool.
    #[must_use]
    pub fn pool(&self, lane: Role) -> Option<&Pool> {
        self.pools.resolve_pool_for_lane(Some(lane)).0
    }

    /// La clé du cache du générateur pour ce poste, cette taille et ce mode.
    #[must_use]
    pub fn key(&self, lane: Role, size: usize, mode: Mode) -> GenKey {
        let mut excluded = self.excluded.clone();
        excluded.sort();
        GenKey {
            lane,
            size,
            mode,
            excluded,
            pool: self
                .pool(lane)
                .map(|pool| pool.champions.clone())
                .unwrap_or_default(),
            versions: distinct_versions(self.version_ms, &self.archive_versions, mode),
        }
    }

    /// La pile du pool du poste, son arbre, le message qui explique l'absence de carte et l'alerte d'une base
    /// illisible. Un pool du système se lit sans pile.
    fn pile(
        &self,
        lane: Role,
        pool: Option<&Pool>,
        version_label: &str,
    ) -> (
        Vec<SwapCard>,
        Option<PoolTree>,
        Option<String>,
        Option<String>,
    ) {
        let Some(pool) = pool else {
            return (Vec::new(), None, Some(NO_POOL.to_owned()), None);
        };
        let computed = self.base.as_ref().map(|base| {
            let args = (&pool.champions, &self.passed, &self.excluded);
            stack(base, lane, args.0, args.1, args.2, !pool.system)
        });
        let Some((cards, tree)) = computed else {
            let message = pool.system.then(|| SYSTEM_POOL.to_owned());
            return (Vec::new(), None, message, Some(DB_UNAVAILABLE.to_owned()));
        };
        let message = if pool.system {
            Some(SYSTEM_POOL.to_owned())
        } else if cards.is_empty() {
            Some(format!(
                "Aucun échange ne fait gagner ce pool sur les données {version_label}"
            ))
        } else {
            None
        };
        (cards, Some(tree), message, None)
    }

    /// L'échange `incoming` contre `outgoing` dans la pile recalculée du poste (`accept`). Calcul lourd.
    ///
    /// # Errors
    ///
    /// [`Refusal`] : pas de pool, pool système, base illisible, ou échange absent de la pile (suggestion
    /// périmée).
    pub fn swap(&self, lane: Role, incoming: &str, outgoing: &str) -> Result<Swap, Refusal> {
        let pool = self.pool(lane).ok_or_else(|| Refusal::new(NO_POOL))?;
        if pool.system {
            return Err(Refusal::new(SYSTEM_POOL));
        }
        let base = self
            .base
            .as_ref()
            .ok_or_else(|| Refusal::new(DB_UNAVAILABLE))?;
        let (cards, _) = stack(
            base,
            lane,
            &pool.champions,
            &self.passed,
            &self.excluded,
            true,
        );
        let labels = by_id(&self.names);
        let (wanted_in, wanted_out) = (casefold(incoming), casefold(outgoing));
        let card = cards
            .iter()
            .find(|card| {
                casefold(&name_of(&labels, card.incoming)) == wanted_in
                    && casefold(&name_of(&labels, card.outgoing)) == wanted_out
            })
            .ok_or_else(|| Refusal::new("Suggestion périmée, la pile a été recalculée"))?;
        let (entering, leaving) = (
            name_of(&labels, card.incoming),
            name_of(&labels, card.outgoing),
        );
        Ok(Swap {
            pool_id: pool.id,
            pool_name: pool.name.clone(),
            incoming: card.incoming,
            outgoing: card.outgoing,
            notice: format!("{entering} remplace {leaving} dans « {} »", pool.name),
        })
    }

    /// Ce que le panneau affiche pour le poste `lane` : pool, première carte et ce qui reste. `notice` est
    /// un message d'action ou d'erreur ; le pool généré n'est montré que s'il est déjà dans `cache` (cette
    /// lecture ne calcule rien du générateur).
    #[must_use]
    pub fn aside(
        &self,
        champions: &Champions,
        lane: Role,
        notice: Option<String>,
        size: usize,
        mode: Mode,
        cache: &GenCache,
    ) -> MetaAside {
        let labels = by_id(&self.names);
        let pool = self.pool(lane);
        let version_label = if self.version_ms > 0 {
            format!("du {}", date_fr(self.version_ms.div_euclid(1000)))
        } else {
            "inconnues".to_owned()
        };
        let (cards, tree, message, stack_error) = self.pile(lane, pool, &version_label);
        let shown = notice.or(stack_error);
        let generated = self.base.as_ref().and_then(|base| {
            let entry = cache.get(&self.key(lane, size, mode))?;
            let generated = entry.generated.as_ref()?;
            Some(generated_view(&entry, generated, base, champions, &labels))
        });
        let mut excluded: Vec<Portrait> = self
            .excluded
            .iter()
            .map(|&champion| portrait(&labels, champions, champion))
            .collect();
        excluded.sort_by_cached_key(|champion| casefold(&champion.name));
        let mut champion_names: Vec<String> =
            self.names.iter().map(|(_, name)| name.clone()).collect();
        champion_names.sort();
        MetaAside {
            lane: lane.as_str().to_owned(),
            pool: pool.map(|pool| AsidePool {
                name: pool.name.clone(),
                champions: pool
                    .champions
                    .iter()
                    .map(|&champion| portrait(&labels, champions, champion))
                    .collect(),
                editable: !pool.system,
            }),
            card: cards
                .first()
                .map(|card| card_view(card, &labels, champions)),
            remaining: cards.len(),
            message,
            version_label,
            notice: shown,
            tree: match (&tree, &self.base) {
                (Some(tree), Some(base)) => Some(tree_payload(tree, &base.matrix, champions)),
                _ => None,
            },
            drag_px: POOL_SWIPE_DRAG_PX,
            sizes: (POOL_GEN_MIN_SIZE..=POOL_GEN_MAX_SIZE).collect(),
            size,
            mode: mode.as_str().to_owned(),
            exclusions: excluded,
            champion_names,
            generated,
        }
    }
}

/// Un panneau sans rien : les tests de la page le posent à côté de ses matrices.
#[cfg(test)]
pub(crate) fn empty_aside(lane: Role) -> MetaAside {
    Inputs {
        names: Vec::new(),
        pools: Pools::default(),
        excluded: Vec::new(),
        passed: Vec::new(),
        version_ms: 0,
        archive_versions: Vec::new(),
        base: None,
    }
    .aside(
        &Champions::default(),
        lane,
        None,
        POOL_GEN_DEFAULT_SIZE,
        Mode::Average,
        &GenCache::default(),
    )
}

/// Calcule le pool généré et le score moyen du pool du poste, un scorer par scrape (`_compute`). Calcul
/// lourd, sans async : à lancer hors du fil des commandes. `others` : les matrices des archives gardées.
#[must_use]
pub fn compute(base: &Base, others: &[MatchupMatrix], k: (f64, f64), key: &GenKey) -> Generation {
    let games: Vec<GameEvaluator> = others
        .iter()
        // Mêmes K de logit que l'évaluateur du scrape actuel.
        .map(|matrix| {
            GameEvaluator::new(matrix, k.0, k.1)
                .with_calibration(base.evaluator.calibration().clone())
        })
        .collect();
    let matrices =
        std::iter::once((&base.matrix, &base.evaluator)).chain(others.iter().zip(&games));
    let lane = key.lane;
    let evaluators: Vec<PoolEvaluator<'_>> = matrices
        .clone()
        .map(|(matrix, game)| PoolEvaluator::new(matrix, game, Some(lane)))
        .collect();
    let draws: Vec<_> = matrices.map(|(matrix, _)| draw_shifts(matrix)).collect();
    let none = HashMap::new();
    let scorers: Vec<PoolScorer<'_>> = evaluators
        .iter()
        .zip(&draws)
        .map(|(evaluator, draws)| PoolScorer::new(evaluator, draws.get(&lane).unwrap_or(&none)))
        .collect();
    let mut generated = generate_pool(&base.matrix, &scorers, key.size, &key.excluded);
    let current = (!key.pool.is_empty()).then(|| mean_score(&scorers, &key.pool));
    if let Some(found) = generated.as_mut() {
        found.tree = Some(exposure_tree(
            &base.matrix,
            &base.evaluator,
            lane,
            &found.champions,
            &lane_popularity(&base.matrix),
        ));
    }
    Generation { generated, current }
}

/// Les matrices des archives dont les versions sont dans `versions` (hors la base, en tête), dans leur
/// ordre ; une archive illisible est écartée.
async fn archive_matrices(db: &Db, versions: &[i64]) -> Result<Vec<MatchupMatrix>, Refusal> {
    let champions = list_champions(db)
        .await
        .map_err(|error| failed("Champions non lus", &error))?;
    let archives = list_archives(db)
        .await
        .map_err(|error| failed("Archives non lues", &error))?;
    Ok(versions
        .iter()
        .skip(1)
        .filter_map(|version| {
            archives
                .iter()
                .find(|archive| archive.scraped_ms == *version)
        })
        .filter_map(|archive| {
            let content = &archive.content;
            MatchupMatrix::from_db_rows(
                &champions,
                &content.roles,
                &content.matchups,
                &content.synergies,
            )
            .inspect_err(|error| tracing::warn!("[ALERTE] Archive de scrape illisible : {error}"))
            .ok()
        })
        .collect())
}

/// Le pool généré du poste, en cache : calculé hors du fil des commandes s'il n'y est pas encore.
///
/// # Errors
///
/// [`Refusal`] si la base est illisible, ou s'il manque des candidats pour la taille demandée.
pub async fn generate(
    db: &Db,
    inputs: &Arc<Inputs>,
    lane: Role,
    size: usize,
    mode: Mode,
    cache: &GenCache,
) -> Result<Arc<Generation>, Refusal> {
    if inputs.base.is_none() {
        return Err(Refusal::new(DB_UNAVAILABLE));
    }
    let key = inputs.key(lane, size, mode);
    let entry = if let Some(entry) = cache.get(&key) {
        entry
    } else {
        let others = archive_matrices(db, &key.versions).await?;
        let k = read_shrink_k(db)
            .await
            .map_err(|error| failed("K du shrink non lu", &error))?;
        let k = (k.matchup_or_fallback(), k.synergy_or_fallback());
        let (shared, wanted) = (Arc::clone(inputs), key.clone());
        let computed = tokio::task::spawn_blocking(move || {
            shared
                .base
                .as_ref()
                .map(|base| compute(base, &others, k, &wanted))
        })
        .await;
        let Ok(Some(computed)) = computed else {
            return Err(Refusal::new(DB_UNAVAILABLE));
        };
        let entry = Arc::new(computed);
        cache.put(key, Arc::clone(&entry));
        entry
    };
    if entry.generated.is_none() {
        return Err(Refusal::new(format!(
            "Pas assez de champions pour un pool de {size}"
        )));
    }
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_scrapes_distincts_ecartent_les_doublons_et_les_archives_sans_version() {
        assert_eq!(
            distinct_versions(30, &[20, 20, 0, 30, 10], Mode::Average),
            [30, 20, 10]
        );
        assert_eq!(distinct_versions(0, &[20, 0], Mode::Average), [0, 20]);
        assert_eq!(distinct_versions(30, &[20, 10], Mode::Current), [30]);
    }

    #[test]
    fn une_demande_invalide_revient_au_defaut() {
        assert_eq!(lane_of("middle"), Role::Middle);
        assert_eq!(lane_of("mid"), Role::Top);
        assert_eq!(lane_of(""), Role::Top);
        assert_eq!(size_of("4"), 4);
        for text in ["", "2", "7", "x", "-1"] {
            assert_eq!(size_of(text), POOL_GEN_DEFAULT_SIZE, "{text}");
        }
        assert_eq!(Mode::parse("actuel"), Mode::Current);
        assert_eq!(Mode::parse("moyenne"), Mode::Average);
        assert_eq!(Mode::parse("autre"), Mode::Average);
    }

    #[test]
    fn le_cache_est_vide_quand_il_est_plein() {
        let cache = GenCache::default();
        let key = |size| GenKey {
            lane: Role::Top,
            size,
            mode: Mode::Average,
            excluded: Vec::new(),
            pool: Vec::new(),
            versions: vec![1],
        };
        let entry = Arc::new(Generation {
            generated: None,
            current: None,
        });
        for size in 0..POOL_GEN_CACHE_MAX {
            cache.put(key(size), Arc::clone(&entry));
        }
        assert!(cache.get(&key(0)).is_some());
        cache.put(key(1000), entry);
        assert!(cache.get(&key(0)).is_none());
        assert!(cache.get(&key(1000)).is_some());
    }

    #[test]
    fn sans_base_lisible_le_panneau_le_dit_mais_garde_ses_listes() {
        let aside = empty_aside(Role::Middle);
        assert_eq!(aside.message.as_deref(), Some(NO_POOL));
        assert!(aside.pool.is_none() && aside.card.is_none() && aside.generated.is_none());
        assert_eq!((aside.size, aside.mode.as_str()), (5, "moyenne"));
        assert_eq!(aside.sizes, [3, 4, 5, 6]);
        assert_eq!(aside.version_label, "inconnues");
    }
}
