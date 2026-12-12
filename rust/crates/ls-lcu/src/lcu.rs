//! Le trait [`Lcu`] : une requête, la Live Client API, et les lectures et écritures du Python au-dessus.
//!
//! [`LcuClient`](crate::LcuClient) parle au vrai client, [`ReplayLcu`](crate::ReplayLcu) rejoue un
//! enregistrement ; un faux client de test n'implémente que `request` et `live`.
//!
//! Les lectures brutes rendent la [`Reply`] entière (l'appelant distingue 404, 429 et « pas de
//! réponse » comme `last_status_code` du Python) ; les écritures rendent un booléen.

use std::future::Future;
use std::sync::Arc;

use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::reply::{Method, Reply};

/// Lecture de la phase gameflow (`PHASE_URI` du Python).
const GAMEFLOW_PHASE: &str = "/lol-gameflow/v1/gameflow-phase";
/// Session gameflow.
const GAMEFLOW_SESSION: &str = "/lol-gameflow/v1/session";
/// Session de champ select.
const CHAMP_SELECT_SESSION: &str = "/lol-champ-select/v1/session";
/// Champions possédés.
const OWNED_CHAMPIONS: &str = "/lol-champions/v1/owned-champions-minimal";
/// Phase du champ select dans `gameflow/v1/session`.
const CHAMP_SELECT_PHASE: &str = "ChampSelect";
/// Phase de la file trouvée.
const READY_CHECK_PHASE: &str = "ReadyCheck";

/// Le client `LoL`, réel ou rejoué.
pub trait Lcu: Send + Sync {
    /// Une requête au client. `path` commence par `/` et porte sa chaîne de requête ; `body` est le
    /// corps JSON des écritures.
    fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> impl Future<Output = Reply> + Send;

    /// `allgamedata` de la Live Client API ; `None` hors partie ou sans réponse.
    fn live(&self) -> impl Future<Output = Option<Value>> + Send;

    /// `GET path`.
    fn get(&self, path: &str) -> impl Future<Output = Reply> + Send {
        self.request(Method::Get, path, None)
    }

    /// Phase gameflow (`"ChampSelect"`, `"InProgress"`…) ; `None` sans réponse.
    fn gameflow_phase(&self) -> impl Future<Output = Option<String>> + Send {
        async move {
            match self.get(GAMEFLOW_PHASE).await.value()? {
                Value::String(phase) => Some(phase),
                _ => None,
            }
        }
    }

    /// Session gameflow (lobby, champ select, partie…).
    fn gameflow_session(&self) -> impl Future<Output = Reply> + Send {
        self.get(GAMEFLOW_SESSION)
    }

    /// Session de champ select ; 404 hors champ select.
    fn champ_select_session(&self) -> impl Future<Output = Reply> + Send {
        self.get(CHAMP_SELECT_SESSION)
    }

    /// État de la file trouvée.
    fn ready_check(&self) -> impl Future<Output = Reply> + Send {
        self.get("/lol-matchmaking/v1/ready-check")
    }

    /// Accepte la file trouvée ; faux si le client n'est pas en `ReadyCheck` ou refuse.
    fn accept_ready_check(&self) -> impl Future<Output = bool> + Send {
        async move {
            if phase_of(&self.gameflow_session().await) != Some(READY_CHECK_PHASE) {
                return false;
            }
            let reply = self
                .request(Method::Post, "/lol-matchmaking/v1/ready-check/accept", None)
                .await;
            matches!(reply, Reply::Ok(_))
        }
    }

    /// Identifiant client d'un champion par son nom (accents, espaces, points et apostrophes ignorés).
    fn champion_id_by_name(&self, name: &str) -> impl Future<Output = Option<i64>> + Send {
        async move { champion_id_in(&self.get(OWNED_CHAMPIONS).await.value()?, name) }
    }

    /// Identifiant de la première action du joueur local qui peut recevoir un survol : `pick`
    /// (pick non terminé, déjà survolable avant son tour) ou `ban` (l'action en cours).
    fn current_player_action_id(
        &self,
        action_type: &str,
    ) -> impl Future<Output = Option<i64>> + Send {
        async move {
            let session = self.champ_select_session().await.value()?;
            action_id_in(&session, action_type)
        }
    }

    /// Survole un champion (`pick` ou `ban`) ; vrai si le client l'a accepté.
    fn hover_champion(
        &self,
        champion: &str,
        action_type: &str,
    ) -> impl Future<Output = bool> + Send {
        async move { set_action(self, champion, action_type, false).await }
    }

