//! Mise à jour des données lancée depuis l'écran Données (`UpdateJob` de `src/client/donnees.py`) : un
//! run à la fois dans une tâche `tokio` (`ls_scrape::run`, puis les recalculs si le référentiel a été
//! écrit), son état sous verrou, et le drapeau d'arrêt.
//!
//! L'état ([`Progress`]) est une machine pure : événement du scrape ou fin de run en entrée, l'heure
//! passée en paramètre, [`Snapshot`] en sortie. Les tests la jouent sans `tokio`.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use ls_db::repo::reference::list_champions;
use ls_db::repo::scrape_runs::ScrapeRunRow;
use ls_domain::config::client::DONNEES_ETA_MIN_PAGES;
use ls_domain::view::Refusal;
use ls_domain::{ChampionId, Role};
use ls_live::{Command, Shared};
use ls_model::refresh::{RefreshReport, StepStatus, after_scrape};
use ls_scrape::rules::Thresholds;
use ls_scrape::source::Source;
use ls_scrape::{ScrapeError, ScrapeEvent};
use tokio::sync::Notify;

/// Où en est le dernier run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RunState {
    /// Aucun run depuis le lancement de l'application.
    #[default]
    Idle,
    /// Un run tourne.
    Running,
    /// Terminé, statut `ok`.
    Succeeded,
    /// Terminé avec des manques, statut `partial`.
    Partial,
    /// Échoué ou arrêté : le référentiel est inchangé.
    Failed,
}

/// L'étape du run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Step {
    /// Run lancé, pas encore d'événement.
    #[default]
    Idle,
    /// Référentiel des champions (`DDragon`).
    Champions,
    /// Postes de chaque champion.
    Roles,
    /// Pages de build et équipes, puis écriture.
    Scrape,
    /// Scores, K du shrink, ordre de pick, indices, bans.
    Recalc,
}

/// La progression d'un poste.
#[derive(Debug, Clone, Default)]
struct LaneProgress {
    done: usize,
    total: usize,
    failed: usize,
    current: BTreeSet<String>,
}

/// L'état d'un run : machine pure, sans horloge ni verrou.
#[derive(Debug, Default)]
pub struct Progress {
    state: RunState,
    step: Step,
    lanes: [LaneProgress; 5],
    names: HashMap<ChampionId, String>,
    started: Option<f64>,
    plan_at: Option<f64>,
    finished: Option<f64>,
    error: Option<String>,
}

/// Une progression de poste, vue de l'extérieur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaneSnapshot {
    /// Le poste.
    pub lane: Role,
    /// Pages lues.
    pub done: usize,
    /// Pages du plan.
    pub total: usize,
    /// Pages en échec.
    pub failed: usize,
    /// Noms des champions en cours de lecture, triés.
    pub current: Vec<String>,
}

/// L'état d'un run à un instant (`UpdateJob.snapshot` du Python).
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// Où en est le run.
    pub state: RunState,
    /// L'étape.
    pub step: Step,
    /// Les postes du plan, dans l'ordre des postes.
    pub lanes: Vec<LaneSnapshot>,
    /// Durée écoulée, en secondes ; elle s'arrête à la fin du run.
    pub elapsed_s: f64,
    /// Temps restant estimé, en secondes ; `None` tant que [`DONNEES_ETA_MIN_PAGES`] pages ne sont pas
    /// lues (sans les recalculs finaux, ~2 min).
    pub eta_s: Option<f64>,
    /// Motif de l'échec.
    pub error: Option<String>,
}

impl Progress {
    /// Un run démarre à l'instant `now` (secondes) ; `names` : les noms des champions connus.
    pub fn begin(&mut self, names: HashMap<ChampionId, String>, now: f64) {
        *self = Self {
            state: RunState::Running,
            names,
            started: Some(now),
            ..Self::default()
        };
    }

    /// Un événement du scrape. Rend vrai si l'étape a changé.
    pub fn apply(&mut self, event: ScrapeEvent, now: f64) -> bool {
        let before = self.step;
        match event {
            ScrapeEvent::Step(name) => {
                self.step = match name {
                    "ddragon" => Step::Champions,
                    "postes" => Step::Roles,
                    "pages" | "écriture" => Step::Scrape,
                    _ => self.step,
                };
            }
            ScrapeEvent::Plan { lanes, .. } => {
                self.lanes = lanes.map(|total| LaneProgress {
                    total,
                    ..LaneProgress::default()
                });
                self.plan_at = Some(now);
            }
            ScrapeEvent::Start { champion, lane } => {
                let name = self.name(champion);
                self.lane_mut(lane).current.insert(name);
            }
            ScrapeEvent::Page { champion, lane, ok } => {
                let name = self.name(champion);
                let lane = self.lane_mut(lane);
                lane.current.remove(&name);
                lane.done += 1;
                lane.failed += usize::from(!ok);
            }
        }
        self.step != before
    }

