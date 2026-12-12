//! Méthodes HTTP et réponse d'une requête au client.

use serde_json::Value;

/// Méthode HTTP admise par le client : celles du Python (`GET`, `POST`, `PATCH`, `PUT`, `DELETE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// Lecture.
    Get,
    /// Création.
    Post,
    /// Modification partielle (survol, verrouillage).
    Patch,
    /// Remplacement (sets d'objets).
    Put,
    /// Suppression (page de runes).
    Delete,
}

impl Method {
    /// Nom HTTP de la méthode.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Patch => "PATCH",
            Self::Put => "PUT",
            Self::Delete => "DELETE",
        }
    }
}

/// Réponse du client à une requête : remplace le couple « `None` + `last_status_code` » du Python.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// Statut 2xx et son corps JSON ; `{}` pour un 2xx sans corps ou au corps illisible.
    Ok(Value),
    /// Statut hors 2xx (404 hors champ select, 429, 5xx).
    Status(u16),
    /// Pas de réponse : client fermé, connexion refusée, délai dépassé, certificat refusé.
    Unreachable,
    /// Requête abandonnée sans être envoyée : la draft a commencé ([`Yielding`](crate::Yielding)).
    Yielded,
}

impl Reply {
    /// Le corps d'une réponse 2xx ; `None` sinon, ou si le corps est `null` (comme le Python).
    #[must_use]
    pub fn value(self) -> Option<Value> {
        match self {
            Self::Ok(value) if !value.is_null() => Some(value),
            _ => None,
        }
    }

    /// Le client demande de ralentir (429).
    #[must_use]
    pub fn throttled(&self) -> bool {
        matches!(self, Self::Status(429))
    }

    /// Pas de réponse du tout (`last_status_code is None` du Python).
    #[must_use]
    pub fn unanswered(&self) -> bool {
        matches!(self, Self::Unreachable | Self::Yielded)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn value_seulement_pour_un_2xx() {
        assert_eq!(Reply::Ok(json!({"a": 1})).value(), Some(json!({"a": 1})));
        assert_eq!(Reply::Ok(Value::Null).value(), None);
        assert_eq!(Reply::Status(404).value(), None);
        assert_eq!(Reply::Unreachable.value(), None);
        assert_eq!(Reply::Yielded.value(), None);
    }

    #[test]
    fn throttled_et_unanswered() {
        assert!(Reply::Status(429).throttled());
        assert!(!Reply::Status(500).throttled());
        assert!(Reply::Unreachable.unanswered());
        assert!(Reply::Yielded.unanswered());
        assert!(!Reply::Status(404).unanswered());
        assert!(!Reply::Ok(json!({})).unanswered());
    }

    #[test]
    fn noms_des_methodes() {
        assert_eq!(Method::Patch.as_str(), "PATCH");
        assert_eq!(Method::Get.as_str(), "GET");
    }
}
