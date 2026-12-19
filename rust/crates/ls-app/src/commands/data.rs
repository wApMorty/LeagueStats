//! Écran Données : l'état, « Actualiser », « Arrêter » et l'ELO du scrape (`/donnees`,
//! `/donnees/actualiser`, `/donnees/elo` du client Python, mêmes refus). Pendant un run, l'événement
//! `scrape` porte la vue entière, au plus une fois par `DATA_EMIT_MS`, à chaque changement d'étape et à
//! la fin.

use std::sync::Arc;
use std::time::Duration;

use ls_db::Db;
use ls_db::repo::settings::{read_tier, set_scrape_tier};
use ls_domain::config::client::{DATA_EMIT_MS, SCRAPE_TIERS};
use ls_domain::view::{DataView, Refusal};
use ls_scrape::rules::Thresholds;
use ls_scrape::source::Source;
use tauri::{AppHandle, Emitter as _, Manager as _, State};

use crate::state::AppState;
use crate::update::{Run, UpdateJob};
use crate::views::data::current_view;

/// Événement de la progression : la vue de l'écran Données.
const SCRAPE: &str = "scrape";

/// Une lecture ou une écriture que la base a refusée : détaillée au journal, résumée à l'écran.
fn failed(what: &str, error: &impl std::fmt::Display) -> Refusal {
    tracing::warn!("[ALERTE] {what} : {error}");
    Refusal::new(format!("{what} : {error}"))
}

/// L'écran Données maintenant.
async fn view_now(state: &AppState) -> Result<DataView, Refusal> {
    current_view(
        &state.shared.db,
        &state.update.snapshot(),
        &state.client_status().kind,
        state.shared.clock.now_ms(),
    )
    .await
    .map_err(|error| failed("Données non lues", &error))
}

/// Lance un run si l'écran le permet : refusé pendant une draft, une partie ou un autre run.
async fn refresh<S: Source + Send + 'static>(
    job: &Arc<UpdateJob>,
    run: Run<S>,
    phase_kind: &str,
) -> Result<(), Refusal> {
    let view = current_view(
        &run.shared.db,
        &job.snapshot(),
        phase_kind,
        run.shared.clock.now_ms(),
    )
    .await
    .map_err(|error| failed("Données non lues", &error))?;
    if let Some(reason) = view.reason {
        return Err(Refusal::new(reason));
    }
    job.start(run).await
}

/// Mémorise l'ELO du prochain scrape : refusé pendant un run, ou s'il n'est pas proposé.
async fn set_tier(db: &Db, job: &UpdateJob, tier: &str) -> Result<(), Refusal> {
    if job.running() {
        return Err(Refusal::new("Mise à jour en cours"));
    }
    if !SCRAPE_TIERS.iter().any(|(known, _)| *known == tier) {
        return Err(Refusal::new(format!("ELO inconnu : {tier}")));
    }
    set_scrape_tier(db, tier)
        .await
        .map_err(|error| failed("ELO non enregistré", &error))
}

/// Émet la vue tant qu'un run tourne : à chaque changement d'étape, sinon toutes les `DATA_EMIT_MS`, et
/// une dernière fois une fois le run fini.
pub(crate) async fn relay<F, Fut>(job: &UpdateJob, view: F, emit: impl Fn(DataView))
where
    F: Fn() -> Fut,
    Fut: Future<Output = Option<DataView>>,
{
    loop {
        // Lu avant la vue : un run fini entre les deux donne un tour de plus, jamais un tour de moins.
        let running = job.running();
        if let Some(view) = view().await {
            emit(view);
        }
        if !running {
            return;
        }
        tokio::select! {
            () = job.changed() => {}
            () = tokio::time::sleep(Duration::from_millis(DATA_EMIT_MS)) => {}
        }
    }
}

/// L'écran Données : l'état du run, le dernier passage, l'ELO du prochain scrape.
#[tauri::command]
pub(crate) async fn data_status(state: State<'_, AppState>) -> Result<DataView, Refusal> {
    view_now(&state).await
}

/// Lance une mise à jour des données ; la progression part dans l'événement `scrape`.
#[tauri::command]
pub(crate) async fn data_refresh(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DataView, Refusal> {
    let tier = read_tier(&state.shared.db)
        .await
        .map_err(|error| failed("ELO non lu", &error))?;
    let run = Run {
        shared: Arc::clone(&state.shared),
        source: Arc::clone(&state.source),
        tier,
        thresholds: Thresholds::default(),
    };
    refresh(&state.update, run, &state.client_status().kind).await?;
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let view = || async { view_now(&state).await.ok() };
        let emit = |view: DataView| {
            if let Err(error) = app.emit(SCRAPE, view) {
                tracing::warn!("[ALERTE] Événement « {SCRAPE} » non émis : {error}");
            }
        };
        relay(&state.update, view, emit).await;
    });
    view_now(&state).await
}

