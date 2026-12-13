//! Parité de l'écran Données (SPEC-68 tâche 368 b) : sonde `client_data`, écrite par
//! `scripts/parity/client_data.py`. Chaque cas donne l'état d'un run, ce que le Python lit pour le dernier
//! passage, la phase du client, l'instant et l'ELO ; `data_view` doit rendre exactement la vue du
//! `donnees_view` du client Python.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use ls_app::update::{LaneSnapshot, RunState, Snapshot, Step};
use ls_app::views::data::{Last, data_view};
use ls_db::legacy::parse_timestamp_ms;
use ls_domain::Role;
use ls_domain::view::DataView;
use ls_parity::{cases, check_output};
use serde_json::Value;

fn seconds(text: &Value) -> i64 {
    parse_timestamp_ms(text.as_str().unwrap()).unwrap() / 1000
}

/// L'état du Python (`UpdateJob.snapshot()`), dans les types de Rust : « Préparation » + son détail,
/// « plan », « start » et « done » sont les étapes `Roles`, `Champions` et `Scrape`.
fn snapshot(input: &Value) -> Snapshot {
    let state = match input["state"].as_str().unwrap() {
        "idle" => RunState::Idle,
        "running" => RunState::Running,
        "ok" => RunState::Succeeded,
        "partial" => RunState::Partial,
        "failed" => RunState::Failed,
        other => panic!("état inconnu : {other}"),
    };
    let step = match (
        input["step"].as_str().unwrap(),
        input["detail"].as_str().unwrap(),
    ) {
        ("idle", _) => Step::Idle,
        ("preparation", "champions") => Step::Champions,
        ("preparation", "postes") => Step::Roles,
        ("plan" | "start" | "done", _) => Step::Scrape,
        ("recalcul", _) => Step::Recalc,
        other => panic!("étape inconnue : {other:?}"),
    };
    let count = |lane: &Value, key: &str| usize::try_from(lane[key].as_u64().unwrap()).unwrap();
    Snapshot {
        state,
        step,
        lanes: input["lanes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|lane| LaneSnapshot {
                lane: lane["lane"].as_str().unwrap().parse::<Role>().unwrap(),
                done: count(lane, "done"),
                total: count(lane, "total"),
                failed: count(lane, "failed"),
                current: lane["current"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|name| name.as_str().unwrap().to_owned())
                    .collect(),
            })
            .collect(),
        elapsed_s: input["elapsed_s"].as_f64().unwrap(),
        eta_s: input["eta_s"].as_f64(),
        error: input["error"].as_str().map(str::to_owned),
    }
}

fn last(input: &Value) -> Last {
    Last {
        finished_s: input["finished"]
            .as_str()
            .map(|_| seconds(&input["finished"])),
        status: input["status"].as_str().map(str::to_owned),
        matchups: input["matchups"].as_i64().unwrap(),
        synergies: input["synergies"].as_i64().unwrap(),
        lanes: input["lanes"].clone(),
    }
}

#[test]
fn l_ecran_donnees_est_celui_du_client_python() {
    let all = cases("client_data");
    assert!(!all.is_empty(), "aucun cas dans cases/client_data");
    let mut gaps = Vec::new();
    for case in &all {
        let input = &case.input;
        let name = input["name"].as_str().unwrap();
        let view = data_view(
            &snapshot(&input["snapshot"]),
            &last(&input["last"]),
            input["phase"].as_str().unwrap(),
            seconds(&input["now"]),
            input["tier"].as_str().unwrap(),
        );
        let actual = serde_json::to_value(&view).unwrap();
        if let Err(gap) = check_output(case, &actual) {
            gaps.push(format!("{name} ({}) : {gap}", case.file.display()));
        }
        // Le JSON du Python se lit dans le type de la vue, sans champ en trop, et lui est égal.
        let read: DataView = serde_json::from_value(case.output.clone())
            .unwrap_or_else(|error| panic!("{name} : {error}"));
        assert_eq!(read, view, "{name}");
    }
    assert!(
        gaps.is_empty(),
        "{} écart(s) de parité :\n{}",
        gaps.len(),
        gaps.join("\n")
    );
}

/// Les états limites que la sonde doit couvrir : un cas qui cesserait d'en produire un le dirait ici.
#[test]
fn la_sonde_couvre_les_etats_limites() {
    let views: BTreeMap<String, DataView> = cases("client_data")
        .into_iter()
        .map(|case| {
            let name = case.input["name"].as_str().unwrap().to_owned();
            (name, serde_json::from_value(case.output).unwrap())
        })
        .collect();
    assert!(views["repos"].can_start && views["repos"].elapsed.is_none());
    assert_eq!(views["jamais_scrape"].last.when, "Jamais");
    assert_eq!(views["jamais_scrape"].last.status, "Inconnu");
    assert_eq!(views["preparation_postes"].step, "Préparation : postes");
    assert!(views["en_cours_avec_echecs"].eta.is_some());
    assert!(views["en_cours_sans_estimation"].eta.is_none());
    assert_eq!(views["termine_partiel"].elapsed.as_deref(), Some("1 min"));
    assert_eq!(
        views["echec_arret"].outcome.as_ref().unwrap().text,
        "Échec : arrêt demandé"
    );
    assert_eq!(
        views["echec_sans_motif"].outcome.as_ref().unwrap().text,
        "Échec : raison inconnue"
    );
    assert!(!views["pendant_une_draft"].can_start);
    // Un run prime sur la phase : « Mise à jour en cours ».
    assert_eq!(
        views["pendant_un_run_en_draft"].reason.as_deref(),
        Some("Mise à jour en cours")
    );
    assert_eq!(views["autre_elo"].tier, "diamond_plus");
}
