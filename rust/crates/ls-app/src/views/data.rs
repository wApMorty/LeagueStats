//! Écran Données (`donnees_view` de `src/client/donnees.py`) : l'état du run, le bouton de lancement, le
//! dernier passage. Les écritures (lancer, arrêter, choisir l'ELO) sont dans `commands::data`.
//!
//! Le Python tient le dernier passage dans `db_meta` ; ici il vient de `scrape_runs` (date et statut du
//! dernier run `ok` ou `partial`, postes de ce run) et du décompte des matchups et synergies en base.
//! Sans run réussi : « Jamais », statut « Inconnu ».

use ls_db::repo::reference::count_matchups_synergies;
use ls_db::repo::scrape_runs::list_scrape_runs;
use ls_db::repo::settings::list_settings;
use ls_db::{Db, DbError};
use ls_domain::Role;
use ls_domain::config::DEFAULT_SCRAPE_TIER;
use ls_domain::config::client::{ROLE_LABELS, SCRAPE_TIERS};
use ls_domain::view::{DataLane, DataLast, DataLastLane, DataOutcome, DataView};
use serde_json::Value;

use super::text::{ago, date_fr, plural};
use crate::update::{RunState, Snapshot, Step};

/// Ce que le dernier passage affiche, tel que lu en base.
#[derive(Debug, Clone, PartialEq)]
pub struct Last {
    /// Fin du dernier run `ok` ou `partial`, en secondes depuis l'époque Unix ; `None` si aucun.
    pub finished_s: Option<i64>,
    /// Statut de ce run (`ok`, `partial`).
    pub status: Option<String>,
    /// Matchups en base.
    pub matchups: i64,
    /// Synergies en base.
    pub synergies: i64,
    /// Les postes de ce run : `{poste: {success, failed, total, duration_s}}` (`last_scrape_lanes`).
    pub lanes: Value,
}

/// Le texte de l'étape (`STEP_LABELS`, plus le détail de la préparation).
fn step_label(step: Step) -> &'static str {
    match step {
        Step::Idle => "En attente",
        Step::Champions => "Préparation : champions",
        Step::Roles => "Préparation : postes",
        Step::Scrape => "Scrape",
        Step::Recalc => "Recalcul des scores et des bans",
    }
}

/// Raison qui grise une action pendant une draft ou une partie (`phase_reason`).
fn phase_reason(phase_kind: &str) -> Option<&'static str> {
    match phase_kind {
        "draft" => Some("Sélection des champions en cours"),
        "game" => Some("Partie en cours"),
        _ => None,
    }
}

/// « Mid » pour `middle` ; un poste inconnu reste tel quel, `default` devient « Lane par défaut ».
fn lane_label(label: &str) -> &str {
    ROLE_LABELS
        .iter()
        .find(|(known, _)| *known == label)
        .map_or(
            if label == "default" {
                "Lane par défaut"
            } else {
                label
            },
            |(_, text)| text,
        )
}

/// Durée en minutes arrondies (au pair, comme `round`), au moins 1.
#[allow(
    clippy::cast_possible_truncation,
    reason = "des minutes : bien en dessous de i64"
)]
fn minutes(seconds: f64) -> i64 {
    ((seconds / 60.0).round_ties_even() as i64).max(1)
}

/// Entier à la française : espace fine insécable entre les milliers (« 19 265 », `thousands`).
fn thousands(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push('\u{202f}');
        }
        grouped.push(digit);
    }
    if value < 0 {
        grouped.insert(0, '-');
    }
    grouped
}

/// Issue du dernier run de la session (`_outcome`) ; `None` tant qu'aucun run ne s'est terminé.
fn outcome(snapshot: &Snapshot) -> Option<DataOutcome> {
    let (kind, text) = match snapshot.state {
        RunState::Succeeded => ("ok", "Mise à jour terminée".to_owned()),
        RunState::Partial => (
            "partial",
            "Terminée avec des manques (voir le rapport)".to_owned(),
        ),
        RunState::Failed => (
            "failed",
            format!(
                "Échec : {}",
                snapshot.error.as_deref().unwrap_or("raison inconnue")
            ),
        ),
        RunState::Idle | RunState::Running => return None,
    };
    Some(DataOutcome {
        kind: kind.to_owned(),
        text,
    })
}