    /// Verrouille un champion (pick) ; vrai si le client l'a accepté.
    fn lock_champion(&self, champion: &str) -> impl Future<Output = bool> + Send {
        async move { set_action(self, champion, "pick", true).await }
    }

    /// Le joueur du client (`puuid`, `summonerId`, `gameName`).
    fn current_summoner(&self) -> impl Future<Output = Reply> + Send {
        self.get("/lol-summoner/v1/current-summoner")
    }

    /// Historique du joueur du client, de `begIndex=0` à `endIndex` **inclus** ; le client en sert 20
    /// au plus.
    fn match_history(&self, end_index: u32) -> impl Future<Output = Reply> + Send {
        async move {
            self.get(&format!(
                "/lol-match-history/v1/products/lol/current-summoner/matches?begIndex=0&endIndex={end_index}"
            ))
            .await
        }
    }

    /// Historique des 20 dernières parties d'un joueur.
    fn player_history(&self, puuid: &str) -> impl Future<Output = Reply> + Send {
        async move {
            self.get(&format!(
                "/lol-match-history/v1/products/lol/{puuid}/matches?begIndex=0&endIndex=19"
            ))
            .await
        }
    }

    /// Détail d'une partie (10 participants).
    fn game(&self, game_id: i64) -> impl Future<Output = Reply> + Send {
        async move {
            self.get(&format!("/lol-match-history/v1/games/{game_id}"))
                .await
        }
    }

    /// Timeline d'une partie (une image par minute et les événements).
    fn timeline(&self, game_id: i64) -> impl Future<Output = Reply> + Send {
        async move {
            self.get(&format!("/lol-match-history/v1/game-timelines/{game_id}"))
                .await
        }
    }

    /// Écran de fin, disparu dès la draft suivante.
    fn eog_stats(&self) -> impl Future<Output = Reply> + Send {
        self.get("/lol-end-of-game/v1/eog-stats-block")
    }

    /// Variation de LP de la dernière partie classée (`{}` hors après-partie).
    fn lp_notification(&self) -> impl Future<Output = Reply> + Send {
        self.get("/lol-ranked/v1/current-lp-change-notification")
    }

    /// Rang courant, par file.
    fn ranked_stats(&self) -> impl Future<Output = Reply> + Send {
        self.get("/lol-ranked/v1/current-ranked-stats")
    }
}

/// Un client partagé entre les tâches de la boucle.
impl<L: Lcu + ?Sized> Lcu for Arc<L> {
    async fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Reply {
        (**self).request(method, path, body).await
    }

    async fn live(&self) -> Option<Value> {
        (**self).live().await
    }
}

/// `phase` d'une session gameflow ; `None` si la réponse n'en porte pas.
fn phase_of(reply: &Reply) -> Option<&str> {
    match reply {
        Reply::Ok(session) => session.get("phase")?.as_str(),
        _ => None,
    }
}

/// Survol (`completed` faux) ou verrouillage (vrai) : champ select, champion connu du client, action
/// disponible, puis `PATCH` de l'action.
async fn set_action<L: Lcu + ?Sized>(
    lcu: &L,
    champion: &str,
    action_type: &str,
    completed: bool,
) -> bool {
    if phase_of(&lcu.gameflow_session().await) != Some(CHAMP_SELECT_PHASE) {
        return false;
    }
    let Some(champion_id) = lcu
        .champion_id_by_name(champion)
        .await
        .filter(|id| *id != 0)
    else {
        return false;
    };
    // L'action 0 est l'action de la cellule 0 : seule l'absence compte.
    let Some(action_id) = lcu.current_player_action_id(action_type).await else {
        return false;
    };
    let body = json!({"championId": champion_id, "completed": completed, "type": action_type});
    let path = format!("/lol-champ-select/v1/session/actions/{action_id}");
    matches!(
        lcu.request(Method::Patch, &path, Some(&body)).await,
        Reply::Ok(_)
    )
}

/// Nom de champion comparable : sans accents, en minuscules, sans espaces, points ni apostrophes.
fn normalize_name(name: &str) -> String {
    name.nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
        .replace([' ', '.', '\''], "")
}

/// Identifiant du champion `name` dans la liste `owned-champions-minimal` (premier qui correspond).
fn champion_id_in(owned: &Value, name: &str) -> Option<i64> {
    let search = normalize_name(name);
    let lowered = name.to_lowercase();
    owned.as_array()?.iter().find_map(|champion| {
        let client_name = champion.get("name").and_then(Value::as_str).unwrap_or("");
        let normalized = normalize_name(client_name);
        let same =
            client_name.to_lowercase() == lowered || normalized == search || normalized == lowered;
        same.then(|| champion.get("id").and_then(Value::as_i64))
            .flatten()
    })
}

