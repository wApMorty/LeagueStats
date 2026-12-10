//! Décodage de l'API `build-team` : coéquipiers d'un champion, par poste allié.
//!
//! JSON simple (pas d'état Qwik) : `team_h` nomme les colonnes, `team` range une liste de lignes
//! `[id, wr, d1, d2, pr, n]` par poste allié. Le poste du champion n'y figure pas.

use std::str::FromStr;

use ls_domain::{ChampionId, Role};
use serde_json::Value;

use crate::error::ScrapeError;
use crate::qwik::{Columns, Stat, columns};

/// Coéquipiers par poste allié, dans l'ordre `Role::ALL` (un poste absent donne une liste vide).
///
/// # Errors
///
/// `Decode` si la réponse n'est pas valide (`response.valid` faux ou absent), si `team_h` ou une
/// colonne manque, si une clé de poste est inconnue, ou si une ligne n'est pas décodable.
pub fn parse_team(json: &str) -> Result<[Vec<Stat>; 5], ScrapeError> {
    let body: Value =
        serde_json::from_str(json).map_err(|e| ScrapeError::Decode(format!("build-team : {e}")))?;

    let valid = body
        .get("response")
        .and_then(|response| response.get("valid"))
        .and_then(Value::as_bool);
    if valid != Some(true) {
        return Err(ScrapeError::Decode(
            "build-team : réponse invalide (response.valid)".to_string(),
        ));
    }

    let header = body
        .get("team_h")
        .and_then(Value::as_array)
        .ok_or_else(|| ScrapeError::Decode("build-team : team_h absent".to_string()))?
        .iter()
        .map(|name| {
            name.as_str().map(str::to_owned).ok_or_else(|| {
                ScrapeError::Decode(format!("team_h : chaîne attendue, reçu {name}"))
            })
        })
        .collect::<Result<Vec<String>, ScrapeError>>()?;
    let cols = columns(&header)?;

    let team = body
        .get("team")
        .and_then(Value::as_object)
        .ok_or_else(|| ScrapeError::Decode("build-team : team absent".to_string()))?;
    for key in team.keys() {
        Role::from_str(key).map_err(|e| ScrapeError::Decode(format!("build-team, team : {e}")))?;
    }

    let mut out: [Vec<Stat>; 5] = Default::default();
    for (slot, role) in out.iter_mut().zip(Role::ALL) {
        let Some(rows) = team.get(role.as_str()) else {
            continue;
        };
        for row in rows
            .as_array()
            .ok_or_else(|| ScrapeError::Decode(format!("team.{role} : tableau attendu")))?
        {
            slot.push(row_stat(row, &cols)?);
        }
    }
    Ok(out)
}

/// Lit une ligne `[id, wr, d1, d2, pr, n]` selon les positions de `cols`.
fn row_stat(row: &Value, cols: &Columns) -> Result<Stat, ScrapeError> {
    let cells = row
        .as_array()
        .ok_or_else(|| ScrapeError::Decode("ligne build-team : tableau attendu".to_string()))?;
    let at = |index: usize| {
        cells
            .get(index)
            .ok_or_else(|| ScrapeError::Decode("ligne build-team trop courte".to_string()))
    };
    Ok(Stat {
        id: ChampionId(number_u32(at(cols.id)?, "id")?),
        winrate: number_f64(at(cols.wr)?, "wr")?,
        delta1: number_f64(at(cols.d1)?, "d1")?,
        delta2: number_f64(at(cols.d2)?, "d2")?,
        pickrate: number_f64(at(cols.pr)?, "pr")?,
        games: number_i64(at(cols.n)?, "n")?,
    })
}

fn number_f64(v: &Value, what: &str) -> Result<f64, ScrapeError> {
    v.as_f64().ok_or_else(|| {
        ScrapeError::Decode(format!("build-team, {what} : nombre attendu, reçu {v}"))
    })
}

fn number_i64(v: &Value, what: &str) -> Result<i64, ScrapeError> {
    v.as_i64().ok_or_else(|| {
        ScrapeError::Decode(format!("build-team, {what} : entier attendu, reçu {v}"))
    })
}

fn number_u32(v: &Value, what: &str) -> Result<u32, ScrapeError> {
    v.as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| {
            ScrapeError::Decode(format!("build-team, {what} : entier attendu, reçu {v}"))
        })
}