    /// Les recalculs commencent.
    pub fn recalc(&mut self) {
        self.step = Step::Recalc;
    }

    /// Le run est fini à l'instant `now`. Sans effet hors d'un run.
    pub fn finish(&mut self, state: RunState, error: Option<String>, now: f64) {
        if self.state == RunState::Running {
            self.state = state;
            self.error = error;
            self.finished = Some(now);
        }
    }

    /// Une copie de l'état à l'instant `now`.
    #[must_use]
    pub fn snapshot(&self, now: f64) -> Snapshot {
        let lanes = Role::ALL
            .into_iter()
            .zip(&self.lanes)
            .filter(|(_, lane)| lane.total > 0)
            .map(|(role, lane)| LaneSnapshot {
                lane: role,
                done: lane.done,
                total: lane.total,
                failed: lane.failed,
                current: lane.current.iter().cloned().collect(),
            })
            .collect();
        let pages: usize = self.lanes.iter().map(|lane| lane.done).sum();
        let total: usize = self.lanes.iter().map(|lane| lane.total).sum();
        #[allow(clippy::cast_precision_loss, reason = "quelques milliers de pages")]
        let eta_s = match self.plan_at {
            Some(plan_at)
                if self.state == RunState::Running
                    && pages > 0
                    && pages >= DONNEES_ETA_MIN_PAGES =>
            {
                Some((total - pages) as f64 * (now - plan_at) / pages as f64)
            }
            _ => None,
        };
        Snapshot {
            state: self.state,
            step: self.step,
            lanes,
            elapsed_s: self
                .started
                .map_or(0.0, |started| self.finished.unwrap_or(now) - started),
            eta_s,
            error: self.error.clone(),
        }
    }

    fn lane_mut(&mut self, lane: Role) -> &mut LaneProgress {
        let index = Role::ALL.iter().position(|r| *r == lane).unwrap_or(0);
        &mut self.lanes[index]
    }

    fn name(&self, champion: ChampionId) -> String {
        self.names
            .get(&champion)
            .cloned()
            .unwrap_or_else(|| format!("Champion {}", champion.0))
    }
}

#[derive(Debug, Default)]
struct Inner {
    progress: Progress,
    /// Drapeau d'arrêt du run en cours ; neuf à chaque run.
    stop: Arc<AtomicBool>,
}

/// Ce qu'un run lit : la base et la collecte, la source, l'ELO et les seuils de complétude.
pub(crate) struct Run<S> {
    pub(crate) shared: Arc<Shared>,
    pub(crate) source: Arc<S>,
    pub(crate) tier: String,
    pub(crate) thresholds: Thresholds,
}

/// Une mise à jour à la fois ; état lu par l'écran Données.
#[derive(Debug)]
pub struct UpdateJob {
    inner: Mutex<Inner>,
    origin: Instant,
    /// Réveille l'émetteur de l'événement `scrape` : changement d'étape, fin de run.
    changed: Notify,
}

impl Default for UpdateJob {
    fn default() -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            origin: Instant::now(),
            changed: Notify::new(),
        }
    }
}

/// Issue d'un run : l'état final et le motif d'un échec.
fn outcome(done: Result<ScrapeRunRow, ScrapeError>) -> (RunState, Option<String>) {
    match done {
        Ok(row) => match row.status.as_str() {
            "ok" => (RunState::Succeeded, None),
            "partial" => (RunState::Partial, None),
            // Complétude bloquante : pas d'erreur, le premier message bloquant dit pourquoi.
            _ => {
                let first = || {
                    let warnings: Vec<String> = serde_json::from_str(&row.warnings).ok()?;
                    warnings.into_iter().next()
                };
                (RunState::Failed, row.error.clone().or_else(first))
            }
        },
        Err(error) => (RunState::Failed, Some(error.to_string())),
    }
}

