//! Écrans du groupe Client : Profil, Historique, Collection et Social (`/profil`, `/historique`,
//! `/historique/{id}`, `/collection` et `/social` du client Python, `screen` de `app.py`). Lecture seule :
//! aucune écriture dans le client `LoL`. Client fermé, l'écran le dit sans rien lire ; une lecture muette
//! ou de forme inattendue le dit aussi, jamais une erreur.

use std::collections::BTreeSet;
use std::future::Future;

use ls_domain::config::client::HISTORY_COUNT;
use ls_domain::view::{CollectionView, HistoryGame, HistoryView, ProfileView, Screen, SocialView};
use ls_lcu::Lcu;
use serde_json::Value;
use tauri::State;

use crate::state::AppState;
use crate::views::Champions;
use crate::views::client::collection::{champions_view, chosen_view, items_view, runes_view};
use crate::views::client::history::{game_view, history_view};
use crate::views::client::profile::{ProfileReads, profile_view};
use crate::views::client::social::social_view;
use crate::views::queue::truthy;

const RANKED: &str = "/lol-ranked/v1/current-ranked-stats";
const REGALIA: &str = "/lol-regalia/v2/current-summoner/regalia";
const CHALLENGES: &str = "/lol-challenges/v1/summary-player-data/local-player";
const OWNED: &str = "/lol-champions/v1/owned-champions-minimal";
const PAGES: &str = "/lol-perks/v1/pages";
const ME: &str = "/lol-chat/v1/me";
const FRIENDS: &str = "/lol-chat/v1/friends";
const CONVERSATIONS: &str = "/lol-chat/v1/conversations";

/// L'écran lu par `read`, ou l'état du client : fermé (rien n'est lu) ou muet (`screen` de `app.py`).
async fn screen<T>(open: bool, read: impl Future<Output = Option<T>>) -> Screen<T> {
    if !open {
        return Screen::closed();
    }
    read.await.map_or_else(Screen::unavailable, Screen::Ready)
}

/// `proxy.get(chemin) or valeur` pour une liste : une réponse absente ou vide vaut une liste vide.
fn list_or_empty(reply: Option<Value>) -> Vec<Value> {
    reply
        .filter(truthy)
        .map_or_else(Vec::new, |value| match value {
            Value::Array(items) => items,
            // Le Python itérerait sur autre chose ; la vue le rejette alors.
            other => vec![other],
        })
}

async fn read_profile<L: Lcu>(lcu: &L) -> Option<ProfileView> {
    let summoner = lcu.current_summoner().await.value()?;
    let ranked = lcu.get(RANKED).await.value();
    let regalia = lcu.get(REGALIA).await.value();
    let challenges = lcu.get(CHALLENGES).await.value();
    profile_view(&ProfileReads {
        summoner: &summoner,
        ranked: ranked.as_ref(),
        regalia: regalia.as_ref(),
        challenges: challenges.as_ref(),
    })
}

/// L'écran Profil.
pub async fn profile_screen<L: Lcu>(lcu: &L, open: bool) -> Screen<ProfileView> {
    screen(open, read_profile(lcu)).await
}

async fn read_history<L: Lcu>(
    lcu: &L,
    captured: &BTreeSet<i64>,
    champions: &Champions,
    now_s: i64,
) -> Option<HistoryView> {
    let matches = lcu.match_history(HISTORY_COUNT - 1).await.value()?;
    history_view(&matches, captured, champions, now_s)
}

/// L'écran Historique.
pub async fn history_screen<L: Lcu>(
    lcu: &L,
    open: bool,
    captured: &BTreeSet<i64>,
    champions: &Champions,
    now_s: i64,
) -> Screen<HistoryView> {
    screen(open, read_history(lcu, captured, champions, now_s)).await
}

async fn read_game<L: Lcu>(
    lcu: &L,
    game_id: i64,
    captured: &BTreeSet<i64>,
    champions: &Champions,
    now_s: i64,
) -> Option<HistoryGame> {
    if game_id < 0 {
        return None;
    }
    let game = lcu
        .get(&format!("/lol-match-history/v1/games/{game_id}"))
        .await
        .value()?;
    let me = lcu.current_summoner().await.value()?;
    let puuid = me.get("puuid")?.as_str()?;
    game_view(&game, puuid, captured, champions, now_s)
}

/// Le détail d'une partie de l'historique.
pub async fn game_screen<L: Lcu>(
    lcu: &L,
    open: bool,
    game_id: i64,
    captured: &BTreeSet<i64>,
    champions: &Champions,
    now_s: i64,
) -> Screen<HistoryGame> {
    screen(open, read_game(lcu, game_id, captured, champions, now_s)).await
}

