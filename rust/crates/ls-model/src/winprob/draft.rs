//! A priori de draft de la win chance (`winprob/draft.py`, SPEC-33 §7, ADR-004).
//!
//! Le logit de draft (`GameEvaluator::team_logit`, point de vue bleu) entre dans le modèle comme
//! une variable d'état, `draft`, constante sur la partie. Elle vaut 0 quand la draft n'est pas
//! connue : pas de postes incomplets, autre file, base illisible. La win chance retombe alors sur
//! l'état de partie seul. `impact` ne la renseigne pas : un impact mesure ce qu'un événement
//! change, pas la draft.
//!
//! Le chargement de l'évaluateur et son cache par date de fichier (`reader`) restent à l'appelant
//! (phases 4 et 5) : ici l'évaluateur est passé en argument.

use ls_domain::config::analysis::BACKTEST_QUEUE_IDS;
use ls_domain::{ChampionId, Role};

use crate::coaching::metrics::{Roles, eog_position, participant_roles};
use crate::game_eval::{GameEvaluator, Placed};
use crate::raw::Game;
use crate::winprob::live::LiveData;
use crate::winprob::state::{BLUE, RED};

/// Préfixe du `rawChampionName` de la Live Client API.
pub const RAW_CHAMPION_PREFIX: &str = "game_character_displayname_";

/// Champion sans donnée : un nom que le référentiel ne connaît pas garde sa place dans l'équipe
/// (le Python passait son identifiant en texte, inconnu de l'évaluateur).
pub const UNKNOWN_CHAMPION: ChampionId = ChampionId(0);

/// Cinq joueurs par équipe, à cinq postes distincts : sinon le logit ne veut rien dire.
fn complete(teams: &[&[Placed]; 2]) -> bool {
    teams.iter().all(|team| {
        let mut lanes: Vec<Option<Role>> = team.iter().map(|&(_, lane)| lane).collect();
        lanes.sort_unstable();
        lanes.dedup();
        team.len() == 5 && lanes.len() == 5
    })
}

/// Logit de draft d'une partie enregistrée, 0.0 hors file classée ou sans ses dix postes.
/// `roles` : participant vers poste ; absent ou vide, [`participant_roles`].
#[must_use]
pub fn game_draft(game: &Game, evaluator: &GameEvaluator, roles: Option<&Roles>) -> f64 {
    let computed;
    let roles = if let Some(roles) = roles.filter(|r| !r.is_empty()) {
        roles
    } else {
        computed = participant_roles(game, None);
        &computed
    };
    if !game
        .queue_id
        .is_some_and(|q| BACKTEST_QUEUE_IDS.contains(&q))
    {
        return 0.0;
    }
    let (mut blue, mut red): (Vec<Placed>, Vec<Placed>) = (Vec::new(), Vec::new());
    for player in &game.participants {
        let Some(&Some(lane)) = roles.get(&player.participant_id) else {
            return 0.0;
        };
        let champion = u32::try_from(player.champion_id).map_or(UNKNOWN_CHAMPION, ChampionId);
        match player.team_id {
            BLUE => blue.push((champion, Some(lane))),
            RED => red.push((champion, Some(lane))),
            _ => return 0.0,
        }
    }
    if complete(&[&blue, &red]) {
        evaluator.team_logit(&blue, &red)
    } else {
        0.0
    }
}

/// Les deux équipes de la Live Client API ; `None` tant que les dix postes ne sont pas connus.
fn live_teams(
    data: &LiveData,
    resolve: &impl Fn(&str) -> Option<ChampionId>,
) -> Option<(Vec<Placed>, Vec<Placed>)> {
    let (mut blue, mut red): (Vec<Placed>, Vec<Placed>) = (Vec::new(), Vec::new());
    for player in &data.all_players {
        let raw = player.raw_champion_name.as_deref().unwrap_or("");
        let raw = raw.strip_prefix(RAW_CHAMPION_PREFIX).unwrap_or(raw);
        let lane = eog_position(player.position.as_deref().unwrap_or(""));
        if raw.is_empty() || lane.is_none() {
            return None;
        }
        let placed = (resolve(raw).unwrap_or(UNKNOWN_CHAMPION), lane);
        match player.team.as_str() {
            "ORDER" => blue.push(placed),
            "CHAOS" => red.push(placed),
            _ => return None,
        }
    }
    complete(&[&blue, &red]).then_some((blue, red))
}

/// Logit de draft de la partie en cours ; `None` si les postes manquent encore, à relire au tour
/// suivant. `resolve` donne le champion d'un `rawChampionName` (sans préfixe).
#[must_use]
pub fn live_draft(
    data: &LiveData,
    evaluator: &GameEvaluator,
    resolve: impl Fn(&str) -> Option<ChampionId>,
) -> Option<f64> {
    let (blue, red) = live_teams(data, &resolve)?;
    Some(evaluator.team_logit(&blue, &red))
}