/// Les étapes de recalcul en échec, au journal.
fn log_failures(report: &RefreshReport) {
    let steps = [
        ("champion_scores", &report.scores),
        ("shrink K", &report.shrink_k),
        ("pick_order", &report.pick_order),
        ("lane_indices", &report.lane_indices),
        ("pool_bans", &report.pool_bans),
    ];
    for (name, step) in steps {
        if let StepStatus::Failed(error) = &step.status {
            tracing::warn!("[ALERTE] {name} non recalculé : {error}");
        }
    }
}

impl UpdateJob {
    /// Instant de référence des durées : secondes depuis la création du job (horloge monotone).
    fn now(&self) -> f64 {
        self.origin.elapsed().as_secs_f64()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Un run tourne.
    pub fn running(&self) -> bool {
        self.lock().progress.state == RunState::Running
    }

    /// Copie de l'état du run.
    pub fn snapshot(&self) -> Snapshot {
        self.lock().progress.snapshot(self.now())
    }

    /// Pose le drapeau d'arrêt du run en cours, sans l'attendre : le scrape s'arrête à sa prochaine
    /// requête et laisse le référentiel intact.
    pub fn stop(&self) {
        self.lock().stop.store(true, Ordering::Relaxed);
    }

    /// Attend le prochain changement d'étape ou la fin du run.
    pub async fn changed(&self) {
        self.changed.notified().await;
    }

    fn on_event(&self, event: ScrapeEvent) {
        let moved = self.lock().progress.apply(event, self.now());
        if moved {
            self.changed.notify_one();
        }
    }

    fn finish(&self, state: RunState, error: Option<String>) {
        let now = self.now();
        self.lock().progress.finish(state, error, now);
        self.changed.notify_one();
    }

    /// Lance un run dans une tâche `tokio` : `ls_scrape::run`, puis, si le référentiel a été écrit
    /// (`ok` ou `partial`), les recalculs et un ordre `Reload` à la boucle de draft.
    ///
    /// # Errors
    ///
    /// [`Refusal`] si un run tourne déjà.
    pub(crate) async fn start<S>(self: &Arc<Self>, run: Run<S>) -> Result<(), Refusal>
    where
        S: Source + Send + 'static,
    {
        let names = match list_champions(&run.shared.db).await {
            Ok(rows) => rows
                .into_iter()
                .filter_map(|row| Some((ChampionId(u32::try_from(row.id).ok()?), row.name)))
                .collect(),
            Err(error) => {
                tracing::warn!("[ALERTE] Noms des champions non lus : {error}");
                HashMap::new()
            }
        };
        let stop = {
            let mut inner = self.lock();
            if inner.progress.state == RunState::Running {
                return Err(Refusal::new("Mise à jour déjà en cours"));
            }
            inner.stop = Arc::new(AtomicBool::new(false));
            inner.progress.begin(names, self.now());
            Arc::clone(&inner.stop)
        };
        self.changed.notify_one();
        let job = Arc::clone(self);
        let runtime = tokio::runtime::Handle::current();
        // `ls_scrape::run` n'est pas démontrablement `Send` (le compilateur ne sait pas le prouver pour
        // tous ses emprunts) : il tourne dans un fil du pool bloquant, sous `block_on`. Une seconde
        // tâche attend ce fil : un `panic` laisse l'état `failed`, jamais `running`.
        tokio::spawn(async move {
            let task = tokio::task::spawn_blocking({
                let job = Arc::clone(&job);
                move || runtime.block_on(work(job, run, stop))
            });
            if let Err(error) = task.await {
                tracing::error!("[ERREUR] Mise à jour interrompue : {error}");
                job.finish(
                    RunState::Failed,
                    Some(format!("tâche interrompue ({error})")),
                );
            }
        });
        Ok(())
    }
}

/// Corps de la tâche : le scrape, les recalculs s'il a écrit, puis l'état final.
async fn work<S: Source>(job: Arc<UpdateJob>, run: Run<S>, stop: Arc<AtomicBool>) {
    let progress = |event: ScrapeEvent| job.on_event(event);
    let done = ls_scrape::run(
        &run.shared.db,
        &*run.source,
        &run.tier,
        &run.thresholds,
        &progress,
        &stop,
    )
    .await;
    let (state, error) = outcome(done);
    if matches!(state, RunState::Succeeded | RunState::Partial) {
        job.lock().progress.recalc();
        job.changed.notify_one();
        log_failures(&after_scrape(&run.shared.db, run.shared.crawl.as_ref()).await);
        // Une draft ouverte pendant le scrape relit le référentiel neuf.
        run.shared.command(Command::Reload);
    }
    job.finish(state, error);
}

/// Fausse source des tests : les fixtures de `ls-scrape`, un arrêt ou un blocage au besoin.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod fake {
    use std::path::PathBuf;
    use std::sync::atomic::AtomicUsize;