/// Demande l'arrêt de la mise à jour : le run s'arrête à sa prochaine requête et le référentiel reste
/// inchangé.
#[tauri::command]
pub(crate) fn data_stop(state: State<'_, AppState>) -> Result<(), Refusal> {
    if !state.update.running() {
        return Err(Refusal::new("Aucune mise à jour en cours"));
    }
    state.update.stop();
    Ok(())
}

/// Choisit l'ELO du prochain scrape ; rend l'écran à jour.
#[tauri::command]
pub(crate) async fn data_elo(
    state: State<'_, AppState>,
    tier: String,
) -> Result<DataView, Refusal> {
    set_tier(&state.shared.db, &state.update, &tier).await?;
    view_now(&state).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Mutex;

    use ls_db::repo::scrape_runs::list_scrape_runs;
    use ls_db::repo::settings::list_settings;
    use ls_live::{Clock, Shared};

    use super::*;
    use crate::update::fake::{FakeSource, finished, low};

    async fn shared() -> Arc<Shared> {
        Shared::new(Db::open_in_memory().await.unwrap(), None, Clock::manual(0))
    }

    fn run(shared: &Arc<Shared>) -> Run<FakeSource> {
        Run {
            shared: Arc::clone(shared),
            source: Arc::new(FakeSource::default()),
            tier: "master_plus".to_owned(),
            thresholds: low(),
        }
    }

    #[tokio::test]
    async fn actualiser_est_refuse_pendant_une_draft_une_partie_ou_un_run() {
        let shared = shared().await;
        let job = Arc::new(UpdateJob::default());
        for (phase, message) in [
            ("draft", "Sélection des champions en cours"),
            ("game", "Partie en cours"),
        ] {
            let refused = refresh(&job, run(&shared), phase).await.unwrap_err();
            assert_eq!(refused.message, message);
        }
        assert!(list_scrape_runs(&shared.db).await.unwrap().is_empty());

        refresh(&job, run(&shared), "idle").await.unwrap();
        let refused = refresh(&job, run(&shared), "idle").await.unwrap_err();
        assert_eq!(refused.message, "Mise à jour en cours");
        finished(&job).await;
        assert_eq!(list_scrape_runs(&shared.db).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn l_elo_se_choisit_hors_run_parmi_ceux_proposes() {
        let db = Db::open_in_memory().await.unwrap();
        let job = UpdateJob::default();
        let refused = set_tier(&db, &job, "bronze").await.unwrap_err();
        assert_eq!(refused.message, "ELO inconnu : bronze");
        assert_eq!(list_settings(&db).await.unwrap(), None);
        set_tier(&db, &job, "diamond_plus").await.unwrap();
        let tier = list_settings(&db).await.unwrap().unwrap().scrape_tier;
        assert_eq!(tier.as_deref(), Some("diamond_plus"));
    }

    #[tokio::test]
    async fn la_vue_est_emise_jusqu_a_la_fin_du_run_avec_son_issue() {
        let shared = shared().await;
        let job = Arc::new(UpdateJob::default());
        job.start(run(&shared)).await.unwrap();
        let sent = Mutex::new(Vec::new());
        let view = || async {
            let snapshot = job.snapshot();
            current_view(&shared.db, &snapshot, "idle", 0).await.ok()
        };
        relay(&job, view, |view| sent.lock().unwrap().push(view)).await;

        let sent = sent.into_inner().unwrap();
        let last = sent.last().unwrap();
        assert!(!last.running);
        assert_eq!(last.outcome.as_ref().unwrap().kind, "ok");
        assert_eq!(last.step, "Recalcul des scores et des bans");
        // Les volumes sont ceux de la base, relus à la fin du run.
        let row = list_scrape_runs(&shared.db).await.unwrap().remove(0);
        assert_eq!(last.last.status, "OK");
        assert_ne!(last.last.matchups, "0");
        assert!(
            row.matchups > 0
                && last.last.matchups.replace('\u{202f}', "") == row.matchups.to_string()
        );
        assert_eq!(last.lanes.len(), 3);
    }
}
