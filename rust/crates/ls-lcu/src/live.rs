//! Live Client API du jeu (`https://127.0.0.1:2999/liveclientdata/allgamedata`) : `winprob.live.fetch`
//! du Python. Même racine Riot que le client, sans authentification.

use std::time::Duration;

use serde_json::Value;

/// `allgamedata`, ou `None` s'il n'y a pas de partie (404) ou si le corps est illisible ; une erreur si le
/// jeu ne répond pas.
pub(crate) async fn fetch(
    http: &reqwest::Client,
    url: &str,
    timeout: Duration,
) -> Result<Option<Value>, reqwest::Error> {
    let response = http.get(url).timeout(timeout).send().await?;
    if !response.status().is_success() {
        return Ok(None);
    }
    Ok(serde_json::from_slice(&response.bytes().await?).ok())
}
