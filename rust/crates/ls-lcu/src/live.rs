//! Live Client API du jeu (`https://127.0.0.1:2999/liveclientdata/allgamedata`) : `winprob.live.fetch`
//! du Python. Même racine Riot que le client, sans authentification.

use std::time::Duration;

use serde_json::Value;

/// `allgamedata`, ou `None` s'il n'y a pas de partie (404) ou pas de réponse : jamais d'erreur.
pub(crate) async fn fetch(http: &reqwest::Client, url: &str, timeout: Duration) -> Option<Value> {
    let response = http.get(url).timeout(timeout).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    serde_json::from_slice(&response.bytes().await.ok()?).ok()
}