async fn read_collection<L: Lcu>(
    lcu: &L,
    view: &str,
    role: Option<&str>,
    champions: &Champions,
) -> Option<CollectionView> {
    match view {
        "runes" => runes_view(lcu.get(PAGES).await.value()?.as_array()?),
        "objets" => {
            let me = lcu.current_summoner().await.value().filter(truthy)?;
            let id = me.get("summonerId")?.as_i64().filter(|id| *id >= 0)?;
            let sets = lcu
                .get(&format!("/lol-item-sets/v1/item-sets/{id}/sets"))
                .await
                .value()?;
            items_view(&sets, champions)
        }
        _ => champions_view(lcu.get(OWNED).await.value()?.as_array()?, role, champions),
    }
}

/// L'écran Collection, sur l'onglet `view` (les champions à défaut) et la classe `role`.
pub async fn collection_screen<L: Lcu>(
    lcu: &L,
    open: bool,
    view: Option<&str>,
    role: Option<&str>,
    champions: &Champions,
) -> Screen<CollectionView> {
    screen(
        open,
        read_collection(lcu, chosen_view(view), role, champions),
    )
    .await
}

async fn read_social<L: Lcu>(lcu: &L, champions: &Champions) -> Option<SocialView> {
    let me = lcu.get(ME).await.value()?;
    let friends = list_or_empty(lcu.get(FRIENDS).await.value());
    let conversations = list_or_empty(lcu.get(CONVERSATIONS).await.value());
    social_view(&me, &friends, &conversations, champions)
}

/// L'écran Social.
pub async fn social_screen<L: Lcu>(
    lcu: &L,
    open: bool,
    champions: &Champions,
) -> Screen<SocialView> {
    screen(open, read_social(lcu, champions)).await
}

/// Les parties aussi capturées par le Live Coach ; une base illisible n'en compte aucune.
async fn captured(state: &AppState) -> BTreeSet<i64> {
    ls_db::repo::games::captured_ids(&state.shared.db)
        .await
        .unwrap_or_default()
}

fn now_s(state: &AppState) -> i64 {
    state.shared.clock.now_ms() / 1000
}

/// Le profil du joueur du client.
#[tauri::command]
pub(crate) async fn profile(state: State<'_, AppState>) -> Result<Screen<ProfileView>, ()> {
    Ok(profile_screen(&*state.lcu, state.client_status().open).await)
}

/// Les dernières parties du compte.
#[tauri::command]
pub(crate) async fn history(state: State<'_, AppState>) -> Result<Screen<HistoryView>, ()> {
    let open = state.client_status().open;
    let champions = Champions::load(&state.shared.db, &state.assets).await;
    let captured = captured(&state).await;
    Ok(history_screen(&*state.lcu, open, &captured, &champions, now_s(&state)).await)
}

/// Le détail d'une partie de l'historique.
#[tauri::command]
pub(crate) async fn history_game(
    state: State<'_, AppState>,
    game_id: i64,
) -> Result<Screen<HistoryGame>, ()> {
    let open = state.client_status().open;
    let champions = Champions::load(&state.shared.db, &state.assets).await;
    let captured = captured(&state).await;
    Ok(game_screen(
        &*state.lcu,
        open,
        game_id,
        &captured,
        &champions,
        now_s(&state),
    )
    .await)
}

/// Un onglet de la collection du compte.
#[tauri::command]
pub(crate) async fn collection(
    state: State<'_, AppState>,
    view: Option<String>,
    role: Option<String>,
) -> Result<Screen<CollectionView>, ()> {
    let open = state.client_status().open;
    let champions = Champions::load(&state.shared.db, &state.assets).await;
    Ok(collection_screen(
        &*state.lcu,
        open,
        view.as_deref(),
        role.as_deref(),
        &champions,
    )
    .await)
}

