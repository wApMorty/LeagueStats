//! Orchestrateur `run` (SPEC-63 §4.8) : source de test sur les fixtures, base en mémoire.
//!
//! La source sert la page et les équipes de Malphite pour tout slug ; la clé d'un matchup est
//! l'id `DDragon` du champion scrapé, donc les 3 champions de la fixture ont chacun leurs lignes.

#![allow(clippy::unwrap_used)]

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ls_db::Db;
use ls_db::repo::reference::{
    ChampionRow, ChampionScoreRow, MatchupRow, insert_champion_scores, insert_champions,
    insert_matchups, list_champion_scores, list_champions, list_matchups, list_synergies,
};
use ls_db::repo::scrape_archives::list_archives;
use ls_db::repo::scrape_runs::list_scrape_runs;
use ls_domain::Role;
use ls_scrape::rules::Thresholds;
use ls_scrape::source::Source;
use ls_scrape::{ScrapeError, ScrapeEvent, run};

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name);
    std::fs::read_to_string(&path).unwrap()
}

/// Source de test : fixtures, échecs injectés par (slug, poste), arrêt posé après `stop_after`
/// requêtes.
struct FakeSource {
    ddragon: String,
    page: String,
    team: String,
    failures: HashSet<(String, Option<Role>)>,
    /// Couples servis avec la page `top` d'origine, quel que soit le poste demandé.
    wrong_lane: HashSet<(String, Role)>,
    requests: AtomicUsize,
    stop_after: Option<usize>,
    stop: Arc<AtomicBool>,
}

impl FakeSource {
    fn new(stop: Arc<AtomicBool>) -> Self {
        Self {
            ddragon: fixture("ddragon_champion.json"),
            page: fixture("malphite_top.html"),
            team: fixture("malphite_top_team.json"),
            failures: HashSet::new(),
            wrong_lane: HashSet::new(),
            requests: AtomicUsize::new(0),
            stop_after: None,
            stop,
        }
    }

    fn count(&self) {
        let n = self.requests.fetch_add(1, Ordering::SeqCst) + 1;
        if self.stop_after.is_some_and(|after| n >= after) {
            self.stop.store(true, Ordering::SeqCst);
        }
    }

    fn reply(&self, slug: &str, lane: Option<Role>, body: &str) -> Result<String, ScrapeError> {
        self.count();
        if self.failures.contains(&(slug.to_owned(), lane)) {
            return Err(ScrapeError::Status {
                url: format!("fake://{slug}"),
                status: 500,
            });
        }
        Ok(body.to_owned())
    }
}

impl Source for FakeSource {
    async fn ddragon(&self) -> Result<String, ScrapeError> {
        self.count();
        Ok(self.ddragon.clone())
    }

    async fn build_page(
        &self,
        slug: &str,
        lane: Option<Role>,
        _tier: &str,
    ) -> Result<String, ScrapeError> {
        match lane {
            Some(role) if !self.wrong_lane.contains(&(slug.to_owned(), role)) => {
                self.reply(slug, lane, &page_with_lane(&self.page, role))
            }
            _ => self.reply(slug, lane, &self.page),
        }
    }

    async fn team(&self, slug: &str, _lane: Role, _tier: &str) -> Result<String, ScrapeError> {
        self.reply(slug, None, &self.team)
    }
}

/// Page de la fixture dont `header.lane` annonce `role`, comme Lolalytics pour `lane=<role>`.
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

/// Seuils abaissés : la fixture n'a que 3 champions.
fn low() -> Thresholds {
    Thresholds {
        min_total_matchups: 1,
        min_total_synergies: 1,
        min_matchups_per_champion: 1,
        min_synergies_per_champion: 1,
        ..Thresholds::default()
    }
}

fn quiet(_: ScrapeEvent) {}

/// Base en mémoire avec un champion « fantôme » (absent de `DDragon`), un matchup et des scores.
async fn base_existante() -> Db {
    let db = Db::open_in_memory().await.unwrap();
    let mut tx = db.begin().await.unwrap();
    let champions = [
        ChampionRow {
            id: 54,
            slug: "Malphite".into(),
            name: "Malphite".into(),
            title: None,
        },
        ChampionRow {
            id: 999,
            slug: "Fantome".into(),
            name: "Fantome".into(),
            title: None,
        },
    ];
    insert_champions(&mut tx, &champions).await.unwrap();
    insert_matchups(
        &mut tx,
        &[MatchupRow {
            champion_id: 999,
            enemy_id: 54,
            role: "top".into(),
            winrate: 50.0,
            delta1: 0.0,
            delta2: 0.0,
            pickrate: 1.0,
            games: 100,
        }],
    )
    .await
    .unwrap();
    let score = |champion_id| ChampionScoreRow {
        champion_id,
        scope: "all".into(),
        avg_delta2: Some(1.0),
        variance: None,
        coverage: None,
        peak_impact: None,
        volatility: None,
        target_ratio: None,
    };
    insert_champion_scores(&mut tx, &[score(54), score(999)])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    db
}

