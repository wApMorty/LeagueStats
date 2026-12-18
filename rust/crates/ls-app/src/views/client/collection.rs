//! Écran Collection (`champions_view`, `runes_view` et `items_view` de `src/client/collection.py`) :
//! champions possédés, pages de runes, sets d'objets, lus dans le client. Lecture seule ; une seule vue est
//! lue à la fois (`?vue=`).

use ls_domain::view::{
    CollectionChip, CollectionView, ItemSetCard, OwnedChampion, RunePageCard, SetBlock, SetChampion,
};
use serde_json::Value;

use super::super::Champions;
use super::super::queue::truthy;
use super::super::text::{date_fr, plural};
use super::{digits, field, int, list, text, text_or_null};

/// Les trois vues, `(clé de l'adresse, libellé)` (`VIEWS`).
pub const VIEWS: [(&str, &str); 3] = [
    ("champions", "Champions"),
    ("runes", "Pages de runes"),
    ("objets", "Sets d'objets"),
];

/// Les classes de champions, `(clé du client, libellé)` (`ROLES`).
const ROLES: [(&str, &str); 6] = [
    ("assassin", "Assassin"),
    ("fighter", "Combattant"),
    ("mage", "Mage"),
    ("marksman", "Tireur"),
    ("support", "Support"),
    ("tank", "Tank"),
];

/// Préfixe sous lequel le client sert les images de runes ; Data Dragon les a sous le même chemin relatif.
const PERK_PREFIX: &str = "/lol-game-data/assets/v1/";

fn tabs(active: &str) -> Vec<CollectionChip> {
    VIEWS
        .iter()
        .map(|(key, label)| CollectionChip {
            key: (*key).to_owned(),
            label: (*label).to_owned(),
            active: *key == active,
        })
        .collect()
}

/// Une vue demandée par l'adresse ; `champions` à défaut.
#[must_use]
pub fn chosen_view(view: Option<&str>) -> &'static str {
    VIEWS
        .iter()
        .find(|(key, _)| Some(*key) == view)
        .map_or(VIEWS[0].0, |(key, _)| key)
}

/// Les champions possédés par ordre alphabétique, filtrés par `role` (clé du client) s'il en est un.
#[must_use]
pub fn champions_view(
    owned: &[Value],
    role: Option<&str>,
    champions: &Champions,
) -> Option<CollectionView> {
    let role = role.filter(|role| ROLES.iter().any(|(key, _)| key == role));
    let mut ordered = Vec::new();
    for champion in owned {
        ordered.push((ls_model::casefold(text(champion, "name")?), champion));
    }
    ordered.sort_by(|a, b| a.0.cmp(&b.0));
    let mut shown = Vec::new();
    for (_, champion) in ordered {
        if let Some(role) = role
            && !list(champion, "roles")?
                .iter()
                .any(|r| r.as_str() == Some(role))
        {
            continue;
        }
        let classes = list(champion, "roles")?
            .iter()
            .filter_map(Value::as_str)
            .filter_map(|r| ROLES.iter().find(|(key, _)| *key == r))
            .map(|(_, label)| (*label).to_owned())
            .collect();
        let free = field(champion, "freeToPlay").is_some_and(truthy)
            && !field(field(champion, "ownership")?, "owned").is_some_and(truthy);
        let id = int(champion, "id")?;
        shown.push(OwnedChampion {
            name: text(champion, "name")?.to_owned(),
            portrait: champions.image(id),
            roles: classes,
            free,
        });
    }
    Some(CollectionView::Champions {
        tabs: tabs("champions"),
        role: role.map(str::to_owned),
        roles: ROLES
            .iter()
            .map(|(key, label)| CollectionChip {
                key: (*key).to_owned(),
                label: (*label).to_owned(),
                active: Some(*key) == role,
            })
            .collect(),
        summary: format!(
            "{} sur {} possédés",
            plural(shown.len(), "champion"),
            owned.len()
        ),
        champions: shown,
    })
}

