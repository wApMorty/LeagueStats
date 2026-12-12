//! Vues des écrans : le back calcule ce que l'écran affiche (textes formatés, adresses d'images), le
//! front le dessine. Les types sont ceux de [`ls_domain::view`], aux noms de champs des dictionnaires du
//! client Python (`src/client/*.py`), qui est l'oracle des sondes de parité.

pub mod charts;
pub mod home;
pub mod text;

use std::collections::HashMap;

/// Les champions de Data Dragon par identifiant Riot : id de leur portrait et nom affiché
/// (`Champions` de `draft_view.py`).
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
        self.0
            .get(&champion)
            .map_or_else(|| format!("Champion {champion}"), |(_, name)| name.clone())
    }

    /// Le portrait, `/assets/champion/Ahri.png` ; `None` si Data Dragon ne connaît pas le champion.
    #[must_use]
    pub fn image(&self, champion: i64) -> Option<String> {
        self.0
            .get(&champion)
            .map(|(ddragon, _)| format!("/assets/champion/{ddragon}.png"))
    }
}