/// Bloc « Dernier passage » (`_last`).
fn last_block(last: &Last, now_s: i64) -> DataLast {
    let when = last.finished_s.map_or_else(
        || "Jamais".to_owned(),
        |at| format!("{} ({})", date_fr(at), ago(at, now_s)),
    );
    let status = match last.status.as_deref() {
        Some("ok") => "OK",
        Some("partial") => "Partiel",
        Some("failed") => "Échec",
        _ => "Inconnu",
    };
    let count = |row: &Value, key: &str| row.get(key).and_then(Value::as_u64).unwrap_or(0);
    let lanes = Role::ALL
        .into_iter()
        .filter_map(|role| {
            let row = last
                .lanes
                .get(role.as_str())
                .filter(|row| count(row, "total") > 0)?;
            let seconds = row.get("duration_s").and_then(Value::as_f64).unwrap_or(0.0);
            let failed = usize::try_from(count(row, "failed")).unwrap_or(usize::MAX);
            Some(DataLastLane {
                label: lane_label(role.as_str()).to_owned(),
                text: format!(
                    "{}/{} en {} min, {}",
                    count(row, "success"),
                    count(row, "total"),
                    minutes(seconds),
                    plural(failed, "échec"),
                ),
            })
        })
        .collect();
    DataLast {
        when,
        status: status.to_owned(),
        matchups: thousands(last.matchups),
        synergies: thousands(last.synergies),
        lanes,
    }
}

/// Ce que l'écran Données affiche (`donnees_view`).
///
/// `now_s` : l'instant de référence de l'âge du dernier passage, en secondes depuis l'époque Unix ;
/// `tier` : l'ELO du prochain scrape.
#[must_use]
pub fn data_view(
    snapshot: &Snapshot,
    last: &Last,
    phase_kind: &str,
    now_s: i64,
    tier: &str,
) -> DataView {
    let running = snapshot.state == RunState::Running;
    let reason = if running {
        Some("Mise à jour en cours")
    } else {
        phase_reason(phase_kind)
    };
    DataView {
        running,
        can_start: reason.is_none(),
        reason: reason.map(str::to_owned),
        step: step_label(snapshot.step).to_owned(),
        lanes: snapshot
            .lanes
            .iter()
            .map(|lane| DataLane {
                label: lane_label(lane.lane.as_str()).to_owned(),
                done: lane.done,
                total: lane.total,
                failed: lane.failed,
                current: lane.current.join(", "),
            })
            .collect(),
        elapsed: (snapshot.state != RunState::Idle)
            .then(|| format!("{} min", minutes(snapshot.elapsed_s))),
        eta: snapshot
            .eta_s
            .map(|eta| format!("≈ {} min restantes", minutes(eta))),
        outcome: outcome(snapshot),
        last: last_block(last, now_s),
        tier: tier.to_owned(),
        tiers: SCRAPE_TIERS
            .iter()
            .map(|(value, label)| ((*value).to_owned(), (*label).to_owned()))
            .collect(),
    }
}

/// Le dernier passage réussi, lu en base.
///
/// # Errors
///
/// Erreur de la base.
pub async fn read_last(db: &Db) -> Result<Last, DbError> {
    let runs = list_scrape_runs(db).await?;
    let run = runs
        .iter()
        .rev()
        .find(|run| matches!(run.status.as_str(), "ok" | "partial"));
    let (matchups, synergies) = count_matchups_synergies(db).await?;
    Ok(Last {
        finished_s: run.map(|run| run.finished_ms.div_euclid(1000)),
        status: run.map(|run| run.status.clone()),
        matchups,
        synergies,
        lanes: run
            .and_then(|run| serde_json::from_str(&run.lanes).ok())
            .unwrap_or(Value::Null),
    })
}

