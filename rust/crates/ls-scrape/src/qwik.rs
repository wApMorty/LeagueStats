//! Décodage de la page de build Lolalytics : bloc `qwik/json` (état sérialisé de Qwik).
//!
//! L'état est un tableau `objs` ; une valeur qui désigne un autre objet est une chaîne `[0-9a-z]+`,
//! index base 36 dans `objs`. Seuls les chemins utiles sont résolus, jamais l'arbre entier.

use std::ops::RangeInclusive;
use std::str::FromStr;

use ls_domain::lolalytics::{BuildStats, Counts};
use ls_domain::{ChampionId, Role};
use serde_json::Value;

use crate::error::ScrapeError;

/// Ouverture du bloc d'état Qwik dans la page.
const QWIK_OPEN: &str = r#"<script type="qwik/json">"#;

/// Fragments de statistiques, publiés avec les runes.
const SHARD_IDS: RangeInclusive<i64> = 5000..=5999;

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

/// Décode les pick rates d'une page de build, générale (`versus` absent) ou d'un duel.
///
/// # Errors
///
/// `Decode` si le bloc `qwik/json` ou un champ attendu est absent ou inattendu, ou si la page n'est
/// pas celle de `champion` à `lane` contre `versus` au même poste.
pub fn parse_build_stats(
    html: &str,
    champion: ChampionId,
    lane: Role,
    versus: Option<ChampionId>,
) -> Result<BuildStats, ScrapeError> {
    let objs = &qwik_objs(html)?;
    let page = objs
        .iter()
        .find(|obj| obj.get("runes").is_some() && obj.get("startSet").is_some())
        .ok_or_else(|| ScrapeError::Decode("objet de build introuvable".to_string()))?;

    let header = field(objs, page, "header")?;
    let shown = ChampionId(number_u32(field(objs, header, "cid")?, "header.cid")?);
    let shown_lane = role_of(field(objs, header, "lane")?, "header.lane")?;
    let shown_versus = match header.get("vs") {
        Some(raw) => Some(ChampionId(number_u32(deref(objs, raw)?, "header.vs")?)),
        None => None,
    };
    if (shown, shown_lane, shown_versus) != (champion, lane, versus) {
        return Err(ScrapeError::Decode(format!(
            "page de {shown:?} {shown_lane} contre {shown_versus:?}, \
             attendue : {champion:?} {lane} contre {versus:?}"
        )));
    }

    if versus.is_some() {
        let versus_lane = role_of(field(objs, header, "vsLane")?, "header.vsLane")?;
        if versus_lane != lane {
            return Err(ScrapeError::Decode(format!(
                "duel contre {versus:?} au poste {versus_lane}, attendu : {lane}"
            )));
        }
    }

    let mut stats = BuildStats {
        champion,
        lane,
        versus,
        games: number_i64(field(objs, page, "n")?, "n")?,
        primary: Vec::new(),
        secondary: Vec::new(),
        shards: Vec::new(),
        flex_shards: Vec::new(),
        spells: options(objs, page, "spells", |v| ids(v)?.try_into().ok())?,
        skills: options(objs, page, "skillOrder", |v| Some(v.as_str()?.to_owned()))?,
        levels: options(objs, page, "skill15", |v| Some(v.as_i64()?.to_string()))?,
        starts: options(objs, page, "startSet", ids)?,
        boots: options(objs, page, "boots", Value::as_i64)?,
        items: [
            options(objs, page, "item1", Value::as_i64)?,
            options(objs, page, "item2", Value::as_i64)?,
            options(objs, page, "item3", Value::as_i64)?,
            options(objs, page, "item4", Value::as_i64)?,
            options_if_present(objs, page, "item5", Value::as_i64)?,
        ],
        cores: options(objs, page, "builtBootSet3", ids)?,
    };
    read_runes(objs, page, &mut stats)?;
    Ok(stats)
}

/// Runes et fragments de `runes.stats` : `{id: [[part, winrate, parties], …]}`. Une rune porte ses
/// parties en arbre principal, puis en arbre secondaire ; un fragment suffixé `f` est celui de la
/// rangée flexible.
fn read_runes(objs: &[Value], page: &Value, stats: &mut BuildStats) -> Result<(), ScrapeError> {
    let invalid = |id: &str| ScrapeError::Decode(format!("runes.stats : « {id} » inattendu"));
    let table = field(objs, field(objs, page, "runes")?, "stats")?
        .as_object()
        .ok_or_else(|| ScrapeError::Decode("runes.stats : objet attendu".to_string()))?;
    for (name, raw) in table {
        let (digits, flex) = match name.strip_suffix('f') {
            Some(digits) => (digits, true),
            None => (name.as_str(), false),
        };
        let id: i64 = digits.parse().map_err(|_| invalid(name))?;
        let uses = deref(objs, raw)?.as_array().ok_or_else(|| invalid(name))?;
        for (position, entry) in uses.iter().enumerate() {
            let games = games_at(&cells(objs, entry)?, 2, "runes.stats")?;
            let counts = match (SHARD_IDS.contains(&id), flex, position) {
                (true, false, 0) => &mut stats.shards,
                (true, true, 0) => &mut stats.flex_shards,
                (false, false, 0) => &mut stats.primary,
                (false, false, 1) => &mut stats.secondary,
                _ => return Err(invalid(name)),
            };
            if games > 0 {
                counts.push((id, games));
            }
        }
    }
    Ok(())
}

/// Comme [`options`], pour une clé que `LoLalytics` omet quand elle ne porte aucune donnée : absente, la
/// table n'a aucune ligne (le 5e objet d'un duel peu joué n'est pas sérialisé).
fn options_if_present<K>(
    objs: &[Value],
    page: &Value,
    key: &str,
    read: impl Fn(&Value) -> Option<K>,
) -> Result<Counts<K>, ScrapeError> {
    if page.get(key).is_none() {
        return Ok(Vec::new());
    }
    options(objs, page, key, read)
}

/// Table `key` de la page, une ligne `[option, winrate, part, parties, …]` par option ; `read` lit
/// l'option. Une option vide ou jamais prise est sautée.
fn options<K>(
    objs: &[Value],
    page: &Value,
    key: &str,
    read: impl Fn(&Value) -> Option<K>,
) -> Result<Counts<K>, ScrapeError> {
    let rows = field(objs, page, key)?
        .as_array()
        .ok_or_else(|| ScrapeError::Decode(format!("{key} : tableau attendu")))?;
    let mut counts = Vec::with_capacity(rows.len());
    for row in rows {
        let cells = cells(objs, row)?;
        let games = games_at(&cells, 3, key)?;
        let raw = cells[0];
        if games == 0 || raw.as_str().is_some_and(str::is_empty) {
            continue;
        }
        let option = read(raw)
            .ok_or_else(|| ScrapeError::Decode(format!("{key} : option inattendue, reçu {raw}")))?;
        counts.push((option, games));
    }
    Ok(counts)
}

/// Parties d'une ligne de pick rates, à la colonne `index`.
fn games_at(cells: &[&Value], index: usize, what: &str) -> Result<i64, ScrapeError> {
    let cell = cells
        .get(index)
        .ok_or_else(|| ScrapeError::Decode(format!("{what} : ligne trop courte")))?;
    number_i64(cell, what)
}

/// Identifiants joints par `_` (« `1054_2003` »), ou un seul.
fn ids(v: &Value) -> Option<Vec<i64>> {
    v.as_str()?.split('_').map(|id| id.parse().ok()).collect()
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
