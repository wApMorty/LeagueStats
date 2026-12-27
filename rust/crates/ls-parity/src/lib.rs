//! Banc de parité `Python/Rust` : fixtures rejouées, comparateur. Dev-dependency seulement, `publish = false`.
//!
//! Les cas de `rust/tests/fixtures/parity/cases/<sonde>/` sont gelés : écrits par le client Python, supprimé
//! à la bascule (tag `python-final`, `scripts/parity/`).
//! Entiers, chaînes, booléens et ordre des tableaux sont comparés strictement ; les flottants à
//! `Tolerance::float_abs` près. Un écart est signalé par son chemin JSON (`$.output[3].score`).

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// Tolérance de comparaison des flottants.
#[derive(Debug, Clone, Copy)]
pub struct Tolerance {
    /// Écart absolu maximal toléré entre deux flottants.
    pub float_abs: f64,
}

/// Un cas de parité : entrée, sortie attendue (Python) et tolérance.
#[derive(Debug, Clone)]
pub struct Case {
    /// Nom de la sonde (dossier parent du fichier).
    pub probe: String,
    /// Entrée rejouée côté Rust.
    pub input: Value,
    /// Sortie attendue, produite par Python.
    pub output: Value,
    /// Tolérance appliquée aux flottants de `output`.
    pub tolerance: Tolerance,
    /// Fichier du cas, renseigné au chargement pour les messages d'erreur.
    pub file: PathBuf,
}

/// Dossier `tests/fixtures/parity/cases` du workspace, depuis le `CARGO_MANIFEST_DIR` de ce crate.
fn cases_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("parity")
        .join("cases")
}

/// Charge les cas de la sonde `probe`, triés par nom de fichier.
///
/// # Panics
///
/// Panique si le dossier de la sonde est absent ou si un fichier de cas est illisible.
#[must_use]
pub fn cases(probe: &str) -> Vec<Case> {
    let dir = cases_root().join(probe);
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("dossier de cas illisible {} : {e}", dir.display()))
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    files.into_iter().map(load_case).collect()
}

/// Lit un fichier de cas `{"probe", "input", "output", "tolerance": {"float_abs"}}`.
fn load_case(file: PathBuf) -> Case {
    let text = fs::read_to_string(&file)
        .unwrap_or_else(|e| panic!("cas illisible {} : {e}", file.display()));
    let raw: Value = serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("cas invalide {} : {e}", file.display()));
    let field = |key: &str| {
        raw.get(key)
            .cloned()
            .unwrap_or_else(|| panic!("champ `{key}` absent de {}", file.display()))
    };
    let probe = field("probe")
        .as_str()
        .unwrap_or_else(|| panic!("`probe` non textuel dans {}", file.display()))
        .to_owned();
    let float_abs = raw["tolerance"]["float_abs"]
        .as_f64()
        .unwrap_or_else(|| panic!("`tolerance.float_abs` absent de {}", file.display()));
    Case {
        probe,
        input: field("input"),
        output: field("output"),
        tolerance: Tolerance { float_abs },
        file,
    }
}

/// Compare `actual` à `expected` ; `Err` porte le chemin JSON du premier écart.
///
/// # Errors
///
/// Renvoie un message `chemin: détail` au premier écart rencontré.
pub fn check(expected: &Value, actual: &Value, tol: &Tolerance) -> Result<(), String> {
    check_at("$", expected, actual, *tol)
}

/// Compare `actual` à la sortie attendue du cas ; le chemin de l'écart part de la racine du cas
/// (`$.output…`).
///
/// # Errors
///
/// Renvoie un message `chemin: détail` au premier écart rencontré.
pub fn check_output(case: &Case, actual: &Value) -> Result<(), String> {
    check_at("$.output", &case.output, actual, case.tolerance)
}

