//! Build de la draft, partagée par la boucle et l'écran : `OneTricks` d'abord, `LoLalytics` en repli. Une
//! page se lit une fois, et les deux calculent la même build.
//!
//! La page générale et celle du duel viennent toujours de la même source : leurs pick rates se
//! comparent entre eux, jamais d'un site à l'autre.

use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use ls_domain::config::draft::LOADOUT_TIMEOUT_S;
use ls_domain::lolalytics::BuildStats;
use ls_domain::{ChampionId, Role};
use ls_draft::loadout::build::{Build, Substitution, adapt_to_matchup, pick_build, trim};
use ls_draft::loadout::lolalytics::{Trees, build_for};
use ls_scrape::ScrapeError;
use ls_scrape::lolalytics::read_build_stats;
use ls_scrape::onetricks::read_page_value;
use ls_scrape::source::Source;
use serde_json::Value;
use tokio::sync::Mutex;

/// Une lecture par clé, `None` tant qu'elle n'est pas faite ; son verrou est tenu pendant qu'elle se fait.
type Slots<K, T> = std::sync::Mutex<BTreeMap<K, Arc<Mutex<Option<T>>>>>;
/// (champion, poste, vis-à-vis), les champions par leur nom.
type PageKey = (String, Option<Role>, Option<String>);
/// (champion, poste, vis-à-vis, palier).
type StatsKey = (ChampionId, Role, Option<ChampionId>, String);

/// Page lue, mais où il manque de quoi composer une build (ou arbres de runes absents).
const UNUSABLE: &str = "build incalculable";

/// Pages de build lues, gardées pour la session.
#[derive(Debug, Default)]
pub struct Builds {
    /// Pages `OneTricks` réduites ; un refus (`None`) est gardé jusqu'à [`Builds::forget_refusals`].
    onetricks: Slots<PageKey, Option<Arc<Value>>>,
    /// Pages `LoLalytics`, succès seulement.
    lolalytics: Slots<StatsKey, Arc<BuildStats>>,
}

/// La build demandée.
#[derive(Debug, Clone, Copy)]
pub struct Ask<'a> {
    /// Champion : identifiant et nom.
    pub champion: (ChampionId, &'a str),
    /// Son poste ; sans lui, pas de repli.
    pub lane: Option<Role>,
    /// Vis-à-vis, s'il est connu.
    pub opponent: Option<(ChampionId, &'a str)>,
    /// Palier des pages `LoLalytics`.
    pub tier: &'a str,
    /// Arbres de runes, pour composer la page du repli.
    pub trees: &'a Trees,
}

/// Une build calculée et les pages dont elle vient.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// La build, adaptée au duel si sa page est là.
    pub build: Build,
    /// Ce que le duel y a changé.
    pub substitutions: Vec<Substitution>,
    /// Sa source.
    pub pages: Pages,
}

/// Les pages d'une build, toutes du même site.
#[derive(Debug, Clone)]
pub enum Pages {
    /// Pages `OneTricks` réduites.
    OneTricks {
        /// Page générale.
        general: Arc<Value>,
        /// Page du duel.
        duel: Option<Arc<Value>>,
    },
    /// Pages `LoLalytics`.
    LoLalytics {
        /// Page générale.
        general: Arc<BuildStats>,
        /// Page du duel.
        duel: Option<Arc<BuildStats>>,
    },
}

impl Pages {
    /// Nom de la source dans l'instantané et les vues.
    #[must_use]
    pub fn source(&self) -> &'static str {
        match self {
            Self::OneTricks { .. } => "onetricks",
            Self::LoLalytics { .. } => "lolalytics",
        }
    }

    /// La build tient compte du vis-à-vis.
    #[must_use]
    pub fn has_duel(&self) -> bool {
        match self {
            Self::OneTricks { duel, .. } => duel.is_some(),
            Self::LoLalytics { duel, .. } => duel.is_some(),
        }
    }
}

impl Builds {
    /// La build de `ask` ; `None` si aucune source ne la donne. `OneTricks` sert s'il donne tout ce qui
    /// est demandé ; sinon toute la build vient de `LoLalytics`, pour rester adaptée au duel. La build
    /// générale d'`OneTricks` reste le dernier recours.
    pub async fn load<S: Source>(&self, source: &S, ask: &Ask<'_>) -> Option<Loaded> {
        let onetricks = self.load_onetricks(source, ask).await;
        let complete = |loaded: &Loaded| ask.opponent.is_none() || loaded.pages.has_duel();
        if onetricks.as_ref().is_some_and(complete) {
            return onetricks;
        }
        let lolalytics = self.load_lolalytics(source, ask).await;
        if lolalytics.as_ref().is_some_and(complete) {
            return lolalytics;
        }
        onetricks.or(lolalytics)
    }

