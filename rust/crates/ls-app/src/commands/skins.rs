//! Skins du champion verrouillé : possession lue dans le client `LoL`, choix écrit dans le champ select
//! (`src/client/draft_skins.py`, route `/draft/skin`).
//!
//! Le client liste les skins d'un champion avec leur possession (`ownership.owned`) ; l'identifiant d'un
//! skin est `champion × 1000 + numéro`. La liste change rarement (un achat) : elle est gardée
//! [`SKINS_TTL_S`] secondes par champion.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ls_domain::config::client::{SKINS_TIMEOUT_S, SKINS_TTL_S};
use ls_domain::view::Refusal;
use ls_draft::snapshot::{DraftSnapshot, SnapshotPlayer};
use ls_lcu::{Lcu, Method, Reply};
use serde_json::{Value, json};
use tauri::State;

use crate::state::AppState;
use crate::views::draft::Skin;

const SELECTION: &str = "/lol-champ-select/v1/session/my-selection";

/// Les skins d'un champion et l'instant de leur lecture.
type Entry = (Instant, Arc<Vec<Skin>>);

/// Les skins par champion, avec leur possession, gardés quelques secondes.
#[derive(Debug, Default)]
pub(crate) struct SkinBook {
    cache: Mutex<HashMap<i64, Entry>>,
}

impl SkinBook {
    /// Les skins de `champion` ; `None` si le client `LoL` ne répond pas (rien n'est alors retenu).
    pub(crate) async fn skins<L: Lcu>(&self, lcu: &L, champion: i64) -> Option<Arc<Vec<Skin>>> {
        let now = Instant::now();
        if let Some((until, skins)) = self
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&champion)
            && *until > now
        {
            return Some(Arc::clone(skins));
        }
        let listed = Arc::new(read(lcu, champion).await?);
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                champion,
                (
                    now + Duration::from_secs_f64(SKINS_TTL_S),
                    Arc::clone(&listed),
                ),
            );
        Some(listed)
    }
}

