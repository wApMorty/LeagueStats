//! Écran Plans de jeu : les fiches par champion du pool et par matchup (`/plans`, `POST /plans` et
//! `/plans/supprimer` de `game_plans.py`, mêmes refus, mêmes messages).
//!
//! Une saisie refusée rend la carte de la saisie avec le motif (le 422 du Python) : elle reste à l'écran.
//! Chaque écriture est une transaction.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use ls_db::Db;
use ls_db::repo::plans::{
    delete_game_plan, get_game_plan, list_enemies_by_pickrate, list_game_plans, upsert_game_plan,
};
use ls_db::repo::reference::list_champions;
use ls_db::repo::settings::list_settings;
use ls_domain::Role;
use ls_domain::view::{PlanCard, PlanSheet, PlansView, Refusal};
use ls_draft::pool::load_pools;
use ls_model::lane_indices::load_indices;
use tauri::State;

use crate::state::AppState;
use crate::views::plans::{Names, PageInputs, card_of, cleaned, page, refused_card, row_of};

/// Le refus de supprimer la fiche d'un champion.
const CHAMPION_SHEET: &str = "La fiche champion ne se supprime pas : vide-la";

/// Une lecture ou une écriture que la base a refusée : détaillée au journal, résumée à l'écran.
fn failed(what: &str, error: &impl std::fmt::Display) -> Refusal {
    tracing::warn!("[ALERTE] {what} : {error}");
    Refusal::new(format!("{what} : {error}"))
}

/// Les champions de la base, par identifiant.
async fn read_names(db: &Db) -> Result<Names, Refusal> {
    Ok(list_champions(db)
        .await
        .map_err(|error| failed("Champions non lus", &error))?
        .into_iter()
        .map(|row| (row.id, row.name))
        .collect())
}

/// Maintenant, en ms depuis l'époque Unix (UTC).
fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