    use super::*;

    fn fixture(name: &str) -> String {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../ls-scrape/tests/fixtures")
            .join(name);
        std::fs::read_to_string(path).unwrap()
    }

    /// Les trois champions de la fixture, chacun avec ses postes ; seuils abaissés en conséquence.
    pub(crate) fn low() -> Thresholds {
        Thresholds {
            min_total_matchups: 1,
            min_total_synergies: 1,
            min_matchups_per_champion: 1,
            min_synergies_per_champion: 1,
            ..Thresholds::default()
        }
    }

    /// Source des fixtures de `ls-scrape`.
    #[derive(Default)]
    pub(crate) struct FakeSource {
        /// Le job à arrêter après `stop_after` requêtes.
        pub(crate) stops: Option<(Arc<UpdateJob>, usize)>,
        /// La première requête attend ce signal.
        pub(crate) gate: Option<Arc<Notify>>,
        /// La première requête panique.
        pub(crate) panics: bool,
        pub(crate) requests: AtomicUsize,
    }

    impl FakeSource {
        async fn count(&self) {
            if let Some(gate) = &self.gate {
                gate.notified().await;
            }
            assert!(!self.panics, "source en panne");
            let seen = self.requests.fetch_add(1, Ordering::SeqCst) + 1;
            if let Some((job, after)) = &self.stops
                && seen >= *after
            {
                job.stop();
            }
        }
    }

    /// Page de la fixture dont `header.lane` annonce `role`, comme `Lolalytics` pour `lane=<role>`.
    fn page_with_lane(html: &str, role: Role) -> String {
        let open = r#"<script type="qwik/json">"#;
        let start = html.find(open).unwrap() + open.len();
        let end = start + html[start..].find("</script>").unwrap();
        let mut state: serde_json::Value = serde_json::from_str(&html[start..end]).unwrap();
        let objs = state["objs"].as_array_mut().unwrap();
        let index = |v: &serde_json::Value| usize::from_str_radix(v.as_str().unwrap(), 36).unwrap();
        let page = objs
            .iter()
            .position(|o| o.get("enemy").is_some() && o.get("enemy_h").is_some())
            .unwrap();
        let header = index(&objs[page]["header"]);
        let lane = index(&objs[header]["lane"]);
        objs[lane] = serde_json::Value::from(role.as_str());
        format!(
            "{}{}{}",
            &html[..start],
            serde_json::to_string(&state).unwrap(),
            &html[end..]
        )
    }

    impl Source for FakeSource {
        async fn ddragon(&self) -> Result<String, ScrapeError> {
            self.count().await;
            Ok(fixture("ddragon_champion.json"))
        }

        async fn build_page(
            &self,
            _slug: &str,
            lane: Option<Role>,
            _tier: &str,
        ) -> Result<String, ScrapeError> {
            self.count().await;
            let page = fixture("malphite_top.html");
            Ok(lane.map_or(page.clone(), |role| page_with_lane(&page, role)))
        }

        async fn team(&self, _slug: &str, _lane: Role, _tier: &str) -> Result<String, ScrapeError> {
            self.count().await;
            Ok(fixture("malphite_top_team.json"))
        }
    }