#[tokio::test]
async fn run_complet_ecrit_le_referentiel_et_un_run_ok() {
    let db = Db::open_in_memory().await.unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let source = FakeSource::new(Arc::clone(&stop));
    let pages = AtomicUsize::new(0);
    let progress = |event: ScrapeEvent| {
        if let ScrapeEvent::Plan { pages: n, .. } = event {
            pages.store(n, Ordering::SeqCst);
        }
    };

    let row = run(&db, &source, "master_plus", &low(), &progress, &stop)
        .await
        .unwrap();

    assert_eq!(row.status, "ok", "{row:?}");
    assert_eq!(row.pages_failed, 0);
    // Malphite : top, middle et jungle au-dessus de 5 % ; 3 champions.
    assert_eq!(pages.load(Ordering::SeqCst), 9);
    // 3 découvertes + 9 pages de build + 9 équipes.
    assert_eq!(row.pages_ok, 21);
    let ids: Vec<i64> = list_champions(&db)
        .await
        .unwrap()
        .iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(ids, vec![54, 62, 126]);
    let matchups = list_matchups(&db).await.unwrap();
    let synergies = list_synergies(&db).await.unwrap();
    assert_eq!(row.matchups, i64::try_from(matchups.len()).unwrap());
    assert_eq!(row.synergies, i64::try_from(synergies.len()).unwrap());
    assert!(!matchups.is_empty() && !synergies.is_empty());
    let runs = list_scrape_runs(&db).await.unwrap();
    assert_eq!(runs, vec![row]);
}

#[tokio::test]
async fn une_page_en_echec_donne_partial_et_ecrit_le_reste() {
    let db = Db::open_in_memory().await.unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let mut source = FakeSource::new(Arc::clone(&stop));
    source
        .failures
        .insert(("jayce".to_owned(), Some(Role::Middle)));

    let row = run(&db, &source, "master_plus", &low(), &quiet, &stop)
        .await
        .unwrap();

    assert_eq!(row.status, "partial", "{row:?}");
    assert_eq!(row.pages_failed, 1);
    let matchups = list_matchups(&db).await.unwrap();
    assert!(
        !matchups
            .iter()
            .any(|m| m.champion_id == 126 && m.role == "middle")
    );
    assert!(
        matchups
            .iter()
            .any(|m| m.champion_id == 126 && m.role == "top")
    );
    let lanes: serde_json::Value = serde_json::from_str(&row.lanes).unwrap();
    assert_eq!(lanes["middle"]["failed"], 1);
    assert_eq!(lanes["middle"]["total"], 3);
    assert_eq!(lanes["top"]["failed"], 0);
}

#[tokio::test]
async fn completude_bloquante_laisse_le_referentiel_intact() {
    let db = base_existante().await;
    let stop = Arc::new(AtomicBool::new(false));
    let source = FakeSource::new(Arc::clone(&stop));
    let avant = list_matchups(&db).await.unwrap();

    // Seuils réels : 20 000 matchups au moins, la fixture en donne quelques dizaines.
    let row = run(
        &db,
        &source,
        "master_plus",
        &Thresholds::default(),
        &quiet,
        &stop,
    )
    .await
    .unwrap();

    assert_eq!(row.status, "failed");
    assert_eq!((row.matchups, row.synergies), (0, 0));
    assert!(row.warnings.contains("matchups total"), "{}", row.warnings);
    assert_eq!(list_matchups(&db).await.unwrap(), avant);
    assert_eq!(list_champions(&db).await.unwrap().len(), 2);
    assert_eq!(list_scrape_runs(&db).await.unwrap(), vec![row]);
    assert!(list_archives(&db).await.unwrap().is_empty());
}

#[tokio::test]
async fn arret_avant_la_deuxieme_requete_n_ecrit_rien() {
    let db = base_existante().await;
    let stop = Arc::new(AtomicBool::new(false));
    let mut source = FakeSource::new(Arc::clone(&stop));
    source.stop_after = Some(1);
    let avant = list_matchups(&db).await.unwrap();

    let err = run(&db, &source, "master_plus", &low(), &quiet, &stop)
        .await
        .unwrap_err();

    assert!(matches!(err, ScrapeError::Stopped), "{err:?}");
    assert_eq!(source.requests.load(Ordering::SeqCst), 1);
    assert_eq!(list_matchups(&db).await.unwrap(), avant);
    assert!(list_archives(&db).await.unwrap().is_empty());
    let runs = list_scrape_runs(&db).await.unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, "failed");
    assert_eq!(runs[0].error.as_deref(), Some("arrêt demandé"));
}

