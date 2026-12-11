//! Impacts des parties capturées du joueur, calculés après coup (`winprob/pending.py`, SPEC-20
//! §5).

use ls_db::Db;
use ls_db::repo::coaching::{games_without_impact, replace_game_impacts};
use ls_db::repo::games::GameImpactRow;
use ls_domain::config::winprob::WINPROB_IMPACT_CONVENTION;
use serde_json::Value;

use crate::ModelError;
use crate::coaching::metrics::{Roles, participant_roles};
use crate::raw::{Eog, Game, Timeline};
use crate::winprob::impact::impacts;
use crate::winprob::model::WinModel;
use crate::winprob::report::impact_report;

/// Postes de la partie depuis l'écran de fin ; absent, illisible ou inexploitable : `None`, et
/// l'impact retombe sur la moyenne des adversaires (jamais d'erreur vers le Live Coach). Un écran
/// de fin qui n'est pas un objet est ignoré : les postes viennent alors de la partie seule.
#[must_use]
pub fn roles_of(game: &Game, raw_eog: Option<&str>) -> Option<Roles> {
    let eog = match raw_eog.filter(|text| !text.is_empty()) {
        None => None,
        Some(text) => match serde_json::from_str::<Value>(text).ok()? {
            value @ Value::Object(_) => Some(serde_json::from_value::<Eog>(value).ok()?),
            _ => None,
        },
    };
    Some(participant_roles(game, eog.as_ref()))
}

/// Calcule et range l'impact des parties sans impact, ou rangé sous une ancienne convention
/// d'attribution ; renvoie `(game_id, rapport)` de chacune.
///
/// Une partie au brut illisible ou sans événement est passée : elle ne doit pas bloquer les
/// suivantes. Le chargement du modèle (`data/winprob_model.json`) est à la charge de l'appelant.
///
/// # Errors
///
/// Erreur de lecture ou d'écriture de la base.
pub async fn compute_pending(
    db: &Db,
    model: &WinModel,
) -> Result<Vec<(i64, Vec<String>)>, ModelError> {
    let mut done = Vec::new();
    for g in games_without_impact(db, WINPROB_IMPACT_CONVENTION).await? {
        let (Ok(game), Ok(timeline)) = (
            serde_json::from_str::<Game>(&g.game),
            serde_json::from_str::<Timeline>(&g.timeline),
        ) else {
            continue;
        };
        let roles = roles_of(&game, g.eog.as_deref());
        let result = impacts(model, &game, &timeline, roles.as_ref());
        let lines = match g.participant_id.filter(|&pid| pid != 0) {
            Some(pid) => match impact_report(model, &game, &timeline, pid, &result) {
                Some(lines) => lines,
                None => continue,
            },
            None => Vec::new(),
        };
        if result.rows.is_empty() {
            continue;
        }
        let version = format!("{}+c{WINPROB_IMPACT_CONVENTION}", model.version());
        let rows: Vec<GameImpactRow> = result
            .rows
            .iter()
            .map(|r| GameImpactRow {
                game_id: g.game_id,
                participant_id: r.participant_id,
                event_ms: r.event_time_ms,
                event_type: r.event_type.clone(),
                delta_p: r.delta_p,
                model_version: version.clone(),
            })
            .collect();
        replace_game_impacts(db, g.game_id, &rows).await?;
        done.push((g.game_id, lines));
    }
    Ok(done)
}