/// Amis, statuts et conversations du client.
#[tauri::command]
pub(crate) async fn social(state: State<'_, AppState>) -> Result<Screen<SocialView>, ()> {
    let open = state.client_status().open;
    let champions = Champions::load(&state.shared.db, &state.assets).await;
    Ok(social_screen(&*state.lcu, open, &champions).await)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_domain::view::LcuState;
    use serde_json::json;

    use super::*;
    use crate::commands::fake::Fake;

    const SUMMONER: &str = "/lol-summoner/v1/current-summoner";

    fn summoner() -> Value {
        json!({
            "gameName": "Démo", "tagLine": "EUW", "summonerLevel": 12,
            "profileIconId": 7, "percentCompleteForNextLevel": 40,
            "xpSinceLastLevel": 1200, "xpUntilNextLevel": 1800, "puuid": "p-1",
            "summonerId": 9,
        })
    }

    fn state<T>(screen: &Screen<T>) -> Option<LcuState> {
        match screen {
            Screen::State { state } => Some(*state),
            Screen::Ready(_) => None,
        }
    }

    #[tokio::test]
    async fn client_ferme_les_cinq_ecrans_le_disent_sans_rien_lire() {
        let fake = Fake::new(vec![(SUMMONER, summoner())], true);
        let (captured, champions) = (BTreeSet::new(), Champions::default());
        assert_eq!(
            state(&profile_screen(&fake, false).await),
            Some(LcuState::Closed)
        );
        assert_eq!(
            state(&history_screen(&fake, false, &captured, &champions, 0).await),
            Some(LcuState::Closed)
        );
        assert_eq!(
            state(&game_screen(&fake, false, 1, &captured, &champions, 0).await),
            Some(LcuState::Closed)
        );
        assert_eq!(
            state(&collection_screen(&fake, false, Some("runes"), None, &champions).await),
            Some(LcuState::Closed)
        );
        assert_eq!(
            state(&social_screen(&fake, false, &champions).await),
            Some(LcuState::Closed)
        );
        assert_eq!(fake.reads(), 0);
        assert!(fake.writes().is_empty());
    }

    #[tokio::test]
    async fn un_client_muet_ou_de_forme_inattendue_rend_indisponible() {
        let champions = Champions::default();
        let mute = Fake::new(vec![], true);
        assert_eq!(
            state(&profile_screen(&mute, true).await),
            Some(LcuState::Unavailable)
        );
        assert_eq!(
            state(&social_screen(&mute, true, &champions).await),
            Some(LcuState::Unavailable)
        );
        let broken = Fake::new(vec![(SUMMONER, json!({"gameName": "Démo"}))], true);
        assert_eq!(
            state(&profile_screen(&broken, true).await),
            Some(LcuState::Unavailable)
        );
    }

    #[tokio::test]
    async fn le_profil_se_lit_sans_ses_sections_facultatives() {
        let fake = Fake::new(vec![(SUMMONER, summoner())], true);
        let Screen::Ready(view) = profile_screen(&fake, true).await else {
            panic!("profil attendu");
        };
        assert_eq!((view.name.as_str(), view.level), ("Démo", 12));
        assert_eq!(view.icon, "/assets/profileicon/7.png");
        assert!(view.queues.is_none() && view.regalia.is_none() && view.challenges.is_none());
        assert_eq!(
            (view.xp.since.as_str(), view.xp.until.as_str()),
            ("1\u{202f}200", "1\u{202f}800")
        );
    }

    #[tokio::test]
    async fn la_collection_ne_lit_que_l_onglet_demande() {
        let champions = Champions::default();
        let fake = Fake::new(vec![(PAGES, json!([]))], true);
        let screen = collection_screen(&fake, true, Some("runes"), None, &champions).await;
        assert!(matches!(
            screen,
            Screen::Ready(CollectionView::Runes { ref pages, .. }) if pages.is_empty()
        ));
        assert_eq!(fake.reads(), 1);
        let screen = collection_screen(&fake, true, Some("inconnu"), None, &champions).await;
        assert_eq!(
            state(&screen),
            Some(LcuState::Unavailable),
            "les champions : 404"
        );
    }

    #[tokio::test]
    async fn le_social_se_lit_sans_amis_ni_conversations() {
        let fake = Fake::new(
            vec![(ME, json!({"gameName": "Démo", "availability": "away"}))],
            true,
        );
        let Screen::Ready(view) = social_screen(&fake, true, &Champions::default()).await else {
            panic!("social attendu");
        };
        assert_eq!(view.summary, "0 amis · 0 connectés · 0 en partie");
        assert_eq!(
            (view.me.status.as_str(), view.me.kind.as_str()),
            ("Absent", "away")
        );
        assert!(view.conversations.is_empty() && view.unread == 0);
    }

    #[tokio::test]
    async fn une_partie_sans_identifiant_lisible_est_indisponible_sans_lecture() {
        let fake = Fake::new(vec![], true);
        let screen = game_screen(&fake, true, -4, &BTreeSet::new(), &Champions::default(), 0).await;
        assert_eq!(state(&screen), Some(LcuState::Unavailable));
        assert_eq!(fake.reads(), 0);
    }
}