/// Identifiant de l'action du joueur local (voir [`Lcu::current_player_action_id`]).
fn action_id_in(session: &Value, action_type: &str) -> Option<i64> {
    let local = session.get("localPlayerCellId").filter(|v| !v.is_null())?;
    let is_pick = action_type == "pick";
    session
        .get("actions")?
        .as_array()?
        .iter()
        .filter_map(Value::as_array)
        .flatten()
        .find(|action| {
            let kind = action.get("type").and_then(Value::as_str);
            let type_ok = kind == Some(action_type) || (is_pick && kind == Some("hover"));
            action.get("actorCellId") == Some(local)
                && !action
                    .get("completed")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                && type_ok
                && (is_pick
                    || action
                        .get("isInProgress")
                        .and_then(Value::as_bool)
                        .unwrap_or(true))
        })
        .and_then(|action| action.get("id").and_then(Value::as_i64))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Faux client : réponses par chemin, écritures journalisées.
    struct Fake {
        replies: Vec<(&'static str, Value)>,
        writes: Mutex<Vec<(Method, String, Option<Value>)>>,
    }

    impl Fake {
        fn new(replies: Vec<(&'static str, Value)>) -> Self {
            Self {
                replies,
                writes: Mutex::new(Vec::new()),
            }
        }
    }

    impl Lcu for Fake {
        async fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Reply {
            if method != Method::Get {
                self.writes
                    .lock()
                    .unwrap()
                    .push((method, path.to_string(), body.cloned()));
                return Reply::Ok(json!({}));
            }
            self.replies
                .iter()
                .find(|(p, _)| *p == path)
                .map_or(Reply::Status(404), |(_, v)| Reply::Ok(v.clone()))
        }

        async fn live(&self) -> Option<Value> {
            None
        }
    }

    fn session(actions: &Value) -> Value {
        json!({"localPlayerCellId": 2, "actions": actions})
    }

    fn champ_select_fake(actions: &Value) -> Fake {
        Fake::new(vec![
            (GAMEFLOW_SESSION, json!({"phase": "ChampSelect"})),
            (
                OWNED_CHAMPIONS,
                json!([{"id": 0, "name": "Rien"}, {"id": 266, "name": "Aatrox"}, {"id": 42, "name": "Cho'Gath"}]),
            ),
            (CHAMP_SELECT_SESSION, session(actions)),
        ])
    }

    #[test]
    fn noms_normalises() {
        assert_eq!(normalize_name("Cho'Gath"), "chogath");
        assert_eq!(normalize_name("Dr. Mundo"), "drmundo");
        assert_eq!(normalize_name("Renata Glasc"), "renataglasc");
        assert_eq!(normalize_name("Élise"), "elise");
    }

    #[test]
    fn champion_par_nom_souple() {
        let owned = json!([{"id": 1, "name": "Dr. Mundo"}, {"id": 2, "name": "Kha'Zix"}]);
        assert_eq!(champion_id_in(&owned, "DrMundo"), Some(1));
        assert_eq!(champion_id_in(&owned, "khazix"), Some(2));
        assert_eq!(champion_id_in(&owned, "Kha'Zix"), Some(2));
        assert_eq!(champion_id_in(&owned, "Inconnu"), None);
        assert_eq!(champion_id_in(&json!({}), "Inconnu"), None);
    }

    #[test]
    fn action_pick_prend_le_hover_non_termine() {
        let actions = json!([
            [{"id": 1, "actorCellId": 2, "type": "ban", "completed": true}],
            [{"id": 7, "actorCellId": 3, "type": "pick", "completed": false}],
            [{"id": 9, "actorCellId": 2, "type": "pick", "completed": false, "isInProgress": false}],
        ]);
        assert_eq!(action_id_in(&session(&actions), "pick"), Some(9));
    }

    #[test]
    fn action_ban_exige_l_action_en_cours() {
        let actions = json!([
            [{"id": 4, "actorCellId": 2, "type": "ban", "completed": false, "isInProgress": false}],
            [{"id": 5, "actorCellId": 2, "type": "pick", "completed": false}],
        ]);
        assert_eq!(action_id_in(&session(&actions), "ban"), None);
        let en_cours = json!([[{"id": 4, "actorCellId": 2, "type": "ban", "isInProgress": true}]]);
        assert_eq!(action_id_in(&session(&en_cours), "ban"), Some(4));
    }

    #[test]
    fn action_zero_est_une_action() {
        let actions = json!([[{"id": 0, "actorCellId": 2, "type": "pick", "completed": false}]]);
        assert_eq!(action_id_in(&session(&actions), "pick"), Some(0));
        assert_eq!(action_id_in(&json!({"actions": actions}), "pick"), None);
    }

    #[tokio::test]
    async fn survol_d_un_pick_patche_l_action() {
        let actions = json!([[{"id": 0, "actorCellId": 2, "type": "pick", "completed": false}]]);
        let fake = champ_select_fake(&actions);
        assert!(fake.hover_champion("Aatrox", "pick").await);
        let writes = fake.writes.lock().unwrap();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].0, Method::Patch);
        assert_eq!(writes[0].1, "/lol-champ-select/v1/session/actions/0");
        assert_eq!(
            writes[0].2,
            Some(json!({"championId": 266, "completed": false, "type": "pick"}))
        );
    }

    #[tokio::test]
    async fn survol_d_un_ban_cible_l_action_de_ban() {
        let actions = json!([[
            {"id": 3, "actorCellId": 2, "type": "ban", "completed": false, "isInProgress": true},
            {"id": 8, "actorCellId": 2, "type": "pick", "completed": false}
        ]]);
        let fake = champ_select_fake(&actions);
        assert!(fake.hover_champion("Cho'Gath", "ban").await);
        let writes = fake.writes.lock().unwrap();
        assert_eq!(writes[0].1, "/lol-champ-select/v1/session/actions/3");
        assert_eq!(
            writes[0].2,
            Some(json!({"championId": 42, "completed": false, "type": "ban"}))
        );
    }

    #[tokio::test]
    async fn verrouillage_complete_l_action_de_pick() {
        let actions = json!([[{"id": 8, "actorCellId": 2, "type": "pick", "completed": false}]]);
        let fake = champ_select_fake(&actions);
        assert!(fake.lock_champion("Aatrox").await);
        let writes = fake.writes.lock().unwrap();
        assert_eq!(
            writes[0].2,
            Some(json!({"championId": 266, "completed": true, "type": "pick"}))
        );
    }

    #[tokio::test]
    async fn rien_n_est_ecrit_hors_champ_select_ou_sans_champion_ou_sans_action() {
        let actions = json!([[{"id": 8, "actorCellId": 2, "type": "pick", "completed": false}]]);
        let fake = champ_select_fake(&actions);
        assert!(!fake.hover_champion("Inconnu", "pick").await);
        assert!(!fake.hover_champion("Rien", "pick").await, "id 0 refusé");
        assert!(
            !fake.hover_champion("Aatrox", "ban").await,
            "pas d'action de ban"
        );

        let lobby = Fake::new(vec![(GAMEFLOW_SESSION, json!({"phase": "Lobby"}))]);
        assert!(!lobby.hover_champion("Aatrox", "pick").await);
        assert!(fake.writes.lock().unwrap().is_empty());
        assert!(lobby.writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn la_file_ne_s_accepte_qu_en_ready_check() {
        let attente = Fake::new(vec![(GAMEFLOW_SESSION, json!({"phase": "Matchmaking"}))]);
        assert!(!attente.accept_ready_check().await);
        assert!(attente.writes.lock().unwrap().is_empty());

        let trouvee = Fake::new(vec![(GAMEFLOW_SESSION, json!({"phase": "ReadyCheck"}))]);
        assert!(trouvee.accept_ready_check().await);
        let writes = trouvee.writes.lock().unwrap();
        assert_eq!(writes[0].0, Method::Post);
        assert_eq!(writes[0].1, "/lol-matchmaking/v1/ready-check/accept");
    }

    #[tokio::test]
    async fn phase_et_chemins_d_historique() {
        let fake = Fake::new(vec![
            (GAMEFLOW_PHASE, json!("InProgress")),
            (
                "/lol-match-history/v1/products/lol/current-summoner/matches?begIndex=0&endIndex=9",
                json!({"ok": 1}),
            ),
            (
                "/lol-match-history/v1/products/lol/abc/matches?begIndex=0&endIndex=19",
                json!({"ok": 2}),
            ),
        ]);
        assert_eq!(fake.gameflow_phase().await.as_deref(), Some("InProgress"));
        assert_eq!(fake.match_history(9).await, Reply::Ok(json!({"ok": 1})));
        assert_eq!(
            fake.player_history("abc").await,
            Reply::Ok(json!({"ok": 2}))
        );
        assert_eq!(fake.game(5).await, Reply::Status(404));
    }
}
