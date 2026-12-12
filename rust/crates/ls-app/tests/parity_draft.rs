//! Parité de l'écran de draft (SPEC-67 tâche 362) : sonde `client_draft`, écrite par
//! `scripts/parity/client_draft.py`. Chaque cas référence un instantané de la sonde `snapshot` (sans le
//! recopier), les skins du client et les champions que Data Dragon ne connaît pas ; `stage_view` et
//! `grimoire_view` doivent rendre exactement les JSON du client Python.
//!
//! `state.loadout` est une empreinte propre à chaque langage (md5 du `signature` Python, hachage Rust) :
//! elle dit seulement si le loadout a changé, le test recopie celle du Python avant de comparer.

#![allow(clippy::unwrap_used)]

use ls_app::views::Champions;
use ls_app::views::draft::{Skin, stage_view};
use ls_app::views::grimoire::grimoire_view;
use ls_domain::view::{GrimoireView, StageView};
use ls_draft::snapshot::DraftSnapshot;
use ls_parity::{Case, cases, check_output};
use serde_json::{Value, json};

/// Les portraits dont l'id n'est pas le nom (`Wukong` : `MonkeyKing`), comme la sonde.
fn ddragon_id(champion_id: i64, name: &str) -> String {
    match champion_id {
        62 => "MonkeyKing".to_owned(),
        200 => "Belveth".to_owned(),
        _ => name.chars().filter(char::is_ascii_alphanumeric).collect(),
    }
}

/// Le Data Dragon du cas : un champion par entrée de `champions`, hors ceux de `missing`.
fn champions(snapshot: &Value, missing: &[i64]) -> Champions {
    Champions::new(
        snapshot["champions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|entry| {
                let id = entry["champion_id"].as_i64().unwrap();
                let name = entry["champion"].as_str().unwrap();
                (!missing.contains(&id)).then(|| (id, ddragon_id(id, name), name.to_owned()))
            }),
    )
}

fn skins(input: &Value) -> Option<Vec<Skin>> {
    input.as_array().map(|list| {
        list.iter()
            .map(|skin| Skin {
                id: skin["id"].as_i64().unwrap(),
                num: skin["num"].as_i64().unwrap(),
                name: skin["name"].as_str().unwrap().to_owned(),
                base: skin["base"].as_bool().unwrap(),
                owned: skin["owned"].as_bool().unwrap(),
            })
            .collect()
    })
}

/// L'instantané qu'un cas référence, tel que la sonde `snapshot` l'a écrit.
fn snapshot_of(case: &Case, sources: &[Case]) -> Option<Value> {
    let stem = case.input["snapshot"].as_str()?;
    let source = sources
        .iter()
        .find(|source| source.file.file_stem().and_then(|name| name.to_str()) == Some(stem))
        .unwrap();
    Some(source.output.clone())
}

#[test]
fn la_scene_et_le_grimoire_sont_ceux_du_client_python() {
    let sources = cases("snapshot");
    let all = cases("client_draft");
    assert_eq!(all.len(), sources.len() + 1);
    for case in all {
        let name = case.input["name"].as_str().unwrap();
        let raw = snapshot_of(&case, &sources);
        let snapshot: Option<DraftSnapshot> =
            raw.clone().map(|raw| serde_json::from_value(raw).unwrap());
        let missing: Vec<i64> = case.input["missing"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_i64().unwrap())
            .collect();
        let champions = champions(&raw.unwrap_or_else(|| json!({"champions": []})), &missing);
        let intro = case.input["intro"].as_bool().unwrap();
        let stage = stage_view(
            snapshot.as_ref(),
            &champions,
            intro,
            skins(&case.input["skins"]).as_deref(),
        );
        let grimoire = grimoire_view(snapshot.as_ref(), &champions);
        let mut actual = json!({"stage": stage, "grimoire": grimoire});
        if let Some(loadout) = case.output["stage"]["state"].get("loadout") {
            actual["stage"]["state"]["loadout"] = loadout.clone();
        }
        if let Err(message) = check_output(&case, &actual) {
            panic!("{name} ({}) : {message}", case.file.display());
        }
        // Les JSON du Python se lisent tels quels dans les types de l'écran.
        let read: StageView = serde_json::from_value(case.output["stage"].clone()).unwrap();
        let ours: StageView = serde_json::from_value(actual["stage"].clone()).unwrap();
        assert_eq!(read, ours, "{name} : la scène lue du Python");
        let read: GrimoireView = serde_json::from_value(case.output["grimoire"].clone()).unwrap();
        assert_eq!(read, grimoire, "{name} : le grimoire lu du Python");
    }
}
