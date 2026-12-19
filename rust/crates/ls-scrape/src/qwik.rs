//! Décodage de la page de build Lolalytics : bloc `qwik/json` (état sérialisé de Qwik).
//!
//! L'état est un tableau `objs` ; une valeur qui désigne un autre objet est une chaîne `[0-9a-z]+`,
//! index base 36 dans `objs`. Seuls les chemins utiles sont résolus, jamais l'arbre entier.

use std::str::FromStr;

use ls_domain::{ChampionId, Role};
use serde_json::Value;

use crate::error::ScrapeError;

/// Ouverture du bloc d'état Qwik dans la page.
const QWIK_OPEN: &str = r#"<script type="qwik/json">"#;

/// Fermeture de la balise `<script>`.
const SCRIPT_CLOSE: &str = "</script>";

/// Une ligne de statistiques d'un champion (matchup ou synergie), telle qu'affichée par la page.
#[derive(Debug, Clone, PartialEq)]
pub struct Stat {
    /// Identifiant numérique du champion adverse ou allié.
    pub id: ChampionId,
    /// Taux de victoire (en %).
    pub winrate: f64,
    /// Écart du taux de victoire au premier niveau de référence.
    pub delta1: f64,
    /// Écart du taux de victoire au second niveau de référence.
    pub delta2: f64,
    /// Taux de pick (en %).
    pub pickrate: f64,
    /// Nombre de parties.
    pub games: i64,
}

/// Page de build décodée : identité du champion, parts par poste et matchups par poste adverse.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildPage {
    /// Identifiant numérique du champion (`header.cid`).
    pub champion_id: ChampionId,
    /// Poste affiché par la page (`header.lane`).
    pub lane: Role,
    /// Poste par défaut de la page (`header.defaultLane`).
    pub default_lane: Role,
    /// Part de chacun des cinq postes (`nav.lanes`), dans l'ordre `Role::ALL`.
    pub lane_shares: Vec<(Role, f64)>,
    /// Matchups par poste adverse (`enemy.<poste>`), dans l'ordre `Role::ALL`.
    pub enemies: [Vec<Stat>; 5],
}

/// Position des colonnes d'un tableau de statistiques, lues par leur nom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Columns {
    /// Colonne `id`.
    pub(crate) id: usize,
    /// Colonne `wr`.
    pub(crate) wr: usize,
    /// Colonne `d1`.
    pub(crate) d1: usize,
    /// Colonne `d2`.
    pub(crate) d2: usize,
    /// Colonne `pr`.
    pub(crate) pr: usize,
    /// Colonne `n`.
    pub(crate) n: usize,
}

/// Décode une page de build Lolalytics.
///
/// # Errors
///
/// `Decode` si le bloc `qwik/json` est absent ou invalide, si l'objet de page manque, ou si un
/// champ attendu (poste, colonne, référence) est absent ou inattendu.
pub fn parse_build_page(html: &str) -> Result<BuildPage, ScrapeError> {
    let objs = &qwik_objs(html)?;

    let page = objs
        .iter()
        .find(|obj| obj.get("enemy").is_some() && obj.get("enemy_h").is_some())
        .ok_or_else(|| ScrapeError::Decode("objet de page introuvable".to_string()))?;

    let header = field(objs, page, "header")?;
    let champion_id = number_u32(field(objs, header, "cid")?, "header.cid")?;
    let lane = role_of(field(objs, header, "lane")?, "header.lane")?;
    let default_lane = role_of(field(objs, header, "defaultLane")?, "header.defaultLane")?;

    let nav = field(objs, page, "nav")?;
    let lanes = field(objs, nav, "lanes")?;
    let mut lane_shares = Vec::with_capacity(Role::ALL.len());
    for role in Role::ALL {
        let share = number_f64(field(objs, lanes, role.as_str())?, "nav.lanes")?;
        lane_shares.push((role, share));
    }

    let header_names = strings(objs, field(objs, page, "enemy_h")?)?;
    let columns = columns(&header_names)?;
    let enemy = field(objs, page, "enemy")?;
    let mut enemies: [Vec<Stat>; 5] = Default::default();
    for (slot, role) in enemies.iter_mut().zip(Role::ALL) {
        let Some(rows) = enemy.get(role.as_str()) else {
            continue;
        };
        for row in deref(objs, rows)?
            .as_array()
            .ok_or_else(|| ScrapeError::Decode(format!("enemy.{role} : tableau attendu")))?
        {
            let cells = cells(objs, row)?;
            slot.push(stat(&cells, &columns)?);
        }
    }

    Ok(BuildPage {
        champion_id: ChampionId(champion_id),
        lane,
        default_lane,
        lane_shares,
        enemies,
    })
}

/// Tableau `objs` de l'état Qwik de la page.
fn qwik_objs(html: &str) -> Result<Vec<Value>, ScrapeError> {
    let mut state: Value = serde_json::from_str(qwik_block(html)?)
        .map_err(|e| ScrapeError::Decode(format!("bloc qwik/json : {e}")))?;
    match state.get_mut("objs").map(Value::take) {
        Some(Value::Array(objs)) => Ok(objs),
        _ => Err(ScrapeError::Decode("bloc qwik/json sans objs".to_string())),
    }
}

