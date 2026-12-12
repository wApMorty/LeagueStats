//! Compte du joueur (`coaching/ranked.py`, SPEC-57).

use ls_db::repo::coaching::last_account;
use ls_db::repo::games::upsert_account;
use ls_lcu::Lcu;
use serde_json::Value;

use crate::shared::Shared;

/// Compte local du joueur connecté au client, créé s'il est nouveau ; `None` si le client ne répond pas
/// ou si la base est en erreur.
pub async fn connected_account<L: Lcu>(shared: &Shared, lcu: &L) -> Option<i64> {
    let summoner = lcu.current_summoner().await.value()?;
    let puuid = summoner.get("puuid").and_then(Value::as_str)?;
    if puuid.is_empty() {
        return None;
    }
    match upsert_account(&shared.db, puuid).await {
        Ok(account) => Some(account),
        Err(error) => {
            shared.alert_once(
                "compte",
                format!("Compte connecté non lu en base ({error})"),
            );
            None
        }
    }
}

/// Compte joué : celui du client, à défaut le dernier vu en base (`played_account`).
pub async fn played_account<L: Lcu>(shared: &Shared, lcu: &L) -> Option<i64> {
    match connected_account(shared, lcu).await {
        Some(account) => Some(account),
        None => last_account(&shared.db).await.ok().flatten(),
    }
}
