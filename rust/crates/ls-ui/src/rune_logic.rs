//! Règles de l'éditeur de runes, sans DOM (`rune_logic.js`, SPEC-21 tâche 92).
//!
//! Une page est `{ primary, sub, keystone, rows: [3 ids], subs: [2 ids, la plus ancienne d'abord],
//! shards: [3 ids] }`, `styles` la liste de `/draft/runes` (rangée 0 : les runes majeures). Chaque
//! fonction rend une nouvelle page, jamais la même modifiée ; un choix hors de l'arbre rend la page telle
//! quelle.

use ls_domain::view::{RunePage, RuneStyle};

fn style(styles: &[RuneStyle], id: i64) -> Option<&RuneStyle> {
    styles.iter().find(|candidate| candidate.id == id)
}

/// La première rune de la rangée `row` d'un arbre.
fn first(tree: &RuneStyle, row: usize) -> Option<i64> {
    tree.slots.get(row)?.first().map(|rune| rune.id)
}

/// Rangée (0 à 3) d'une rune dans un arbre, `None` si elle n'y est pas.
pub(crate) fn rune_row(tree: &RuneStyle, rune: i64) -> Option<usize> {
    tree.slots
        .iter()
        .position(|slot| slot.iter().any(|candidate| candidate.id == rune))
}

/// Les premières runes des deux premières rangées : la sélection par défaut d'un arbre secondaire.
fn default_subs(tree: &RuneStyle) -> Option<Vec<i64>> {
    Some(vec![first(tree, 1)?, first(tree, 2)?])
}

/// Un autre arbre principal : sa rune majeure et ses rangées par défaut ; le secondaire passe à un autre
/// arbre s'il était celui-ci.
pub(crate) fn set_primary(styles: &[RuneStyle], page: &RunePage, id: i64) -> RunePage {
    if id == page.primary {
        return page.clone();
    }
    let Some(tree) = style(styles, id) else {
        return page.clone();
    };
    let sub = if page.sub == id {
        styles
            .iter()
            .find(|other| other.id != id)
            .map(|other| other.id)
    } else {
        Some(page.sub)
    };
    let (Some(sub), Some(keystone)) = (sub, first(tree, 0)) else {
        return page.clone();
    };
    let rows: Option<Vec<i64>> = (1..=3).map(|row| first(tree, row)).collect();
    let subs = if sub == page.sub {
        Some(page.subs.clone())
    } else {
        style(styles, sub).and_then(default_subs)
    };
    match (rows, subs) {
        (Some(rows), Some(subs)) => RunePage {
            primary: id,
            keystone,
            rows,
            sub,
            subs,
            ..page.clone()
        },
        _ => page.clone(),
    }
}

/// Un autre arbre secondaire : ses deux premières rangées ; jamais l'arbre principal.
pub(crate) fn set_sub(styles: &[RuneStyle], page: &RunePage, id: i64) -> RunePage {
    if id == page.sub || id == page.primary {
        return page.clone();
    }
    match style(styles, id).and_then(default_subs) {
        Some(subs) => RunePage {
            sub: id,
            subs,
            ..page.clone()
        },
        None => page.clone(),
    }
}

/// La rune majeure : une rune de la rangée 0 de l'arbre principal.
pub(crate) fn set_keystone(styles: &[RuneStyle], page: &RunePage, id: i64) -> RunePage {
    let in_row_0 = style(styles, page.primary).and_then(|tree| rune_row(tree, id)) == Some(0);
    if in_row_0 {
        RunePage {
            keystone: id,
            ..page.clone()
        }
    } else {
        page.clone()
    }
}

/// Une rune de la rangée `row` (0 à 2) de l'arbre principal.
pub(crate) fn set_row(styles: &[RuneStyle], page: &RunePage, row: usize, id: i64) -> RunePage {
    let Some(tree) = style(styles, page.primary) else {
        return page.clone();
    };
    if rune_row(tree, id) != Some(row + 1) || row >= page.rows.len() {
        return page.clone();
    }
    let mut rows = page.rows.clone();
    rows[row] = id;
    RunePage {
        rows,
        ..page.clone()
    }
}

/// Une rune de l'arbre secondaire : même rangée, elle remplace l'ancienne ; autre rangée, la plus
/// ancienne part.
pub(crate) fn set_sub_rune(styles: &[RuneStyle], page: &RunePage, id: i64) -> RunePage {
    let Some(tree) = style(styles, page.sub) else {
        return page.clone();
    };
    let Some(row) = rune_row(tree, id).filter(|row| *row >= 1) else {
        return page.clone();
    };
    if page.subs.contains(&id) || page.subs.len() != 2 {
        return page.clone();
    }
    let same = page
        .subs
        .iter()
        .position(|other| rune_row(tree, *other) == Some(row));
    let subs = match same {
        Some(index) => page
            .subs
            .iter()
            .enumerate()
            .map(|(i, other)| if i == index { id } else { *other })
            .collect(),
        None => vec![page.subs[1], id],
    };
    RunePage {
        subs,
        ..page.clone()
    }
}

/// Un fragment à la rangée `row` (0 à 2).
pub(crate) fn set_shard(page: &RunePage, row: usize, id: i64) -> RunePage {
    let mut shards = page.shards.clone();
    if let Some(shard) = shards.get_mut(row) {
        *shard = id;
    }
    RunePage {
        shards,
        ..page.clone()
    }
}