/// Les skins de `champion` lus dans le client, du numéro 0 aux suivants, sans les variantes de chroma.
async fn read<L: Lcu>(lcu: &L, champion: i64) -> Option<Vec<Skin>> {
    let me = lcu.current_summoner().await.value()?;
    // Un nombre chez le client, un jeton (`n0001`) dans un enregistrement anonymisé.
    let summoner = match me.get("summonerId")? {
        Value::Number(id) => id.to_string(),
        Value::String(id) => id.clone(),
        _ => return None,
    };
    let path = format!("/lol-champions/v1/inventories/{summoner}/champions/{champion}/skins");
    let raw = lcu.get(&path).await.value()?;
    let mut skins: Vec<Skin> = raw
        .as_array()?
        .iter()
        .filter(|skin| {
            !skin
                .get("isChromaVariant")
                .is_some_and(|flag| flag.as_bool().unwrap_or(false))
        })
        .filter_map(|skin| {
            let id = skin.get("id")?.as_i64()?;
            Some(Skin {
                id,
                num: id - champion * 1000,
                name: skin
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                owned: skin
                    .pointer("/ownership/owned")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                base: skin.get("isBase").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect();
    skins.sort_by_key(|skin| skin.num);
    Some(skins)
}

/// Moi, dans l'instantané, une fois mon champion verrouillé.
pub(crate) fn me_locked(snapshot: Option<&DraftSnapshot>) -> Option<&SnapshotPlayer> {
    snapshot?
        .allies
        .iter()
        .find(|player| player.is_local && player.champion_id != 0)
}

/// Les skins du champion que j'ai verrouillé ; `None` sans champion verrouillé, ou si le client ne
/// répond pas dans le délai : la scène part alors sans skins, jamais plus tard.
pub(crate) async fn locked_skins<L: Lcu>(
    lcu: &L,
    book: &SkinBook,
    snapshot: Option<&DraftSnapshot>,
) -> Option<Arc<Vec<Skin>>> {
    let champion = i64::from(me_locked(snapshot)?.champion_id);
    let read = book.skins(lcu, champion);
    tokio::time::timeout(Duration::from_secs_f64(SKINS_TIMEOUT_S), read)
        .await
        .ok()?
}

/// Écrit le skin choisi dans le champ select ; un refus s'il n'est pas possédé ou hors de propos.
async fn select<L: Lcu>(
    lcu: &L,
    book: &SkinBook,
    snapshot: Option<&DraftSnapshot>,
    skin_id: i64,
) -> Result<(), Refusal> {
    let Some(me) = me_locked(snapshot) else {
        return Err(Refusal::new("Verrouille d'abord ton champion"));
    };
    let champion = i64::from(me.champion_id);
    if skin_id.div_euclid(1000) != champion {
        return Err(Refusal::new("Ce skin n'est pas celui de ton champion"));
    }
    let skins = book.skins(lcu, champion).await;
    let skin = skins
        .as_deref()
        .and_then(|skins| skins.iter().find(|skin| skin.id == skin_id))
        .ok_or_else(|| Refusal::new("Skin inconnu ou liste des skins indisponible"))?;
    if !skin.owned {
        return Err(Refusal::new("Tu ne possèdes pas ce skin"));
    }
    let body = json!({ "selectedSkinId": skin_id });
    match lcu.request(Method::Patch, SELECTION, Some(&body)).await {
        Reply::Ok(_) => Ok(()),
        _ => Err(Refusal::new("Le client LoL a refusé le skin")),
    }
}

/// Choisit un skin possédé de mon champion verrouillé (`/draft/skin`) ; refusé sinon, sans écriture.
#[tauri::command]
pub(crate) async fn draft_skin(state: State<'_, AppState>, skin_id: i64) -> Result<(), Refusal> {
    let latest = state.shared.latest().draft;
    select(&*state.lcu, &state.skins, latest.as_deref(), skin_id).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::commands::fake::Fake;

    /// Un instantané où j'ai verrouillé le champion 36.
    fn snapshot(champion: u32) -> DraftSnapshot {
        let mut raw = json!({
            "phase": "FINALIZATION", "kind": null, "my_turn": false, "acting_cell": null,
            "local_cell": 3, "local_role": "top", "versus": null, "time_left_ms": null,
            "time_total_ms": null, "my_ban": null, "my_ban_hover": null, "enemies": [],
            "ally_bans": [], "enemy_bans": [], "recommendations": [], "skipped": [],
            "base_probability": null, "projected_probability": null, "ban_advice": [],
            "swaps": [], "swap_advice": [], "champions": [], "pool_name": null, "pool": [],
            "advice": null, "loadout": null, "strategy": null, "strategies": [],
            "pick_advice": null, "exposure": false,
        });
        raw["allies"] = json!([{
            "team": "ally", "cell_id": 3, "champion_id": champion, "champion": null,
            "hover_id": 0, "hover": null, "skin_id": 0, "role": "top", "role_source": null,
            "role_confidence": null, "is_local": true, "is_acting": false, "pick_order": 8,
        }]);
        serde_json::from_value(raw).unwrap()
    }

    fn client(accepts: bool) -> Fake {
        Fake::new(
            vec![
                (
                    "/lol-summoner/v1/current-summoner",
                    json!({"summonerId": 77}),
                ),
                (
                    "/lol-champions/v1/inventories/77/champions/36/skins",
                    json!([
                        {"id": 36002, "name": "Deux", "ownership": {"owned": false}},
                        {"id": 36000, "name": "Original", "isBase": true, "ownership": {"owned": true}},
                        {"id": 36001, "name": "Un", "ownership": {"owned": true}},
                        {"id": 36003, "name": "Chroma", "isChromaVariant": true, "ownership": {"owned": true}},
                    ]),
                ),
            ],
            accepts,
        )
    }

    #[tokio::test]
    async fn les_skins_se_listent_dans_l_ordre_sans_chroma_et_se_gardent_soixante_secondes() {
        let lcu = client(true);
        let book = SkinBook::default();
        let skins = book.skins(&lcu, 36).await.unwrap();
        let ids: Vec<i64> = skins.iter().map(|skin| skin.id).collect();
        assert_eq!(ids, [36000, 36001, 36002]);
        assert!(skins[0].base && skins[0].owned && !skins[2].owned);
        let before = lcu.reads();
        book.skins(&lcu, 36).await.unwrap();
        assert_eq!(lcu.reads(), before, "la liste est gardée");
        // Client muet : rien n'est retenu.
        let mute = Fake::new(vec![], true);
        assert!(book.skins(&mute, 99).await.is_none());
    }

    #[tokio::test]
    async fn un_skin_non_possede_ou_etranger_est_refuse_sans_ecriture() {
        let lcu = client(true);
        let book = SkinBook::default();
        let mine = snapshot(36);
        let refused = |result: Result<(), Refusal>| result.unwrap_err().message;
        assert_eq!(
            refused(select(&lcu, &book, Some(&mine), 36002).await),
            "Tu ne possèdes pas ce skin"
        );
        assert_eq!(
            refused(select(&lcu, &book, Some(&mine), 12001).await),
            "Ce skin n'est pas celui de ton champion"
        );
        assert_eq!(
            refused(select(&lcu, &book, Some(&mine), 36009).await),
            "Skin inconnu ou liste des skins indisponible"
        );
        assert_eq!(
            refused(select(&lcu, &book, Some(&snapshot(0)), 36001).await),
            "Verrouille d'abord ton champion"
        );
        assert_eq!(
            refused(select(&lcu, &book, None, 36001).await),
            "Verrouille d'abord ton champion"
        );
        assert!(lcu.writes().is_empty());
    }

    #[tokio::test]
    async fn un_skin_possede_part_dans_le_champ_select_ou_est_refuse_par_le_client() {
        let book = SkinBook::default();
        let lcu = client(true);
        select(&lcu, &book, Some(&snapshot(36)), 36001)
            .await
            .unwrap();
        assert_eq!(
            lcu.writes(),
            [(
                Method::Patch,
                SELECTION.to_owned(),
                Some(json!({"selectedSkinId": 36001}))
            )]
        );
        let lcu = client(false);
        let refusal = select(&lcu, &book, Some(&snapshot(36)), 36001)
            .await
            .unwrap_err();
        assert_eq!(refusal.message, "Le client LoL a refusé le skin");
    }
}
