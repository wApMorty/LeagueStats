//! Décodage des réponses `DDragon` : version courante et référentiel des champions.

use ls_db::repo::reference::ChampionRow;
use serde::Deserialize;

use crate::error::ScrapeError;

/// Racine de `champion.json` : seul le dictionnaire `data` nous intéresse.
#[derive(Deserialize)]
struct ChampionFile {
    data: std::collections::HashMap<String, ChampionEntry>,
}

/// Entrée d'un champion dans `champion.json`.
#[derive(Deserialize)]
struct ChampionEntry {
    id: String,
    key: String,
    title: String,
}

/// Renvoie la première version de `versions.json` (la plus récente).
///
/// # Errors
///
/// `Decode` si le JSON est invalide ou si la liste est vide.
pub fn parse_versions(json: &str) -> Result<String, ScrapeError> {
    let versions: Vec<String> = serde_json::from_str(json)
        .map_err(|e| ScrapeError::Decode(format!("versions.json : {e}")))?;
    versions
        .into_iter()
        .next()
        .ok_or_else(|| ScrapeError::Decode("versions.json : liste vide".to_string()))
}

/// Décode `champion.json` en lignes du référentiel, triées par `id`.
///
/// `slug` et `name` valent l'identifiant `DDragon` (décision SPEC-63 §2). `id` est la clé numérique.
///
/// # Errors
///
/// `Decode` si le JSON est invalide, si `data` manque, ou si une clé n'est pas numérique.
pub fn parse_ddragon(json: &str) -> Result<Vec<ChampionRow>, ScrapeError> {
    let file: ChampionFile = serde_json::from_str(json)
        .map_err(|e| ScrapeError::Decode(format!("champion.json : {e}")))?;
    let mut rows = Vec::with_capacity(file.data.len());
    for entry in file.data.into_values() {
        let id = entry.key.parse::<i64>().map_err(|_| {
            ScrapeError::Decode(format!(
                "champion {} : clé non numérique « {} »",
                entry.id, entry.key
            ))
        })?;
        rows.push(ChampionRow {
            id,
            slug: entry.id.clone(),
            name: entry.id,
            title: Some(entry.title),
        });
    }
    rows.sort_by_key(|row| row.id);
    Ok(rows)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const CHAMPIONS: &str = r#"{"type":"champion","data":{
        "Jayce":{"id":"Jayce","key":"126","name":"Jayce","title":"the Defender of Tomorrow"},
        "MonkeyKing":{"id":"MonkeyKing","key":"62","name":"Wukong","title":"the Monkey King"},
        "Malphite":{"id":"Malphite","key":"54","name":"Malphite","title":"Shard of the Monolith"}
    }}"#;

    #[test]
    fn parse_ddragon_trie_par_id_et_prend_l_id_ddragon() {
        let rows = parse_ddragon(CHAMPIONS).unwrap();
        let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![54, 62, 126]);
        let wukong = &rows[1];
        assert_eq!(wukong.slug, "MonkeyKing");
        assert_eq!(wukong.name, "MonkeyKing");
        assert_eq!(wukong.title.as_deref(), Some("the Monkey King"));
    }

    #[test]
    fn parse_ddragon_cle_non_numerique_nomme_le_champion() {
        let json = r#"{"data":{"Bad":{"id":"Bad","key":"x1","name":"Bad","title":"t"}}}"#;
        let err = parse_ddragon(json).unwrap_err().to_string();
        assert!(err.contains("Bad") && err.contains("x1"), "{err}");
    }

    #[test]
    fn parse_ddragon_sans_data_est_une_erreur_de_decodage() {
        assert!(matches!(parse_ddragon("{}"), Err(ScrapeError::Decode(_))));
    }

    #[test]
    fn parse_versions_prend_le_premier_element() {
        assert_eq!(
            parse_versions(r#"["14.24.1","14.23.1"]"#).unwrap(),
            "14.24.1"
        );
    }

    #[test]
    fn parse_versions_tableau_vide_est_une_erreur() {
        assert!(matches!(parse_versions("[]"), Err(ScrapeError::Decode(_))));
    }
}
