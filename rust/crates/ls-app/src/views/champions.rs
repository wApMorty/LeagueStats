//! Les champions que dessinent les écrans : leur nom et leur portrait par identifiant Riot (`Champions`
//! de `draft_view.py`). Les noms sont ceux de Data Dragon en français ; sans réseau ni cache, ceux de la
//! base.

use std::collections::HashMap;

use ls_db::Db;
use ls_db::repo::reference::list_champions;

use crate::assets::Assets;

/// Les champions par identifiant Riot : id de leur portrait et nom affiché.
#[derive(Debug, Clone, Default)]
pub struct Champions(HashMap<i64, (String, String)>);

impl Champions {
    /// Depuis les triplets `(identifiant Riot, id Data Dragon, nom)`.
    pub fn new(rows: impl IntoIterator<Item = (i64, String, String)>) -> Self {
        Self(
            rows.into_iter()
                .map(|(key, ddragon, name)| (key, (ddragon, name)))
                .collect(),
        )
    }

    /// Le nom affiché ; « Champion 123 » si Data Dragon ne connaît pas le champion.
    #[must_use]
    pub fn name(&self, champion: i64) -> String {
        self.known_name(champion)
            .map_or_else(|| format!("Champion {champion}"), str::to_owned)
    }

    /// Le nom affiché, `None` si le champion est inconnu.
    #[must_use]
    pub fn known_name(&self, champion: i64) -> Option<&str> {
        self.0.get(&champion).map(|(_, name)| name.as_str())
    }

    /// L'id du portrait (`Ahri`, `MonkeyKing`) ; `None` si le champion est inconnu.
    #[must_use]
    pub fn ddragon_id(&self, champion: i64) -> Option<&str> {
        self.0.get(&champion).map(|(ddragon, _)| ddragon.as_str())
    }

    /// Le portrait, `/assets/champion/Ahri.png` ; `None` si Data Dragon ne connaît pas le champion.
    #[must_use]
    pub fn image(&self, champion: i64) -> Option<String> {
        self.ddragon_id(champion)
            .map(|ddragon| format!("/assets/champion/{ddragon}.png"))
    }

    /// Les champions de Data Dragon (français) ; à défaut, ceux de la base : l'écran garde ses noms et
    /// ses portraits sans réseau.
    pub(crate) async fn load(db: &Db, assets: &Assets) -> Self {
        if let Some(champions) = assets.champions().await {
            return Self::new(champions.iter().cloned());
        }
        match list_champions(db).await {
            Ok(rows) => Self::new(rows.into_iter().map(|row| (row.id, row.slug, row.name))),
            Err(error) => {
                tracing::warn!("[ALERTE] Champions non lus ({error})");
                Self::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_champion_inconnu_n_a_ni_portrait_ni_nom() {
        let champions = Champions::new([(62, "MonkeyKing".to_owned(), "Wukong".to_owned())]);
        assert_eq!(champions.name(62), "Wukong");
        assert_eq!(
            champions.image(62).as_deref(),
            Some("/assets/champion/MonkeyKing.png")
        );
        assert_eq!(champions.ddragon_id(62), Some("MonkeyKing"));
        assert_eq!(champions.name(7), "Champion 7");
        assert_eq!((champions.image(7), champions.known_name(7)), (None, None));
    }
}
