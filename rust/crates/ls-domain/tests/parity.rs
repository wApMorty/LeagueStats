//! Parité de la sonde `champion_names` : chaque cas écrit par `scripts/parity/dump.py` doit être
//! reproduit à l'identique par `ls_domain::champion_name` (SPEC-61 §4.5, critère 7).

use ls_domain::champion_name::{denormalize_from_url, normalize_for_onetricks, normalize_for_url};
use ls_parity::{cases, check_output};
use serde_json::json;

#[test]
fn champion_names_match_python() {
    let cases = cases("champion_names");
    assert!(!cases.is_empty(), "aucun cas dans cases/champion_names");

    let mut ecarts = Vec::new();
    for case in &cases {
        let Some(name) = case.input.as_str() else {
            panic!("entrée non textuelle dans {}", case.file.display());
        };
        let for_url = normalize_for_url(name);
        let actual = json!({
            "for_url": for_url,
            "from_url": denormalize_from_url(&for_url),
            "for_onetricks": normalize_for_onetricks(name),
        });
        if let Err(message) = check_output(case, &actual) {
            ecarts.push(format!("{}: {message}", case.file.display()));
        }
    }
    assert!(
        ecarts.is_empty(),
        "{} écart(s) de parité :\n{}",
        ecarts.len(),
        ecarts.join("\n")
    );
}