/// L'ELO du prochain scrape : le réglage s'il est proposé, sinon celui par défaut (`load_scrape_tier`).
///
/// # Errors
///
/// Erreur de la base.
pub async fn read_tier(db: &Db) -> Result<String, DbError> {
    let stored = list_settings(db).await?.and_then(|row| row.scrape_tier);
    Ok(stored
        .filter(|tier| SCRAPE_TIERS.iter().any(|(known, _)| known == tier))
        .unwrap_or_else(|| DEFAULT_SCRAPE_TIER.to_owned()))
}

/// L'écran Données maintenant : `snapshot` du run, `phase_kind` du client `LoL`, `now_ms` de l'horloge.
///
/// # Errors
///
/// Erreur de la base.
pub async fn current_view(
    db: &Db,
    snapshot: &Snapshot,
    phase_kind: &str,
    now_ms: i64,
) -> Result<DataView, DbError> {
    let last = read_last(db).await?;
    let tier = read_tier(db).await?;
    Ok(data_view(
        snapshot,
        &last,
        phase_kind,
        now_ms.div_euclid(1000),
        &tier,
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_db::repo::scrape_runs::{ScrapeRunRow, insert_scrape_run};
    use ls_db::repo::settings::set_scrape_tier;
    use serde_json::json;

    use super::*;

    #[test]
    fn les_milliers_sont_separes_par_une_espace_fine_et_les_minutes_arrondies_au_pair() {
        for (value, text) in [
            (0, "0"),
            (999, "999"),
            (1000, "1\u{202f}000"),
            (19265, "19\u{202f}265"),
            (1_234_567, "1\u{202f}234\u{202f}567"),
            (-1234, "-1\u{202f}234"),
        ] {
            assert_eq!(thousands(value), text);
        }
        // `round` du Python va au pair : 1,5 min -> 2, 2,5 min -> 2 ; au moins une minute.
        for (seconds, expected) in [(0.0, 1), (29.0, 1), (90.0, 2), (150.0, 2), (210.0, 4)] {
            assert_eq!(minutes(seconds), expected, "{seconds}");
        }
    }

    #[test]
    fn le_dernier_passage_dit_la_date_les_volumes_et_chaque_poste() {
        let lanes = json!({
            "top": {"success": 37, "failed": 1, "total": 38, "duration_s": 245.0},
            "support": {"success": 2, "failed": 0, "total": 2, "duration_s": 3.0},
            "jungle": {"success": 0, "failed": 0, "total": 0, "duration_s": 0.0},
        });
        let last = Last {
            finished_s: Some(1_795_168_800), // 20 nov. 2026, 10:00 UTC
            status: Some("partial".to_owned()),
            matchups: 57_153,
            synergies: 49_383,
            lanes,
        };
        let block = last_block(&last, 1_795_168_800 + 3 * 86_400);
        assert_eq!(block.when, "20 nov. (il y a 3 j)");
        assert_eq!(block.status, "Partiel");
        assert_eq!(block.matchups, "57\u{202f}153");
        // L'ordre des postes, sans ceux qui n'ont aucune page.
        let texts: Vec<_> = block.lanes.iter().map(|l| (&*l.label, &*l.text)).collect();
        assert_eq!(
            texts,
            [
                ("Top", "37/38 en 4 min, 1 échec"),
                ("Support", "2/2 en 1 min, 0 échec"),
            ]
        );
        let never = Last {
            finished_s: None,
            status: None,
            matchups: 0,
            synergies: 0,
            lanes: Value::Null,
        };
        let block = last_block(&never, 0);
        assert_eq!((&*block.when, &*block.status), ("Jamais", "Inconnu"));
        assert!(block.lanes.is_empty());
    }

    fn run(status: &str, finished_ms: i64, lanes: &Value) -> ScrapeRunRow {
        ScrapeRunRow {
            id: 0,
            started_ms: finished_ms - 1000,
            finished_ms,
            status: status.to_owned(),
            window: "14".to_owned(),
            tier: "master_plus".to_owned(),
            pages_ok: 0,
            pages_failed: 0,
            matchups: 0,
            synergies: 0,
            lanes: lanes.to_string(),
            warnings: "[]".to_owned(),
            error: None,
        }
    }

    #[tokio::test]
    async fn le_dernier_passage_est_le_dernier_run_reussi_et_jamais_un_echec() {
        let db = Db::open_in_memory().await.unwrap();
        let never = read_last(&db).await.unwrap();
        assert_eq!((never.finished_s, never.status), (None, None));

        let top = json!({"top": {"success": 1, "failed": 0, "total": 1, "duration_s": 60.0}});
        let mut tx = db.begin().await.unwrap();
        for row in [
            run("ok", 1_000_999, &json!({})),
            run("partial", 2_000_000, &top),
            run("failed", 3_000_000, &json!({})),
        ] {
            insert_scrape_run(&mut tx, &row).await.unwrap();
        }
        tx.commit().await.unwrap();
        let last = read_last(&db).await.unwrap();
        assert_eq!(last.finished_s, Some(2000));
        assert_eq!(last.status.as_deref(), Some("partial"));
        assert_eq!(last.lanes, top);
        assert_eq!((last.matchups, last.synergies), (0, 0));
    }

    #[tokio::test]
    async fn l_elo_du_scrape_est_celui_des_reglages_s_il_est_propose() {
        let db = Db::open_in_memory().await.unwrap();
        assert_eq!(read_tier(&db).await.unwrap(), "master_plus");
        set_scrape_tier(&db, "d2_plus").await.unwrap();
        assert_eq!(read_tier(&db).await.unwrap(), "d2_plus");
        set_scrape_tier(&db, "inconnu").await.unwrap();
        assert_eq!(read_tier(&db).await.unwrap(), "master_plus");
    }

    #[test]
    fn la_vue_grise_le_lancement_pendant_un_run_une_draft_ou_une_partie() {
        let mut snapshot = Snapshot {
            state: RunState::Idle,
            step: Step::Idle,
            lanes: Vec::new(),
            elapsed_s: 0.0,
            eta_s: None,
            error: None,
        };
        let last = Last {
            finished_s: None,
            status: None,
            matchups: 0,
            synergies: 0,
            lanes: Value::Null,
        };
        let view = |snapshot: &Snapshot, kind| data_view(snapshot, &last, kind, 0, "all");
        let idle = view(&snapshot, "idle");
        assert!(idle.can_start && idle.reason.is_none() && idle.elapsed.is_none());
        assert_eq!(idle.step, "En attente");
        assert_eq!(idle.tiers.len(), 9);
        let draft = view(&snapshot, "draft");
        assert!(!draft.can_start);
        assert_eq!(
            draft.reason.as_deref(),
            Some("Sélection des champions en cours")
        );
        let game = view(&snapshot, "game");
        assert_eq!(game.reason.as_deref(), Some("Partie en cours"));

        snapshot.state = RunState::Running;
        snapshot.elapsed_s = 125.0;
        snapshot.eta_s = Some(540.0);
        let running = view(&snapshot, "idle");
        assert_eq!(running.reason.as_deref(), Some("Mise à jour en cours"));
        assert_eq!(running.elapsed.as_deref(), Some("2 min"));
        assert_eq!(running.eta.as_deref(), Some("≈ 9 min restantes"));
        assert!(running.outcome.is_none());

        snapshot.state = RunState::Failed;
        let failed = view(&snapshot, "idle");
        assert_eq!(failed.outcome.unwrap().text, "Échec : raison inconnue");
        snapshot.error = Some("arrêt demandé".to_owned());
        let failed = view(&snapshot, "idle");
        assert_eq!(failed.outcome.unwrap().text, "Échec : arrêt demandé");
    }
}