    /// Attend la fin du run.
    pub(crate) async fn finished(job: &UpdateJob) {
        let wait = async {
            while job.running() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_mins(1), wait)
            .await
            .unwrap();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_db::Db;
    use ls_db::repo::reference::{list_champion_scores, list_matchups};
    use ls_db::repo::scrape_runs::list_scrape_runs;
    use ls_live::Clock;

    use super::fake::{FakeSource, finished, low};
    use super::*;

    const NAMES: [(u32, &str); 2] = [(1, "Ahri"), (2, "Aatrox")];

    fn names() -> HashMap<ChampionId, String> {
        NAMES
            .iter()
            .map(|(id, name)| (ChampionId(*id), (*name).to_owned()))
            .collect()
    }

    fn lanes_of(snapshot: &Snapshot) -> Vec<(Role, usize, usize, usize, Vec<&str>)> {
        snapshot
            .lanes
            .iter()
            .map(|l| {
                let current = l.current.iter().map(String::as_str).collect();
                (l.lane, l.done, l.total, l.failed, current)
            })
            .collect()
    }

    #[test]
    fn les_evenements_du_scrape_donnent_l_etape_et_les_postes() {
        let mut progress = Progress::default();
        assert_eq!(progress.snapshot(0.0).state, RunState::Idle);
        progress.begin(names(), 100.0);
        let step = |progress: &mut Progress, name| progress.apply(ScrapeEvent::Step(name), 100.0);
        assert!(step(&mut progress, "ddragon"));
        assert_eq!(progress.snapshot(100.0).step, Step::Champions);
        assert!(step(&mut progress, "postes"));
        assert!(step(&mut progress, "pages"));
        assert!(!step(&mut progress, "écriture"), "toujours « Scrape »");
        assert!(!step(&mut progress, "inconnue"));
        assert_eq!(progress.snapshot(100.0).step, Step::Scrape);

        progress.apply(
            ScrapeEvent::Plan {
                pages: 5,
                lanes: [3, 0, 2, 0, 0],
            },
            110.0,
        );
        let (ahri, aatrox) = (ChampionId(1), ChampionId(2));
        for champion in [ahri, aatrox] {
            let event = ScrapeEvent::Start {
                champion,
                lane: Role::Top,
            };
            progress.apply(event, 111.0);
        }
        let snapshot = progress.snapshot(112.0);
        // Les postes sans page n'ont pas de barre ; les noms en cours sont triés.
        assert_eq!(
            lanes_of(&snapshot),
            [
                (Role::Top, 0, 3, 0, vec!["Aatrox", "Ahri"]),
                (Role::Middle, 0, 2, 0, vec![]),
            ]
        );
        let event = ScrapeEvent::Page {
            champion: ahri,
            lane: Role::Top,
            ok: false,
        };
        progress.apply(event, 113.0);
        let snapshot = progress.snapshot(114.0);
        assert_eq!(lanes_of(&snapshot)[0], (Role::Top, 1, 3, 1, vec!["Aatrox"]));
        assert_eq!(snapshot.eta_s, None, "moins de cinq pages lues");
        assert!((snapshot.elapsed_s - 14.0).abs() < 1e-9);
    }

    #[test]
    fn le_temps_restant_attend_cinq_pages_et_la_duree_s_arrete_a_la_fin() {
        let mut progress = Progress::default();
        progress.begin(HashMap::new(), 0.0);
        progress.apply(
            ScrapeEvent::Plan {
                pages: 10,
                lanes: [10, 0, 0, 0, 0],
            },
            10.0,
        );
        let page = |progress: &mut Progress, id| {
            let event = ScrapeEvent::Page {
                champion: ChampionId(id),
                lane: Role::Top,
                ok: true,
            };
            progress.apply(event, 0.0);
        };
        for id in 0..4 {
            page(&mut progress, id);
        }
        assert_eq!(progress.snapshot(30.0).eta_s, None);
        page(&mut progress, 4);
        // 5 pages en 20 s : 5 restantes, 20 s.
        assert!((progress.snapshot(30.0).eta_s.unwrap() - 20.0).abs() < 1e-9);
        // Un champion sans nom connu garde un nom lisible.
        let event = ScrapeEvent::Start {
            champion: ChampionId(7),
            lane: Role::Top,
        };
        progress.apply(event, 0.0);
        assert_eq!(progress.snapshot(30.0).lanes[0].current, ["Champion 7"]);

        progress.finish(RunState::Failed, Some("arrêt demandé".to_owned()), 40.0);
        let snapshot = progress.snapshot(500.0);
        assert_eq!(snapshot.eta_s, None);
        assert!((snapshot.elapsed_s - 40.0).abs() < 1e-9);
        assert_eq!(snapshot.error.as_deref(), Some("arrêt demandé"));
        // Une seconde fin, hors run, ne change rien.
        progress.finish(RunState::Succeeded, None, 60.0);
        assert_eq!(progress.snapshot(500.0).state, RunState::Failed);
        // Un nouveau run repart de zéro.
        progress.begin(names(), 70.0);
        let snapshot = progress.snapshot(70.0);
        assert_eq!(
            (snapshot.state, snapshot.step),
            (RunState::Running, Step::Idle)
        );
        assert!(snapshot.lanes.is_empty() && snapshot.error.is_none());
    }

    async fn shared() -> Arc<Shared> {
        Shared::new(Db::open_in_memory().await.unwrap(), None, Clock::manual(0))
    }

    fn run(shared: &Arc<Shared>, source: FakeSource, thresholds: Thresholds) -> Run<FakeSource> {
        Run {
            shared: Arc::clone(shared),
            source: Arc::new(source),
            tier: "master_plus".to_owned(),
            thresholds,
        }
    }

    #[tokio::test]
    async fn un_run_complet_ecrit_le_referentiel_et_recalcule_les_scores() {
        let shared = shared().await;
        let job = Arc::new(UpdateJob::default());
        job.start(run(&shared, FakeSource::default(), low()))
            .await
            .unwrap();
        finished(&job).await;

        let snapshot = job.snapshot();
        assert_eq!(
            (snapshot.state, snapshot.step),
            (RunState::Succeeded, Step::Recalc)
        );
        // Malphite : top, jungle et middle ; 3 champions, tous lus.
        assert_eq!(snapshot.lanes.len(), 3);
        assert!(
            snapshot
                .lanes
                .iter()
                .all(|l| l.done == l.total && l.total == 3)
        );
        let runs = list_scrape_runs(&shared.db).await.unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].status, "ok");
        assert!(!list_matchups(&shared.db).await.unwrap().is_empty());
        assert!(!list_champion_scores(&shared.db).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn un_arret_laisse_le_referentiel_identique_et_dit_pourquoi() {
        let shared = shared().await;
        let job = Arc::new(UpdateJob::default());
        job.start(run(&shared, FakeSource::default(), low()))
            .await
            .unwrap();
        finished(&job).await;
        let before = list_matchups(&shared.db).await.unwrap();

        let source = FakeSource {
            stops: Some((Arc::clone(&job), 2)),
            ..FakeSource::default()
        };
        job.start(run(&shared, source, low())).await.unwrap();
        finished(&job).await;

        let snapshot = job.snapshot();
        assert_eq!(snapshot.state, RunState::Failed);
        assert_eq!(snapshot.error.as_deref(), Some("arrêt demandé"));
        assert_eq!(list_matchups(&shared.db).await.unwrap(), before);
        let runs = list_scrape_runs(&shared.db).await.unwrap();
        assert_eq!(runs.last().unwrap().status, "failed");
    }

    #[tokio::test]
    async fn un_second_lancement_est_refuse_tant_que_le_run_tourne() {
        let shared = shared().await;
        let job = Arc::new(UpdateJob::default());
        let gate = Arc::new(Notify::new());
        let blocked = FakeSource {
            gate: Some(Arc::clone(&gate)),
            ..FakeSource::default()
        };
        job.start(run(&shared, blocked, low())).await.unwrap();
        assert!(job.running());
        let refused = job
            .start(run(&shared, FakeSource::default(), low()))
            .await
            .unwrap_err();
        assert_eq!(refused.message, "Mise à jour déjà en cours");
        // Chaque requête réveille la suivante : le run se déroule, sans second lancement.
        let release = async {
            while job.running() {
                gate.notify_one();
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_mins(1), release)
            .await
            .unwrap();
        assert_eq!(list_scrape_runs(&shared.db).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn une_completude_bloquante_est_un_echec_sans_recalcul_avec_son_motif() {
        let shared = shared().await;
        let job = Arc::new(UpdateJob::default());
        // Seuils réels : 20 000 matchups au moins, la fixture en donne quelques dizaines.
        job.start(run(&shared, FakeSource::default(), Thresholds::default()))
            .await
            .unwrap();
        finished(&job).await;
        let snapshot = job.snapshot();
        assert_eq!(
            (snapshot.state, snapshot.step),
            (RunState::Failed, Step::Scrape)
        );
        assert!(snapshot.error.is_some_and(|e| e.contains("matchups total")));
        assert!(list_champion_scores(&shared.db).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn la_panique_d_une_source_laisse_l_etat_failed_jamais_running() {
        let shared = shared().await;
        let job = Arc::new(UpdateJob::default());
        let source = FakeSource {
            panics: true,
            ..FakeSource::default()
        };
        job.start(run(&shared, source, low())).await.unwrap();
        finished(&job).await;
        let snapshot = job.snapshot();
        assert_eq!(snapshot.state, RunState::Failed);
        assert!(
            snapshot
                .error
                .is_some_and(|e| e.starts_with("tâche interrompue"))
        );
    }
}