    async fn load_onetricks<S: Source>(&self, source: &S, ask: &Ask<'_>) -> Option<Loaded> {
        let champion = ask.champion.1;
        let general = self.page(source, champion, ask.lane, None).await?;
        let Some(build) = pick_build(&general) else {
            report("OneTricks", champion, None, UNUSABLE);
            return None;
        };
        let mut loaded = Loaded {
            build,
            substitutions: Vec::new(),
            pages: Pages::OneTricks {
                general: Arc::clone(&general),
                duel: None,
            },
        };
        if let Some((_, opponent)) = ask.opponent
            && let Some(duel) = self.page(source, champion, ask.lane, Some(opponent)).await
        {
            if let Some((build, substitutions)) = adapt_to_matchup(&general, &duel) {
                let duel = Some(duel);
                loaded = Loaded {
                    build,
                    substitutions,
                    pages: Pages::OneTricks { general, duel },
                };
            } else {
                report("OneTricks", champion, Some(opponent), UNUSABLE);
            }
        }
        Some(loaded)
    }

    async fn load_lolalytics<S: Source>(&self, source: &S, ask: &Ask<'_>) -> Option<Loaded> {
        let champion = ask.champion.1;
        let Some(lane) = ask.lane else {
            report("LoLalytics", champion, None, "poste inconnu");
            return None;
        };
        let duel = async {
            match ask.opponent {
                Some(_) => self.stats(source, ask, lane, ask.opponent).await,
                None => None,
            }
        };
        let (general, duel) = tokio::join!(self.stats(source, ask, lane, None), duel);
        let general = general?;
        let Some((build, substitutions)) = build_for(&general, duel.as_deref(), ask.trees) else {
            report("LoLalytics", champion, None, UNUSABLE);
            return None;
        };
        Some(Loaded {
            build,
            substitutions,
            pages: Pages::LoLalytics { general, duel },
        })
    }

    /// Page `OneTricks` de `champion` à `lane`, face à `opponent` si donné ; `None` au bout de
    /// [`LOADOUT_TIMEOUT_S`], ou si elle est absente ou illisible. Deux demandes simultanées de la même
    /// page ne font qu'une lecture, et un refus n'est pas retenté avant la draft suivante.
    pub async fn page<S: Source>(
        &self,
        source: &S,
        champion: &str,
        lane: Option<Role>,
        opponent: Option<&str>,
    ) -> Option<Arc<Value>> {
        let key = (champion.to_owned(), lane, opponent.map(str::to_owned));
        let slot = slot(&self.onetricks, key);
        let mut known = slot.lock().await;
        if known.is_none() {
            let read = async {
                let raw = read_page_value(source, champion, lane, opponent).await?;
                let unreadable = || ScrapeError::Decode("page OneTricks illisible".to_owned());
                trim(&raw).map(Arc::new).ok_or_else(unreadable)
            };
            *known = Some(within("OneTricks", champion, opponent, read).await);
        }
        known.clone().flatten()
    }

    async fn stats<S: Source>(
        &self,
        source: &S,
        ask: &Ask<'_>,
        lane: Role,
        opponent: Option<(ChampionId, &str)>,
    ) -> Option<Arc<BuildStats>> {
        let rival = opponent.map(|(id, _)| id);
        let key = (ask.champion.0, lane, rival, ask.tier.to_owned());
        let slot = slot(&self.lolalytics, key);
        let mut known = slot.lock().await;
        if known.is_none() {
            let read = read_build_stats(source, ask.champion, lane, opponent, ask.tier);
            let name = opponent.map(|(_, name)| name);
            let stats = within("LoLalytics", ask.champion.1, name, read).await;
            *known = stats.map(Arc::new);
        }
        known.clone()
    }

    /// Oublie les refus d'`OneTricks` : une nouvelle draft a droit à un nouvel essai.
    pub fn forget_refusals(&self) {
        let mut slots = self
            .onetricks
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // Une lecture en cours n'est pas un refus.
        slots.retain(|_, slot| slot.try_lock().map_or(true, |known| *known != Some(None)));
    }
}

fn slot<K: Ord, T>(slots: &Slots<K, T>, key: K) -> Arc<Mutex<Option<T>>> {
    let mut slots = slots.lock().unwrap_or_else(PoisonError::into_inner);
    let slot = slots
        .entry(key)
        .or_insert_with(|| Arc::new(Mutex::new(None)));
    Arc::clone(slot)
}

/// Le résultat de `read`, ou `None` au bout de [`LOADOUT_TIMEOUT_S`] ; l'échec va au journal avec sa
/// cause.
async fn within<T>(
    site: &str,
    champion: &str,
    opponent: Option<&str>,
    read: impl Future<Output = Result<T, ScrapeError>>,
) -> Option<T> {
    let cause = match tokio::time::timeout(Duration::from_secs_f64(LOADOUT_TIMEOUT_S), read).await {
        Ok(Ok(page)) => return Some(page),
        Ok(Err(error)) => error.to_string(),
        Err(_) => format!("pas de réponse en {LOADOUT_TIMEOUT_S} s"),
    };
    report(site, champion, opponent, &cause);
    None
}

/// Écrit au journal pourquoi `site` ne donne pas la build de `champion`.
fn report(site: &str, champion: &str, opponent: Option<&str>, cause: &str) {
    let versus = opponent.map_or(String::new(), |name| format!(" contre {name}"));
    tracing::warn!("[ALERTE] {site}, page de {champion}{versus} : {cause}");
}