/// Extrait le contenu du bloc `qwik/json`, entre sa balise d'ouverture et le `</script>` suivant.
fn qwik_block(html: &str) -> Result<&str, ScrapeError> {
    let start = html
        .find(QWIK_OPEN)
        .ok_or_else(|| ScrapeError::Decode("bloc qwik/json absent".to_string()))?
        + QWIK_OPEN.len();
    let rest = &html[start..];
    let end = rest
        .find(SCRIPT_CLOSE)
        .ok_or_else(|| ScrapeError::Decode("bloc qwik/json non fermé".to_string()))?;
    Ok(&rest[..end])
}

/// Résout une référence Qwik (chaîne `[0-9a-z]+`, index base 36 dans `objs`).
fn deref<'a>(objs: &'a [Value], v: &Value) -> Result<&'a Value, ScrapeError> {
    let reference = v
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
        })
        .ok_or_else(|| ScrapeError::Decode(format!("référence Qwik invalide : {v}")))?;
    let index = usize::from_str_radix(reference, 36)
        .map_err(|_| ScrapeError::Decode(format!("référence Qwik invalide : {v}")))?;
    objs.get(index)
        .ok_or_else(|| ScrapeError::Decode(format!("référence Qwik hors de objs : {v}")))
}

/// Champ `key` d'un objet, résolu.
fn field<'a>(objs: &'a [Value], obj: &Value, key: &str) -> Result<&'a Value, ScrapeError> {
    let raw = obj
        .get(key)
        .ok_or_else(|| ScrapeError::Decode(format!("champ « {key} » absent")))?;
    deref(objs, raw)
}

/// Chaînes d'un tableau déjà résolu, dont chaque membre est une référence.
fn strings(objs: &[Value], resolved: &Value) -> Result<Vec<String>, ScrapeError> {
    resolved
        .as_array()
        .ok_or_else(|| ScrapeError::Decode("tableau attendu".to_string()))?
        .iter()
        .map(|item| {
            deref(objs, item)?
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| ScrapeError::Decode(format!("chaîne attendue : {item}")))
        })
        .collect()
}

/// Cellules d'une ligne : tableau de références, chacune résolue.
fn cells<'a>(objs: &'a [Value], row: &Value) -> Result<Vec<&'a Value>, ScrapeError> {
    deref(objs, row)?
        .as_array()
        .ok_or_else(|| ScrapeError::Decode("ligne de statistiques : tableau attendu".to_string()))?
        .iter()
        .map(|cell| deref(objs, cell))
        .collect()
}

/// Lit une ligne de statistiques selon les positions de `columns`.
fn stat(cells: &[&Value], columns: &Columns) -> Result<Stat, ScrapeError> {
    let at = |index: usize| {
        cells
            .get(index)
            .copied()
            .ok_or_else(|| ScrapeError::Decode("ligne de statistiques trop courte".to_string()))
    };
    Ok(Stat {
        id: ChampionId(number_u32(at(columns.id)?, "id")?),
        winrate: number_f64(at(columns.wr)?, "wr")?,
        delta1: number_f64(at(columns.d1)?, "d1")?,
        delta2: number_f64(at(columns.d2)?, "d2")?,
        pickrate: number_f64(at(columns.pr)?, "pr")?,
        games: number_i64(at(columns.n)?, "n")?,
    })
}

/// Position des colonnes `id`, `wr`, `d1`, `d2`, `pr`, `n` dans un tableau de statistiques.
///
/// Réutilisé par le décodage des équipes. Une colonne absente est nommée dans l'erreur.
pub(crate) fn columns(header: &[String]) -> Result<Columns, ScrapeError> {
    let position = |name: &str| {
        header
            .iter()
            .position(|column| column == name)
            .ok_or_else(|| ScrapeError::Decode(format!("colonne « {name} » absente")))
    };
    Ok(Columns {
        id: position("id")?,
        wr: position("wr")?,
        d1: position("d1")?,
        d2: position("d2")?,
        pr: position("pr")?,
        n: position("n")?,
    })
}

/// Poste d'une valeur résolue en chaîne.
fn role_of(v: &Value, what: &str) -> Result<Role, ScrapeError> {
    v.as_str()
        .ok_or_else(|| ScrapeError::Decode(format!("{what} : chaîne attendue, reçu {v}")))
        .and_then(|s| Role::from_str(s).map_err(|e| ScrapeError::Decode(format!("{what} : {e}"))))
}

fn number_f64(v: &Value, what: &str) -> Result<f64, ScrapeError> {
    v.as_f64()
        .ok_or_else(|| ScrapeError::Decode(format!("{what} : nombre attendu, reçu {v}")))
}

fn number_i64(v: &Value, what: &str) -> Result<i64, ScrapeError> {
    v.as_i64()
        .ok_or_else(|| ScrapeError::Decode(format!("{what} : entier attendu, reçu {v}")))
}

fn number_u32(v: &Value, what: &str) -> Result<u32, ScrapeError> {
    v.as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| ScrapeError::Decode(format!("{what} : entier attendu, reçu {v}")))
}