/// Compare `actual` à `expected` et panique avec le chemin JSON de l'écart.
///
/// # Panics
///
/// Panique si les deux valeurs diffèrent au-delà de la tolérance.
pub fn assert_parity(expected: &Value, actual: &Value, tol: &Tolerance) {
    if let Err(message) = check(expected, actual, tol) {
        panic!("écart de parité {message}");
    }
}

fn check_at(path: &str, expected: &Value, actual: &Value, tol: Tolerance) -> Result<(), String> {
    match (expected, actual) {
        (Value::Object(exp), Value::Object(act)) => {
            if exp.len() != act.len() || exp.keys().any(|k| !act.contains_key(k)) {
                let keys = |m: &serde_json::Map<String, Value>| {
                    m.keys().cloned().collect::<Vec<_>>().join(", ")
                };
                return Err(format!(
                    "{path}: clés attendues [{}], obtenues [{}]",
                    keys(exp),
                    keys(act)
                ));
            }
            for (key, exp_value) in exp {
                check_at(&format!("{path}.{key}"), exp_value, &act[key.as_str()], tol)?;
            }
            Ok(())
        }
        (Value::Array(exp), Value::Array(act)) => {
            if exp.len() != act.len() {
                return Err(format!(
                    "{path}: longueur attendue {}, obtenue {}",
                    exp.len(),
                    act.len()
                ));
            }
            for (index, (exp_item, act_item)) in exp.iter().zip(act).enumerate() {
                check_at(&format!("{path}[{index}]"), exp_item, act_item, tol)?;
            }
            Ok(())
        }
        (Value::Number(exp), Value::Number(act)) if exp.is_f64() && act.is_f64() => {
            let (x, y) = (
                exp.as_f64().unwrap_or(f64::NAN),
                act.as_f64().unwrap_or(f64::NAN),
            );
            let ecart = (x - y).abs();
            if ecart <= tol.float_abs {
                Ok(())
            } else {
                Err(format!(
                    "{path}: attendu {exp}, obtenu {act} (écart {ecart} > {})",
                    tol.float_abs
                ))
            }
        }
        _ if expected == actual => Ok(()),
        _ => Err(format!("{path}: attendu {expected}, obtenu {actual}")),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TOL: Tolerance = Tolerance { float_abs: 1e-9 };

    #[test]
    fn egalite_stricte() {
        let v = json!({"a": "x", "b": [1, 2, null], "c": true});
        assert!(check(&v, &v, &TOL).is_ok());
    }

    #[test]
    fn entier_et_chaine_comparés_strictement() {
        assert!(check(&json!(1), &json!(2), &TOL).is_err());
        assert!(check(&json!("1"), &json!(1), &TOL).is_err());
        assert!(check(&json!(1), &json!(1.0), &TOL).is_err());
    }

    #[test]
    fn flottant_dans_la_tolerance() {
        assert!(check(&json!(0.5), &json!(0.5 + 5e-10), &TOL).is_ok());
    }

    #[test]
    fn flottant_hors_tolerance() {
        let Err(message) = check(&json!(0.5), &json!(0.6), &TOL) else {
            panic!("un écart de 0,1 doit échouer");
        };
        assert!(message.starts_with("$:"), "message inattendu : {message}");
    }

    #[test]
    fn chemin_json_dans_le_message() {
        let expected = json!({"output": [1, 2, 3, {"score": 0.5}]});
        let actual = json!({"output": [1, 2, 3, {"score": 0.7}]});
        let Err(message) = check(&expected, &actual, &TOL) else {
            panic!("l'écart doit être détecté");
        };
        assert!(
            message.starts_with("$.output[3].score:"),
            "message inattendu : {message}"
        );
    }

    #[test]
    #[should_panic(expected = "$.output.for_url")]
    fn assert_parity_panique_avec_le_chemin() {
        assert_parity(
            &json!({"output": {"for_url": "a"}}),
            &json!({"output": {"for_url": "b"}}),
            &TOL,
        );
    }
}