/// `/assets/perk/…` d'un chemin d'image du client ; `None` hors du motif
/// `perk-images/(segment/)*segment.png` (segments de lettres, chiffres, `_` et `-`).
fn perk_icon(path: &str) -> Option<String> {
    let relative = path.strip_prefix(PERK_PREFIX)?;
    let stem = relative
        .strip_prefix("perk-images/")?
        .strip_suffix(".png")?;
    let valid = stem.split('/').all(|segment| {
        !segment.is_empty()
            && segment
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    });
    valid.then(|| format!("/assets/perk/{relative}"))
}

/// Les pages de runes, la page active d'abord.
#[must_use]
pub fn runes_view(pages: &[Value]) -> Option<CollectionView> {
    let mut ordered = Vec::new();
    for page in pages {
        ordered.push((
            !truthy(field(page, "isActive")?),
            ls_model::casefold(text(page, "name")?),
            page,
        ));
    }
    ordered.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let mut cards = Vec::new();
    for (_, _, page) in ordered {
        let keystone = field(page, "pageKeystone")?;
        cards.push(RunePageCard {
            name: text(page, "name")?.to_owned(),
            active: truthy(field(page, "isActive")?),
            valid: truthy(field(page, "isValid")?),
            keystone: text(keystone, "name")?.to_owned(),
            icon: perk_icon(text_or_null(keystone, "iconPath")?),
            primary: text(page, "primaryStyleName")?.to_owned(),
            secondary: text(page, "secondaryStyleName")?.to_owned(),
            modified: date_fr(int(page, "lastModified")?.div_euclid(1000)),
        });
    }
    Some(CollectionView::Runes {
        tabs: tabs("runes"),
        summary: format!("{} de runes", plural(pages.len(), "page")),
        pages: cards,
    })
}

/// Les sets d'objets du compte : titre, champions associés, blocs et objets.
#[must_use]
pub fn items_view(item_sets: &Value, champions: &Champions) -> Option<CollectionView> {
    let mut sets = Vec::new();
    for entry in list(item_sets, "itemSets")? {
        let mut blocks = Vec::new();
        for block in list(entry, "blocks")? {
            let mut items = Vec::new();
            for item in list(block, "items")? {
                if let Some(id) = digits(field(item, "id")?) {
                    items.push(id);
                }
            }
            blocks.push(SetBlock {
                kind: text(block, "type")?.to_owned(),
                items,
            });
        }
        let mut associated = Vec::new();
        for champion in list(entry, "associatedChampions")? {
            let id = champion.as_i64()?;
            associated.push(SetChampion {
                name: champions.name(id),
                portrait: champions.image(id),
            });
        }
        sets.push(ItemSetCard {
            title: text(entry, "title")?.to_owned(),
            champions: associated,
            count: blocks.iter().map(|block| block.items.len()).sum(),
            blocks,
        });
    }
    Some(CollectionView::Objets {
        tabs: tabs("objets"),
        summary: format!("{} d'objets", plural(sets.len(), "set")),
        sets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seuls_les_chemins_de_runes_du_client_donnent_une_icone() {
        let ok =
            "/lol-game-data/assets/v1/perk-images/Styles/Domination/Electrocute/Electrocute.png";
        assert_eq!(
            perk_icon(ok).as_deref(),
            Some("/assets/perk/perk-images/Styles/Domination/Electrocute/Electrocute.png")
        );
        for bad in [
            "",
            "/lol-game-data/assets/v1/perk-images/.png",
            "/lol-game-data/assets/v1/perk-images/a//b.png",
            "/lol-game-data/assets/v1/champion-icons/1.png",
            "/lol-game-data/assets/v1/perk-images/a b.png",
            "/lol-game-data/assets/v1/perk-images/a.jpg",
        ] {
            assert_eq!(perk_icon(bad), None, "{bad}");
        }
    }

    #[test]
    fn une_vue_inconnue_ouvre_les_champions() {
        assert_eq!(chosen_view(Some("runes")), "runes");
        assert_eq!(chosen_view(Some("x")), "champions");
        assert_eq!(chosen_view(None), "champions");
    }
}
