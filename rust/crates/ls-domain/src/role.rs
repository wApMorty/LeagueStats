//! Postes de jeu et identifiants de champions.

use std::fmt;
use std::str::FromStr;

use serde::Deserialize;

/// Identifiant numérique Riot d'un champion (`champions.id` côté Python), stable d'un patch à
/// l'autre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChampionId(pub u32);

/// Poste de jeu, avec les chaînes du Python (`top`, `jungle`, `middle`, `bottom`, `support`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Voie du haut.
    Top,
    /// Jungle.
    Jungle,
    /// Voie du milieu.
    Middle,
    /// Voie du bas (tireur).
    Bottom,
    /// Soutien.
    Support,
}

impl Role {
    /// Les cinq postes, dans l'ordre du Python.
    pub const ALL: [Role; 5] = [
        Role::Top,
        Role::Jungle,
        Role::Middle,
        Role::Bottom,
        Role::Support,
    ];

    /// Chaîne du poste, telle que stockée en base.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Role::Top => "top",
            Role::Jungle => "jungle",
            Role::Middle => "middle",
            Role::Bottom => "bottom",
            Role::Support => "support",
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Chaîne qui ne désigne aucun poste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownRole(pub String);

impl fmt::Display for UnknownRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "poste inconnu : {:?}", self.0)
    }
}

impl std::error::Error for UnknownRole {}

impl FromStr for Role {
    type Err = UnknownRole;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Role::ALL
            .into_iter()
            .find(|role| role.as_str() == s)
            .ok_or_else(|| UnknownRole(s.to_owned()))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn aller_retour_des_cinq_postes() {
        for (role, s) in Role::ALL
            .into_iter()
            .zip(["top", "jungle", "middle", "bottom", "support"])
        {
            assert_eq!(role.as_str(), s);
            assert_eq!(s.parse::<Role>().unwrap(), role);
        }
    }

    #[test]
    fn poste_inconnu_refuse() {
        assert_eq!("adc".parse::<Role>(), Err(UnknownRole("adc".to_owned())));
        assert!("Top".parse::<Role>().is_err());
    }
}
