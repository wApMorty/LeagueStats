//! Écrans du groupe Client : Profil, Historique, Collection, Lobby et Social, lus dans le client `LoL`
//! (`profil.py`, `historique.py`, `collection.py`, `lobby.py` et `social.py` de `src/client/`).
//!
//! Fonctions pures : les réponses du client entrent, la vue de [`ls_domain::view`] sort. Le Python lit
//! ces réponses par indexation, et un `KeyError` ou un `TypeError` fait dire à l'écran « indisponible » :
//! ici, chaque lecture rend un [`Option`] et un `None` joue ce rôle. Un sous-module rend donc `None`
//! partout où le Python lèverait.

pub mod collection;
pub mod history;
pub mod lobby;
pub mod profile;
pub mod social;

use serde_json::{Map, Value};

use super::queue::truthy;

/// `valeur[clé]` d'un objet ; `None` si `valeur` n'en est pas un ou si la clé manque.
pub(crate) fn field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.as_object()?.get(key)
}

/// Une chaîne, par `valeur[clé]`.
pub(crate) fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    field(value, key)?.as_str()
}

/// Un entier, par `valeur[clé]` (un nombre entier écrit en flottant compte).
pub(crate) fn int(value: &Value, key: &str) -> Option<i64> {
    as_int(field(value, key)?)
}

/// Un nombre, par `valeur[clé]`.
pub(crate) fn num(value: &Value, key: &str) -> Option<f64> {
    field(value, key)?.as_f64()
}

/// Une liste, par `valeur[clé]`.
pub(crate) fn list<'a>(value: &'a Value, key: &str) -> Option<&'a Vec<Value>> {
    field(value, key)?.as_array()
}

/// Un entier : un `i64`, ou un flottant sans partie décimale.
pub(crate) fn as_int(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| {
        let float = value.as_f64()?;
        #[allow(clippy::cast_possible_truncation, reason = "contrôlé juste avant")]
        (float.fract() == 0.0 && float.abs() < 9e15).then_some(float as i64)
    })
}

/// `str(valeur)` du Python pour ce que le client sert : texte, nombre, booléen.
pub(crate) fn py_str(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "None".to_owned(),
        Value::Bool(flag) => if *flag { "True" } else { "False" }.to_owned(),
        other => other.to_string(),
    }
}

/// `valeur[clé]` lu comme texte quand le Python ne s'en sert que pour sa valeur de vérité ou en filtre :
/// une chaîne, ou `null` pour une chaîne vide ; la clé doit exister.
pub(crate) fn text_or_null<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    match field(value, key)? {
        Value::String(text) => Some(text),
        Value::Null => Some(""),
        _ => None,
    }
}

/// `valeur.get(clé) or ""` : le texte de la clé, vide si elle manque, est nulle ou vide ; `None` si la
/// valeur n'est pas un texte.
pub(crate) fn text_or_empty<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    match value.as_object()?.get(key) {
        None | Some(Value::Null) => Some(""),
        Some(Value::String(text)) => Some(text),
        Some(other) if !truthy(other) => Some(""),
        Some(_) => None,
    }
}

/// `valeur.get(clé) or {}` : l'objet de la clé, vide si elle manque ou est fausse ; `None` si la valeur
/// n'est pas un objet (le `.get` suivant lèverait).
pub(crate) fn object_or_empty(value: &Value, key: &str) -> Option<Map<String, Value>> {
    match value.as_object()?.get(key) {
        None => Some(Map::new()),
        Some(Value::Object(fields)) => Some(fields.clone()),
        Some(other) if !truthy(other) => Some(Map::new()),
        Some(_) => None,
    }
}

/// `str(valeur).isdigit()` suivi de `int(valeur)` : un entier positif, ou une chaîne de chiffres.
pub(crate) fn digits(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_u64().and_then(|n| i64::try_from(n).ok()),
        Value::String(text) if !text.is_empty() && text.chars().all(|c| c.is_ascii_digit()) => {
            text.parse().ok()
        }
        _ => None,
    }
}

/// `int(valeur or 0)` : un nombre tronqué, une chaîne d'entier ; `None` si Python lèverait.
pub(crate) fn int_or_zero(value: Option<&Value>) -> Option<i64> {
    match value {
        None => Some(0),
        Some(value) if !truthy(value) => Some(0),
        Some(Value::Number(number)) => number.as_i64().or_else(|| {
            #[allow(clippy::cast_possible_truncation, reason = "int() tronque")]
            number.as_f64().map(|float| float as i64)
        }),
        Some(Value::String(text)) => text.trim().parse().ok(),
        Some(Value::Bool(_)) => Some(1),
        Some(_) => None,
    }
}

/// `round(valeur)` du Python (au pair) d'un nombre.
pub(crate) fn rounded(value: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation, reason = "des points et des parties")]
    {
        value.round_ties_even() as i64
    }
}

/// `str.title()` : chaque suite de lettres prend une majuscule, le reste passe en minuscules.
pub(crate) fn title(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = true;
    for c in text.chars() {
        if c.is_alphabetic() {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
        } else {
            out.push(c);
            start = true;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn les_lectures_rendent_none_la_ou_python_leverait() {
        let value = json!({"a": 3, "b": 3.0, "c": 3.5, "d": "x", "e": null});
        assert_eq!(int(&value, "a"), Some(3));
        assert_eq!(int(&value, "b"), Some(3));
        assert_eq!(int(&value, "c"), None);
        assert_eq!(int(&value, "absent"), None);
        assert_eq!(text(&value, "d"), Some("x"));
        assert_eq!(text(&value, "e"), None);
        assert_eq!(text_or_null(&value, "e"), Some(""));
        assert_eq!(text_or_null(&value, "a"), None);
        assert_eq!(text_or_empty(&value, "absent"), Some(""));
        assert_eq!(text_or_empty(&value, "a"), None);
        assert_eq!(field(&json!([1]), "a"), None);
        assert_eq!(object_or_empty(&value, "e"), Some(Map::new()));
        assert_eq!(object_or_empty(&value, "d"), None);
    }

    #[test]
    fn les_conversions_suivent_python() {
        assert_eq!(digits(&json!("420")), Some(420));
        assert_eq!(digits(&json!(420)), Some(420));
        assert_eq!(digits(&json!("4x")), None);
        assert_eq!(digits(&json!("")), None);
        assert_eq!(digits(&json!(-1)), None);
        assert_eq!(int_or_zero(None), Some(0));
        assert_eq!(int_or_zero(Some(&json!(null))), Some(0));
        assert_eq!(int_or_zero(Some(&json!("3"))), Some(3));
        assert_eq!(int_or_zero(Some(&json!(2.9))), Some(2));
        assert_eq!(int_or_zero(Some(&json!("x"))), None);
        assert_eq!(rounded(0.5), 0);
        assert_eq!(rounded(1.5), 2);
        assert_eq!(rounded(2.5), 2);
        assert_eq!(title("EMERALD"), "Emerald");
        assert_eq!(title("some_thing 2x"), "Some_Thing 2X");
        assert_eq!(py_str(&json!(19)), "19");
        assert_eq!(py_str(&json!(true)), "True");
    }
}
