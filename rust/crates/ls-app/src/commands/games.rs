//! Écrans Parties et Post-game : la liste des parties capturées, la page d'une partie et la revue de la
//! dernière (`/parties`, `/parties/{game_id}` et `/postgame` du client Python, `coaching` de `app.py`).
//!
//! Lecture seule. Une base illisible est un refus affiché dans l'écran, jamais un écran blanc ; une partie
//! inconnue rend `None` (le « Partie introuvable » du Python).

use ls_db::repo::artifacts::latest_artifact;
use ls_db::repo::coaching::{game_findings, game_roles, game_verdicts, impact_rows};
use ls_db::repo::games::{CapturedGame, captured_game, captured_games, latest_game_id};
use ls_db::repo::predictions::game_prediction;
use ls_db::repo::ranks::rank_after_game;
use ls_db::{Db, DbError};
use ls_domain::config::client::PARTIES_LIMIT;
use ls_domain::view::{GamePage, GamesView, LpGain, Refusal};
use ls_model::game_eval::GameEvaluator;
use ls_model::matrix::MatchupMatrix;
use ls_model::winprob::draft::game_draft;
use ls_model::winprob::model::WinModel;
use tauri::State;

use crate::state::AppState;
use crate::views::Champions;
use crate::views::game::{self, PageContext, PageReads};
use crate::views::games::{self, ListReads};

/// Une lecture que la base a refusée : détaillée au journal, résumée à l'écran.
fn failed(what: &str, error: &impl std::fmt::Display) -> Refusal {
    tracing::warn!("[ALERTE] {what} : {error}");
    Refusal::new(format!("{what} : {error}"))
}

/// Les postes d'une partie, par participant ; le dernier d'un participant l'emporte (`dict(rows)`).
async fn roles_of(
    db: &Db,
    game_id: i64,
) -> Result<std::collections::BTreeMap<i64, String>, DbError> {
    Ok(game_roles(db, game_id).await?.into_iter().collect())
}

/// Les `PARTIES_LIMIT` dernières parties du compte, avec ce que la base en sait.
///
/// # Errors
///
/// Erreur `sqlx` ou de décompression.
pub async fn read_list(
    db: &Db,
    account: Option<i64>,
) -> Result<Vec<(CapturedGame, ListReads)>, DbError> {
    let mut games = Vec::new();
    for record in captured_games(db, account, PARTIES_LIMIT).await? {
        let reads = ListReads {
            roles: roles_of(db, record.id).await?,
            rows: impact_rows(db, record.id).await?,
            rank: rank_after_game(db, record.id).await?,
        };
        games.push((record, reads));
    }
    Ok(games)
}

/// Une partie et tout ce que la base en sait ; `None` si elle est inconnue.
///
/// # Errors
///
/// Erreur `sqlx` ou de décompression.
pub async fn read_page(
    db: &Db,
    game_id: i64,
) -> Result<Option<(CapturedGame, PageReads)>, DbError> {
    let Some(record) = captured_game(db, game_id).await? else {
        return Ok(None);
    };
    let reads = PageReads {
        roles: roles_of(db, game_id).await?,
        rows: impact_rows(db, game_id).await?,
        rank: rank_after_game(db, game_id).await?,
        prediction: game_prediction(db, game_id).await?,
        verdicts: game_verdicts(db, game_id).await?,
        findings: game_findings(db, game_id).await?,
    };
    Ok(Some((record, reads)))
}

/// Le dernier modèle de win chance ; `None` s'il n'y en a pas ou s'il ne se lit pas (la courbe n'est alors
/// pas tracée).
async fn load_model(db: &Db) -> Option<WinModel> {
    let stored = latest_artifact(db, "winprob").await.ok()??;
    WinModel::from_json(&stored.content).ok()
}

/// Les parties capturées du compte `account`, de la plus récente à la plus ancienne.
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas.
pub async fn list_of(
    db: &Db,
    account: Option<i64>,
    champions: &Champions,
    now_s: i64,
) -> Result<GamesView, Refusal> {
    let games = read_list(db, account)
        .await
        .map_err(|error| failed("Parties non lues", &error))?;
    Ok(games::games_view(&games, champions, now_s))
}

