//! Page `OneTricks` décodée (`pageProps` du `__NEXT_DATA__`, SPEC-64 §2) : structs `serde` partielles,
//! lues par la grille du coach (`ls-model`) et produites par `ls-scrape::onetricks`.
//!
//! Seuls les champs que le Python lit sont décodés (forme relevée le 2026-09-29 sur la page Olaf
//! top). Une valeur absente ou d'un autre type vaut `None` : le Python la sautait par
//! `except (KeyError, TypeError, ...)`. Extensible en phase 4 (loadout) par de nouveaux champs.

use serde::{Deserialize, Deserializer, de::IgnoredAny};

use crate::Role;

/// Paramètre `?role=` d'`OneTricks` pour un poste (`LANE_TO_ONETRICKS_ROLE` : « mid », « bot » et
/// « supp » au lieu de « middle », « bottom » et « support » ; un autre nom donne une 404).
#[must_use]
pub fn onetricks_role(role: Role) -> &'static str {
    match role {
        Role::Middle => "mid",
        Role::Bottom => "bot",
        Role::Support => "supp",
        Role::Top | Role::Jungle => role.as_str(),
    }
}

/// Décode une valeur ou la remplace par `None` quand son type ne convient pas (`null` compris).
fn lenient<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Lenient<T> {
        Value(T),
        Other(IgnoredAny),
    }
    Ok(match Lenient::<T>::deserialize(deserializer)? {
        Lenient::Value(value) => Some(value),
        Lenient::Other(_) => None,
    })
}

/// Garde les parties décodables de `matchHistory` ; une entrée qui n'est pas un objet est ignorée.
fn games<'de, D>(deserializer: D) -> Result<Vec<OneTricksGame>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Entry {
        Game(OneTricksGame),
        Other(IgnoredAny),
    }
    let entries = Option::<Vec<Entry>>::deserialize(deserializer)?.unwrap_or_default();
    Ok(entries
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Game(game) => Some(game),
            Entry::Other(_) => None,
        })
        .collect())
}

/// `pageProps` de la page `OneTricks` d'un champion.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct OneTricksPage {
    /// Historique des dernières parties du champion (`matchHistory`).
    #[serde(default, rename = "matchHistory", deserialize_with = "games")]
    pub match_history: Vec<OneTricksGame>,
}

/// Une partie de `matchHistory`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct OneTricksGame {
    /// Rôle joué et écarts à 15 min (`gameRoles`).
    #[serde(default, rename = "gameRoles", deserialize_with = "lenient")]
    pub game_roles: Option<GameRoles>,
    /// Détail de la partie (`details`).
    #[serde(default, deserialize_with = "lenient")]
    pub details: Option<Details>,
}

/// `gameRoles` d'une partie.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct GameRoles {
    /// Poste du joueur au nommage d'`OneTricks` (`top`, `jungle`, `mid`, `bot`, `supp`).
    #[serde(default, rename = "playerRole", deserialize_with = "lenient")]
    pub player_role: Option<String>,
    /// Écart d'or à 15 min face à l'adversaire de lane.
    #[serde(default, deserialize_with = "lenient")]
    pub gd15: Option<f64>,
    /// Écart d'XP à 15 min face à l'adversaire de lane.
    #[serde(default, deserialize_with = "lenient")]
    pub exp15: Option<f64>,
}

/// `details` d'une partie.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Details {
    /// Durée de la partie en secondes (`gameDuration`).
    #[serde(default, rename = "gameDuration", deserialize_with = "lenient")]
    pub game_duration: Option<f64>,
    /// Kills de l'équipe du joueur (`teamKills`).
    #[serde(default, rename = "teamKills", deserialize_with = "lenient")]
    pub team_kills: Option<f64>,
    /// Statistiques du joueur (`playerData`).
    #[serde(default, rename = "playerData", deserialize_with = "lenient")]
    pub player_data: Option<PlayerData>,
}

/// `playerData` d'une partie.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct PlayerData {
    /// Statistiques de la partie.
    #[serde(default, deserialize_with = "lenient")]
    pub stats: Option<PlayerStats>,
}

/// `playerData.stats` d'une partie.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct PlayerStats {
    /// Sbires et monstres tués.
    #[serde(default, deserialize_with = "lenient")]
    pub cs: Option<f64>,
    /// Morts.
    #[serde(default, deserialize_with = "lenient")]
    pub deaths: Option<f64>,
    /// Kills.
    #[serde(default, deserialize_with = "lenient")]
    pub kills: Option<f64>,
    /// Assistances.
    #[serde(default, deserialize_with = "lenient")]
    pub assists: Option<f64>,
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn nommage_des_postes() {
        let names: Vec<&str> = Role::ALL.into_iter().map(onetricks_role).collect();
        assert_eq!(names, ["top", "jungle", "mid", "bot", "supp"]);
    }

    #[test]
    fn valeurs_inattendues_deviennent_none() {
        let page: OneTricksPage = serde_json::from_str(
            r#"{"matchHistory": [7, {"gameRoles": {"playerRole": "top", "gd15": "x", "exp15": null},
                "details": {"gameDuration": 600, "playerData": "x"}}, null]}"#,
        )
        .unwrap();
        assert_eq!(page.match_history.len(), 1);
        let roles = page.match_history[0].game_roles.as_ref().unwrap();
        assert_eq!(roles.player_role.as_deref(), Some("top"));
        assert_eq!((roles.gd15, roles.exp15), (None, None));
        let details = page.match_history[0].details.as_ref().unwrap();
        assert_eq!(details.game_duration, Some(600.0));
        assert!(details.player_data.is_none());
    }

    #[test]
    fn historique_absent_ou_nul() {
        for text in ["{}", r#"{"matchHistory": null}"#] {
            let page: OneTricksPage = serde_json::from_str(text).unwrap();
            assert!(page.match_history.is_empty());
        }
    }
}