/// Les runes secondaires dans l'ordre des rangées (pour l'affichage).
pub(crate) fn subs_by_row(styles: &[RuneStyle], page: &RunePage) -> Vec<i64> {
    let mut subs = page.subs.clone();
    if let Some(tree) = style(styles, page.sub) {
        subs.sort_by_key(|rune| rune_row(tree, *rune));
    }
    subs
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_domain::view::Rune;
    use serde_json::Value;

    use super::*;

    /// Les arbres du LCU relevé, au format que le navigateur reçoit (`tests/test_client_draft.py`).
    fn styles() -> Vec<RuneStyle> {
        let raw: Vec<Value> = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/lcu_forms/styles.json"
        ))
        .unwrap();
        raw.iter()
            .map(|style| {
                let key = style["idName"].as_str().unwrap();
                RuneStyle {
                    id: style["id"].as_i64().unwrap(),
                    name: style["name"].as_str().unwrap().to_owned(),
                    icon: String::new(),
                    color: String::new(),
                    slots: style["slots"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .take(4)
                        .map(|slot| {
                            slot["perks"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .map(|id| Rune {
                                    id: id.as_i64().unwrap(),
                                    name: format!("Rune {id}"),
                                    icon: format!("perk-images/Styles/{key}/{id}.png"),
                                })
                                .collect()
                        })
                        .collect(),
                }
            })
            .collect()
    }

    /// La page de Jinx des tests Python : Précision / Inspiration.
    fn page() -> RunePage {
        RunePage {
            primary: 8000,
            sub: 8300,
            keystone: 8008,
            rows: vec![8009, 9103, 8017],
            subs: vec![8321, 8313],
            shards: vec![5005, 5008, 5011],
        }
    }

    fn tree(styles: &[RuneStyle], id: i64) -> &RuneStyle {
        style(styles, id).unwrap()
    }

    #[test]
    fn changer_d_arbre_principal_reprend_les_premieres_runes() {
        let styles = styles();
        let done = set_primary(&styles, &page(), 8100);
        let domination = tree(&styles, 8100);
        assert_eq!(done.primary, 8100);
        assert_eq!(Some(done.keystone), first(domination, 0));
        assert_eq!(
            done.rows,
            (1..=3)
                .map(|row| first(domination, row).unwrap())
                .collect::<Vec<_>>()
        );
        assert_eq!((done.sub, done.subs), (8300, page().subs));
    }

    #[test]
    fn arbre_principal_pris_au_secondaire_le_deplace_ailleurs() {
        let styles = styles();
        let done = set_primary(&styles, &page(), 8300);
        assert_eq!(done.primary, 8300);
        assert_ne!(done.sub, 8300);
        let sub_tree = tree(&styles, done.sub);
        let rows: Vec<_> = done
            .subs
            .iter()
            .map(|rune| rune_row(sub_tree, *rune))
            .collect();
        assert_eq!(rows, [Some(1), Some(2)]);
    }

    #[test]
    fn choisir_le_meme_arbre_ne_change_rien() {
        let styles = styles();
        let page = page();
        assert_eq!(set_primary(&styles, &page, 8000), page);
        assert_eq!(set_sub(&styles, &page, 8300), page);
        // Le secondaire ne peut pas être le principal.
        assert_eq!(set_sub(&styles, &page, 8000), page);
    }

    #[test]
    fn rune_majeure_et_rangees_restent_dans_leur_arbre() {
        let styles = styles();
        let page = page();
        assert_eq!(set_keystone(&styles, &page, 8010).keystone, 8010);
        // 9111 n'est pas une rune majeure.
        assert_eq!(set_keystone(&styles, &page, 9111), page);
        assert_eq!(set_row(&styles, &page, 0, 9101).rows[0], 9101);
        // 8014 est de la rangée 3.
        assert_eq!(set_row(&styles, &page, 0, 8014), page);
    }

    #[test]
    fn troisieme_rangee_secondaire_remplace_la_plus_ancienne() {
        // subs = [8321 (rangée 1), 8313 (rangée 2)] ; la rangée 3 (8347) chasse la plus ancienne (8321).
        let styles = styles();
        let page = RunePage {
            subs: vec![8321, 8313],
            ..page()
        };
        let done = set_sub_rune(&styles, &page, 8347);
        assert_eq!(done.subs, [8313, 8347]);
        assert_eq!(subs_by_row(&styles, &done), [8313, 8347]);
    }

    #[test]
    fn meme_rangee_secondaire_remplace_la_rune_de_cette_rangee() {
        let styles = styles();
        let page = RunePage {
            subs: vec![8321, 8313],
            ..page()
        };
        let mut subs = set_sub_rune(&styles, &page, 8306).subs;
        subs.sort_unstable();
        assert_eq!(subs, [8306, 8313]);
    }

    #[test]
    fn rune_secondaire_deja_choisie_ou_hors_arbre_ignoree() {
        let styles = styles();
        let page = page();
        assert_eq!(set_sub_rune(&styles, &page, 8321), page);
        assert_eq!(set_sub_rune(&styles, &page, 8010), page);
    }

    #[test]
    fn changer_d_arbre_secondaire_remet_les_deux_premieres_rangees() {
        let styles = styles();
        let done = set_sub(&styles, &page(), 8200);
        let sorcery = tree(&styles, 8200);
        assert_eq!(done.sub, 8200);
        assert_eq!(
            done.subs,
            [first(sorcery, 1).unwrap(), first(sorcery, 2).unwrap()]
        );
    }

    #[test]
    fn fragment_par_rangee() {
        assert_eq!(set_shard(&page(), 1, 5010).shards, [5005, 5010, 5011]);
    }

    #[test]
    fn un_arbre_inconnu_ne_change_rien() {
        let styles = styles();
        let page = page();
        assert_eq!(set_primary(&styles, &page, 1), page);
        assert_eq!(set_sub(&styles, &page, 1), page);
    }
}