/// La page d'une partie capturée, ou sa revue (`review`) ; `None` si la partie n'existe pas.
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas, ou si le brut de la partie est illisible.
pub async fn page_of(
    db: &Db,
    game_id: i64,
    champions: &Champions,
    now_s: i64,
    review: bool,
) -> Result<Option<GamePage>, Refusal> {
    let Some((record, reads)) = read_page(db, game_id)
        .await
        .map_err(|error| failed("Partie non lue", &error))?
    else {
        return Ok(None);
    };
    let model = load_model(db).await;
    // L'a priori de draft ne sert qu'à la courbe : sans modèle ni timeline, inutile de charger la matrice.
    let evaluator = match (&model, &record.timeline) {
        (Some(_), Some(_)) => match MatchupMatrix::load(db).await {
            Ok(matrix) => GameEvaluator::load(db, &matrix).await.ok(),
            Err(_) => None,
        },
        _ => None,
    };
    let draft = |game: &_, roles: &_| {
        evaluator
            .as_ref()
            .map_or(0.0, |evaluator| game_draft(game, evaluator, Some(roles)))
    };
    let ctx = PageContext {
        champions,
        model: model.as_ref(),
        now_s,
        review,
        draft: &draft,
    };
    game::game_page(&record, &reads, &ctx)
        .map(Some)
        .ok_or_else(|| Refusal::new(format!("La partie {game_id} est illisible.")))
}

/// La revue de la dernière partie capturée du compte ; `None` sans partie.
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas, ou si le brut de la partie est illisible.
pub async fn review_of(
    db: &Db,
    account: Option<i64>,
    champions: &Champions,
    now_s: i64,
) -> Result<Option<GamePage>, Refusal> {
    let Some(game_id) = latest_game_id(db, account)
        .await
        .map_err(|error| failed("Partie non lue", &error))?
    else {
        return Ok(None);
    };
    page_of(db, game_id, champions, now_s, true).await
}

/// L'encart LP de la partie `game_id`, relu seul à l'événement `rank_captured` ; `None` pour une partie
/// inconnue ou sans photo de rang (`game_lp`).
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas.
pub async fn lp_of_game(db: &Db, game_id: i64) -> Result<Option<LpGain>, Refusal> {
    let read = async {
        let Some(record) = captured_game(db, game_id).await? else {
            return Ok(None);
        };
        let rank = rank_after_game(db, game_id).await?;
        Ok::<_, DbError>(game::lp_of(&record, rank.as_ref()))
    };
    read.await.map_err(|error| failed("LP non lus", &error))
}

/// La liste des parties capturées du compte joué.
#[tauri::command]
pub(crate) async fn games_view(state: State<'_, AppState>) -> Result<GamesView, Refusal> {
    let db = &state.shared.db;
    let account = ls_live::played_account(&state.shared, &*state.lcu).await;
    let champions = Champions::load(db, &state.assets).await;
    list_of(db, account, &champions, state.shared.clock.now_ms() / 1000).await
}

/// La page d'une partie capturée ; `None` : « Partie introuvable ».
#[tauri::command]
pub(crate) async fn game_page(
    state: State<'_, AppState>,
    game_id: i64,
) -> Result<Option<GamePage>, Refusal> {
    let db = &state.shared.db;
    let champions = Champions::load(db, &state.assets).await;
    page_of(
        db,
        game_id,
        &champions,
        state.shared.clock.now_ms() / 1000,
        false,
    )
    .await
}

/// L'encart LP d'une partie capturée ; `None` sans photo de rang.
#[tauri::command]
pub(crate) async fn game_lp(
    state: State<'_, AppState>,
    game_id: i64,
) -> Result<Option<LpGain>, Refusal> {
    lp_of_game(&state.shared.db, game_id).await
}

/// La revue de la dernière partie capturée du compte joué ; `None` sans partie.
#[tauri::command]
pub(crate) async fn postgame(state: State<'_, AppState>) -> Result<Option<GamePage>, Refusal> {
    let db = &state.shared.db;
    let account = ls_live::played_account(&state.shared, &*state.lcu).await;
    let champions = Champions::load(db, &state.assets).await;
    review_of(db, account, &champions, state.shared.clock.now_ms() / 1000).await
}