/// L'écran du poste `role` (à défaut le poste de l'écran Méta, à défaut le top) : les fiches des champions
/// du pool résolu pour ce poste.
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas.
pub async fn view_of(db: &Db, role: Option<&str>) -> Result<PlansView, Refusal> {
    let lane = match role.and_then(|text| text.parse::<Role>().ok()) {
        Some(lane) => lane,
        None => list_settings(db)
            .await
            .map_err(|error| failed("Réglages non lus", &error))?
            .and_then(|row| row.meta_role)
            .and_then(|text| text.parse().ok())
            .unwrap_or(Role::Top),
    };
    let pools = load_pools(db)
        .await
        .map_err(|error| failed("Pools non lus", &error))?;
    let (pool, _) = pools.resolve_pool_for_lane(Some(lane));
    let mut ids: Vec<i64> = Vec::new();
    for champion in pool.map_or(&[][..], |pool| pool.champions.as_slice()) {
        let id = i64::from(champion.0);
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let names = read_names(db).await?;
    let rows = list_game_plans(db)
        .await
        .map_err(|error| failed("Plans non lus", &error))?;
    let indices = load_indices(db).await;
    let mut enemies = HashMap::new();
    for &id in &ids {
        let list = list_enemies_by_pickrate(db, id, lane.as_str())
            .await
            .map_err(|error| failed("Matchups non lus", &error))?;
        enemies.insert(id, list);
    }
    let inputs = PageInputs {
        pool: &ids,
        rows: &rows,
        names: &names,
        indices: &indices,
        enemies: &enemies,
    };
    Ok(page(lane, &inputs))
}

/// Enregistre une fiche et rend sa carte. `add` : l'ajout d'un matchup, qui ne remplace jamais une fiche
/// déjà saisie (la réponse est alors `None`, rien n'est écrit). Une valeur refusée rend la carte de la
/// saisie avec le motif.
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas ou ne s'écrit pas.
pub async fn save_of(db: &Db, sheet: PlanSheet, add: bool) -> Result<Option<PlanCard>, Refusal> {
    let names = read_names(db).await?;
    let indices = load_indices(db).await;
    let mut tx = db
        .begin()
        .await
        .map_err(|error| failed("Plan non enregistré", &error))?;
    let exists = get_game_plan(&mut tx, sheet.champion, &sheet.role, sheet.opponent)
        .await
        .map_err(|error| failed("Plan non lu", &error))?
        .is_some();
    if add && exists {
        // Réajout d'un matchup déjà saisi : ni écriture (l'upsert viderait la fiche), ni carte.
        return Ok(None);
    }
    let clean = match cleaned(&sheet) {
        Ok(clean) => clean,
        Err(notice) => return Ok(Some(refused_card(sheet, &names, &indices, notice))),
    };
    upsert_game_plan(&mut tx, &row_of(&clean, now_ms()))
        .await
        .map_err(|error| failed("Plan non enregistré", &error))?;
    tx.commit()
        .await
        .map_err(|error| failed("Plan non enregistré", &error))?;
    let rows = list_game_plans(db)
        .await
        .map_err(|error| failed("Plans non lus", &error))?;
    Ok(Some(card_of(
        &rows,
        &names,
        &indices,
        clean.champion,
        &clean.role,
        clean.opponent,
    )))
}

/// Supprime une fiche de matchup ; la fiche du champion se vide, elle ne se supprime pas.
///
/// # Errors
///
/// [`Refusal`] pour la fiche d'un champion, ou si la base ne s'écrit pas.
pub async fn delete_of(db: &Db, champion: i64, role: &str, opponent: i64) -> Result<(), Refusal> {
    if opponent <= 0 {
        return Err(Refusal::new(CHAMPION_SHEET));
    }
    let mut tx = db
        .begin()
        .await
        .map_err(|error| failed("Plan non supprimé", &error))?;
    delete_game_plan(&mut tx, champion, role, opponent)
        .await
        .map_err(|error| failed("Plan non supprimé", &error))?;
    tx.commit()
        .await
        .map_err(|error| failed("Plan non supprimé", &error))
}

/// Les fiches des champions du pool du poste `role` (à défaut le poste mémorisé).
#[tauri::command]
pub(crate) async fn plans_view(
    state: State<'_, AppState>,
    role: Option<String>,
) -> Result<PlansView, Refusal> {
    view_of(&state.shared.db, role.as_deref()).await
}

/// Enregistre une fiche (`add` : l'ajout d'un matchup) et rend sa carte ; `None` : rien à ajouter.
#[tauri::command]
pub(crate) async fn plan_save(
    state: State<'_, AppState>,
    plan: PlanSheet,
    add: bool,
) -> Result<Option<PlanCard>, Refusal> {
    save_of(&state.shared.db, plan, add).await
}

/// Supprime la fiche de matchup `champion` contre `opponent` au poste `role`.
#[tauri::command]
pub(crate) async fn plan_delete(
    state: State<'_, AppState>,
    champion: i64,
    role: String,
    opponent: i64,
) -> Result<(), Refusal> {
    delete_of(&state.shared.db, champion, &role, opponent).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_db::repo::pools::{PoolChampionRow, PoolRow, insert_pool_champions, insert_pools};
    use ls_db::repo::reference::{ChampionRow, MatchupRow, insert_champions, insert_matchups};
    use ls_db::repo::settings::{SettingsRow, insert_settings, set_meta_role};

    use super::*;

    /// Ahri(1), Zed(2), Lux(3), Annie(4) au mid ; Garen(5), Jax(6) au top. Un pool « Mes mids » (Ahri, Zed)
    /// désigné par défaut.
    async fn base() -> Db {
        let db = Db::open_in_memory().await.unwrap();
        let champion = |id, name: &str| ChampionRow {
            id,
            slug: name.to_owned(),
            name: name.to_owned(),
            title: None,
        };
        let matchup = |champion_id, enemy_id, role: &str, pickrate| MatchupRow {
            champion_id,
            enemy_id,
            role: role.to_owned(),
            winrate: 50.0,
            delta1: 0.0,
            delta2: 0.0,
            pickrate,
            games: 100,
        };
        let mut tx = db.begin().await.unwrap();
        insert_champions(
            &mut tx,
            &[
                champion(1, "Ahri"),
                champion(2, "Zed"),
                champion(3, "Lux"),
                champion(4, "Annie"),
                champion(5, "Garen"),
                champion(6, "Jax"),
            ],
        )
        .await
        .unwrap();
        insert_matchups(
            &mut tx,
            &[
                matchup(1, 2, "middle", 8.0),
                matchup(1, 3, "middle", 3.0),
                matchup(1, 4, "middle", 5.0),
                matchup(2, 1, "middle", 8.0),
                matchup(5, 6, "top", 4.0),
            ],
        )
        .await
        .unwrap();
        insert_pools(
            &mut tx,
            &[PoolRow {
                id: 1,
                name: "Mes mids".to_owned(),
                role: Some("middle".to_owned()),
                description: None,
            }],
        )
        .await
        .unwrap();
        let member = |position, champion_id| PoolChampionRow {
            pool_id: 1,
            position,
            champion_id,
        };
        insert_pool_champions(&mut tx, &[member(0, 1), member(1, 2)])
            .await
            .unwrap();
        insert_settings(
            &mut tx,
            &SettingsRow {
                id: 1,
                auto_hover: None,
                auto_accept_queue: None,
                auto_ban_hover: None,
                active_pool_id: Some(1),
                motion: None,
                active_strategy: None,
                meta_role: None,
                scrape_tier: None,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        db
    }

    fn sheet(champion: i64, role: &str, opponent: i64) -> PlanSheet {
        PlanSheet {
            champion,
            role: role.to_owned(),
            opponent,
            ..PlanSheet::default()
        }
    }

    async fn plans_count(db: &Db) -> usize {
        list_game_plans(db).await.unwrap().len()
    }

    #[tokio::test]
    async fn l_ecran_montre_le_pool_du_poste_et_les_adversaires_a_ajouter() {
        let db = base().await;
        // Le poste mémorisé de l'écran Méta sert à défaut de poste ; un poste inconnu aussi.
        set_meta_role(&db, "middle").await.unwrap();
        for role in [None, Some("absent")] {
            let view = view_of(&db, role).await.unwrap();
            assert_eq!(view.role, "middle");
            let names: Vec<_> = view.cards.iter().map(|c| c.name.as_str()).collect();
            assert_eq!(names, ["Ahri", "Zed"]);
            let ahri: Vec<_> = view.cards[0].addable.iter().map(|a| a.id).collect();
            assert_eq!(ahri, [2, 4, 3], "du plus joué au moins joué");
        }
        // Le top n'a pas de pool de l'utilisateur : le pool système « All Top Champions » (les champions
        // qui ont des matchups au poste) le couvre.
        let top = view_of(&db, Some("top")).await.unwrap();
        assert_eq!(top.cards.iter().map(|c| c.id).collect::<Vec<_>>(), [5]);
        assert!(
            view_of(&db, Some("support"))
                .await
                .unwrap()
                .cards
                .is_empty()
        );
    }

    #[tokio::test]
    async fn la_saisie_se_range_se_nettoie_et_se_relit_avec_ses_indices() {
        let db = base().await;
        let mut input = sheet(1, "middle", 2);
        input.prio_1 = Some(" moi ".to_owned());
        input.threats = Some("   ".to_owned());
        input.mid_game = Some("  Roam  ".to_owned());
        let card = save_of(&db, input, true).await.unwrap().unwrap();
        assert_eq!(card.notice, None);
        assert_eq!(card.own.prio_1.as_deref(), Some("moi"));
        assert_eq!(
            (card.own.threats, card.own.mid_game.as_deref()),
            (None, Some("Roam"))
        );
        assert_eq!(card.v.champion.as_deref(), Some("Ahri"));
        assert_eq!(card.v.opponent.as_deref(), Some("Zed"));
        // La fiche du champion se complète d'une rubrique héritée par le matchup.
        let mut base_sheet = sheet(1, "middle", 0);
        base_sheet.prio_2 = Some("lui".to_owned());
        save_of(&db, base_sheet, false).await.unwrap().unwrap();
        let view = view_of(&db, Some("middle")).await.unwrap();
        let ahri = &view.cards[0];
        assert_eq!(ahri.matchups.len(), 1);
        let inherited: Vec<_> = ahri.matchups[0]
            .v
            .rubrics
            .iter()
            .filter(|r| r.inherited)
            .map(|r| r.key.as_str())
            .collect();
        assert_eq!(inherited, ["prio_2"]);
        assert_eq!(
            ahri.addable.iter().map(|a| a.id).collect::<Vec<_>>(),
            [4, 3],
            "Zed a sa fiche"
        );
    }

    #[tokio::test]
    async fn rajouter_un_matchup_deja_saisi_n_ecrase_pas_sa_fiche() {
        let db = base().await;
        let mut input = sheet(1, "middle", 2);
        input.threats = Some("Gank".to_owned());
        save_of(&db, input, true).await.unwrap().unwrap();
        // L'ajout vide (sans rubrique) d'un matchup déjà saisi : ni carte, ni écriture.
        assert!(
            save_of(&db, sheet(1, "middle", 2), true)
                .await
                .unwrap()
                .is_none()
        );
        let rows = list_game_plans(&db).await.unwrap();
        assert_eq!(rows[0].threats.as_deref(), Some("Gank"));
        // Un enregistrement ordinaire, lui, remplace la fiche.
        let card = save_of(&db, sheet(1, "middle", 2), false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(card.own.threats, None);
    }

    #[tokio::test]
    async fn une_saisie_refusee_reste_a_l_ecran_sans_rien_ecrire() {
        let db = base().await;
        for (what, edit, message) in [
            (
                "poste",
                (|s: &mut PlanSheet| s.role = "mid".to_owned()) as fn(&mut PlanSheet),
                "Poste inconnu : 'mid'",
            ),
            (
                "prio",
                |s| s.prio_2 = Some("nous".to_owned()),
                "Prio inconnue : 'nous'",
            ),
            (
                "vagues",
                |s| s.wave_plan = Some("danse".to_owned()),
                "Plan de vagues inconnu : 'danse'",
            ),
        ] {
            let mut input = sheet(1, "middle", 0);
            input.identity = Some("  tel quel  ".to_owned());
            edit(&mut input);
            let card = save_of(&db, input.clone(), false).await.unwrap().unwrap();
            assert_eq!(card.notice.as_deref(), Some(message), "{what}");
            assert_eq!(
                card.own, input,
                "la saisie revient telle qu'elle est partie"
            );
            assert_eq!(plans_count(&db).await, 0, "{what}");
        }
    }

    #[tokio::test]
    async fn la_fiche_du_champion_ne_se_supprime_pas_celle_d_un_matchup_si() {
        let db = base().await;
        save_of(&db, sheet(1, "middle", 0), false).await.unwrap();
        save_of(&db, sheet(1, "middle", 2), true).await.unwrap();
        assert_eq!(plans_count(&db).await, 2);
        assert_eq!(
            delete_of(&db, 1, "middle", 0).await.unwrap_err().message,
            CHAMPION_SHEET
        );
        assert!(delete_of(&db, 1, "middle", -3).await.is_err());
        assert_eq!(plans_count(&db).await, 2);
        delete_of(&db, 1, "middle", 2).await.unwrap();
        delete_of(&db, 1, "middle", 2).await.unwrap();
        assert_eq!(plans_count(&db).await, 1);
    }
}