#[tokio::test]
async fn wukong_est_enregistre_comme_adversaire() {
    let db = Db::open_in_memory().await.unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let source = FakeSource::new(Arc::clone(&stop));

    run(&db, &source, "master_plus", &low(), &quiet, &stop)
        .await
        .unwrap();

    let matchups = list_matchups(&db).await.unwrap();
    assert!(matchups.iter().any(|m| m.enemy_id == 62), "Wukong absent");
}

#[tokio::test]
async fn champion_absent_de_ddragon_supprime_scores_des_autres_intacts() {
    let db = base_existante().await;
    let stop = Arc::new(AtomicBool::new(false));
    let source = FakeSource::new(Arc::clone(&stop));

    let row = run(&db, &source, "master_plus", &low(), &quiet, &stop)
        .await
        .unwrap();

    assert_eq!(row.status, "ok", "{row:?}");
    let ids: Vec<i64> = list_champions(&db)
        .await
        .unwrap()
        .iter()
        .map(|c| c.id)
        .collect();
    assert!(!ids.contains(&999));
    let matchups = list_matchups(&db).await.unwrap();
    assert!(
        !matchups
            .iter()
            .any(|m| m.champion_id == 999 || m.enemy_id == 999)
    );
    let scores = list_champion_scores(&db).await.unwrap();
    assert_eq!(scores.len(), 1);
    assert_eq!(scores[0].champion_id, 54);
}

#[tokio::test]
async fn page_d_un_autre_poste_comptee_en_echec() {
    // Lolalytics renvoie la page `top` pour une demande `lane=middle` : ses duels sont ceux du
    // top, les ranger sous `middle` fausserait le référentiel sans erreur.
    let db = Db::open_in_memory().await.unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let mut source = FakeSource::new(Arc::clone(&stop));
    source.wrong_lane.insert(("jayce".to_owned(), Role::Middle));

    let row = run(&db, &source, "master_plus", &low(), &quiet, &stop)
        .await
        .unwrap();

    assert_eq!(row.status, "partial", "{row:?}");
    assert_eq!(row.pages_failed, 1);
    let matchups = list_matchups(&db).await.unwrap();
    assert!(
        !matchups
            .iter()
            .any(|m| m.champion_id == 126 && m.role == "middle")
    );
}

/// Cinq scrapes : le référentiel importé (archive 0) puis quatre remplacés, dont trois gardés.
#[tokio::test]
async fn chaque_scrape_archive_le_referentiel_remplace_et_garde_les_trois_derniers() {
    let db = base_existante().await;
    let importe = list_matchups(&db).await.unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let source = FakeSource::new(Arc::clone(&stop));
    let mut ends = Vec::new();
    for pass in 0..5 {
        let row = run(&db, &source, "master_plus", &low(), &quiet, &stop)
            .await
            .unwrap();
        ends.push(row.finished_ms);
        if pass == 0 {
            let archives = list_archives(&db).await.unwrap();
            assert_eq!(archives.len(), 1);
            assert_eq!(archives[0].scraped_ms, 0);
            assert_eq!(archives[0].content.matchups, importe);
        }
    }

    let archives = list_archives(&db).await.unwrap();

    let kept: Vec<i64> = archives.iter().map(|a| a.scraped_ms).collect();
    assert_eq!(kept, [ends[3], ends[2], ends[1]]);
    assert_eq!(
        archives[0].content.synergies,
        list_synergies(&db).await.unwrap()
    );
    assert!(!archives[0].content.roles.is_empty());
}

#[tokio::test]
async fn la_progression_donne_les_pages_par_poste_et_le_debut_de_chacune() {
    let db = Db::open_in_memory().await.unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let source = FakeSource::new(Arc::clone(&stop));
    let events = std::sync::Mutex::new(Vec::new());
    let progress = |event: ScrapeEvent| events.lock().unwrap().push(event);

    run(&db, &source, "master_plus", &low(), &progress, &stop)
        .await
        .unwrap();

    let events = events.into_inner().unwrap();
    // 3 champions, joués top, jungle et middle.
    assert!(events.contains(&ScrapeEvent::Plan {
        pages: 9,
        lanes: [3, 3, 3, 0, 0],
    }));
    let pages: Vec<_> = events
        .iter()
        .enumerate()
        .filter_map(|(at, event)| match event {
            ScrapeEvent::Page { champion, lane, .. } => Some((at, *champion, *lane)),
            _ => None,
        })
        .collect();
    assert_eq!(pages.len(), 9);
    for (at, champion, lane) in pages {
        assert!(events[..at].contains(&ScrapeEvent::Start { champion, lane }));
    }
}
