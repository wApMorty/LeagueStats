//! Parité de la lecture de session (SPEC-65 §4.4, tâche 342) : sonde `draft_parse`, écrite par
//! `scripts/parity/dump.py`. Les distributions de postes sont relues de la copie en mémoire du
//! référentiel de `parity.db`, comme le fait le dump.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use ls_db::Db;
use ls_db::legacy::{LegacySource, Scope, import};
use ls_domain::{ChampionId, Role};
use ls_draft::parse::parse_session;
use ls_draft::phases;
use ls_draft::state::DraftState;
use ls_model::MatchupMatrix;
use ls_parity::{cases, check_output};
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

/// Base en mémoire contenant le référentiel de `parity.db`.
async fn imported() -> Db {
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
    dst
}

#[tokio::test]
async fn draft_parse() {
    let distributions = MatchupMatrix::load(&imported().await)
        .await
        .unwrap()
        .lane_distributions();
    let all = cases("draft_parse");
    assert!(!all.is_empty(), "aucun cas dans cases/draft_parse");
    let mut ecarts = Vec::new();
    for case in &all {
        let mut forced: BTreeMap<ChampionId, Role> = case.input["forced_roles"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(id, role)| {
                (
                    ChampionId(id.parse().unwrap()),
                    role.as_str().unwrap().parse().unwrap(),
                )
            })
            .collect();
        let parsed = parse_session(&case.input["session"], &mut forced, &distributions);
        let state = &parsed.state;
        let empty = DraftState::default();
        let actual = json!({
            "state": serde_json::to_value(state).unwrap(),
            "player_champion": parsed.player_champion.map(|c| c.0),
            "forced_roles": forced
                .iter()
                .map(|(id, role)| (id.0.to_string(), Value::from(role.as_str())))
                .collect::<serde_json::Map<_, _>>(),
            "phases": {
                "is_draft_complete": phases::is_draft_complete(state),
                "is_player_turn": phases::is_player_turn(state),
                "is_ban_phase": phases::is_ban_phase(state),
                "is_player_ban_turn": phases::is_player_ban_turn(state),
                "should_show_bans": phases::should_show_bans(state),
                "has_draft_changed_vs_empty": phases::has_draft_changed(state, &empty),
                "enemy_picks_changed_vs_empty": phases::enemy_picks_changed(state, &empty),
            },
        });
        if let Err(e) = check_output(case, &actual) {
            ecarts.push(format!("{}: {e}", case.file.display()));
        }
    }
    assert!(
        ecarts.is_empty(),
        "{} écart(s) de parité (draft_parse) :\n{}",
        ecarts.len(),
        ecarts.join("\n")
    );
}
