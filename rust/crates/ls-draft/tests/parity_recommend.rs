//! Parité de la recommandation (SPEC-65 §4.4, tâche 343) : sonde `draft_recommend`, écrite par
//! `scripts/parity/dump.py`. Chaque cas est une draft déroulée pick par pick : `parse_session` puis
//! `recommend` sur chacune des 11 sessions, comparés à `DraftRecommender._provide`. La matrice est
//! relue de la copie en mémoire du référentiel de `parity.db`.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};
use ls_domain::config::analysis::MASTERY_K;
use ls_domain::{ChampionId, Role};
use ls_draft::parse::parse_session;
use ls_draft::recommend::{Context, Recommendation, recommend};
use ls_model::MatchupMatrix;
use ls_model::mastery::{MasteryTerm, masteries};
use ls_model::strategy::find_strategy;
use ls_parity::{Case, cases, check_output};
use serde_json::{Value, json};

/// `parity.db` du dépôt, depuis le `CARGO_MANIFEST_DIR` de ce crate.
fn parity_db() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("parity")
        .join("parity.db")
}

/// Matrice du référentiel de `parity.db`, importé dans une base en mémoire.
async fn matrix() -> MatchupMatrix {
    let dst = Db::open_in_memory().await.expect("base en mémoire");
    let src = LegacySource {
        db: parity_db(),
        json_dir: None,
        model: None,
    };
    let scope = Scope {
        reference: true,
        personal: false,
    };
    import(&src, &dst, scope)
        .await
        .expect("import du référentiel de parity.db");
    MatchupMatrix::load(&dst).await.unwrap()
}

/// Un poste en JSON (`null` sans poste).
fn lane(role: Option<Role>) -> Value {
    role.map_or(Value::Null, |r| json!(r.as_str()))
}

/// Une `Recommendation` dans la forme de la sonde (champions en identifiants, clés en chaînes).
fn recommendation_json(rec: &Recommendation) -> Value {
    let id = |c: ChampionId| json!(c.0);
    json!({
        "player_lane": lane(rec.player_lane),
        "direct_counter": rec.direct_counter.map(id),
        "results": rec.results.iter().map(|r| json!({
            "champion": r.champion.0,
            "lane": lane(r.lane),
            "win_probability": r.win_probability,
            "reply": r.reply.map(|(champion, role)| json!([champion.0, lane(role)])),
            "personal_points": r.personal_points,
            "score": r.score,
        })).collect::<Vec<_>>(),
        "parts": rec.parts.iter().map(|(champion, terms)| (champion.0.to_string(), json!(terms)))
            .collect::<serde_json::Map<_, _>>(),
        "exposure": rec.exposure.as_ref().map(|exposure| exposure.iter()
            .map(|(champion, (known, exposed))| (champion.0.to_string(), json!([known, exposed])))
            .collect::<serde_json::Map<_, _>>()),
        "games_by_champion": rec.games_by_champion.iter()
            .map(|(champion, games)| (champion.0.to_string(), json!(games)))
            .collect::<serde_json::Map<_, _>>(),
        "skipped": rec.skipped.iter().map(|&(champion, games)| json!([champion.0, games]))
            .collect::<Vec<_>>(),
        "base_probability": rec.base_probability,
    })
}

/// Le contexte d'une draft de la sonde, ses K, son pool, sa stratégie et sa maîtrise.
fn context_of(matrix: &MatchupMatrix, input: &Value) -> Context {
    let games: Vec<(String, f64)> = input["mastery_games"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (g[0].as_str().unwrap().to_owned(), g[1].as_f64().unwrap()))
        .collect();
    let pool = input["pool"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| ChampionId(u32::try_from(id.as_u64().unwrap()).unwrap()))
        .collect();
    Context::new(
        matrix.clone(),
        input["k_matchup"].as_f64().unwrap(),
        input["k_synergy"].as_f64().unwrap(),
        pool,
        find_strategy(input["strategy"].as_str(), &[]),
        MasteryTerm::new(masteries(&games, MASTERY_K, None)),
    )
}

/// La sortie Rust d'un cas : une recommandation par session.
fn run(matrix: &MatchupMatrix, case: &Case) -> Value {
    let ctx = context_of(matrix, &case.input);
    Value::Array(
        case.input["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|session| {
                let parsed = parse_session(session, &mut BTreeMap::new(), ctx.distributions());
                recommendation_json(&recommend(&ctx, &parsed.state))
            })
            .collect(),
    )
}

#[tokio::test]
async fn draft_recommend() {
    let matrix = matrix().await;
    let all = cases("draft_recommend");
    assert!(!all.is_empty(), "aucun cas dans cases/draft_recommend");
    let mut ecarts = Vec::new();
    for case in &all {
        if let Err(e) = check_output(case, &run(&matrix, case)) {
            ecarts.push(format!("{}: {e}", case.file.display()));
        }
    }
    assert!(
        ecarts.is_empty(),
        "{} écart(s) de parité (draft_recommend) :\n{}",
        ecarts.len(),
        ecarts[..ecarts.len().min(20)].join("\n")
    );
}

/// Critère 4 : deux candidats inversés dans un cas le font échouer, avec le chemin de l'écart.
#[tokio::test]
async fn deux_candidats_inverses_font_echouer_le_cas() {
    let matrix = matrix().await;
    let mut case = cases("draft_recommend")
        .into_iter()
        .find(|c| {
            c.output
                .as_array()
                .unwrap()
                .iter()
                .any(|o| o["results"].as_array().unwrap().len() >= 2)
        })
        .expect("un cas avec au moins deux candidats classés");
    let actual = run(&matrix, &case);
    assert!(check_output(&case, &actual).is_ok());
    let prefix = case
        .output
        .as_array()
        .unwrap()
        .iter()
        .position(|o| o["results"].as_array().unwrap().len() >= 2)
        .unwrap();
    case.output[prefix]["results"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    let error = check_output(&case, &actual).unwrap_err();
    assert!(
        error.starts_with(&format!("$.output[{prefix}].results[0]")),
        "chemin de l'écart : {error}"
    );
}
