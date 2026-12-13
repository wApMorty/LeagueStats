//! Écran Méta du poste : la page et les cinq actions de son panneau (`/meta`, `/meta/generer`,
//! `/meta/creer`, `/meta/exclure`, `/meta/prendre`, `/meta/passer` du client Python, mêmes refus, mêmes
//! messages).
//!
//! Un refus d'une action s'affiche dans le panneau (le `notice` de la vue, comme le 200 du Python), jamais en
//! erreur. `meta_create` et `meta_take` écrivent en une seule transaction ; seule `meta_take` efface les bans
//! du pool et fait recharger le Live Coach, si le pool est le pool par défaut. `meta_exclude` et `meta_pass`
//! n'écrivent que leurs tables. Les calculs (matrices, pile d'échanges, arbre, générateur) tournent hors du
//! fil des commandes.

use std::sync::Arc;

use ls_db::repo::pool_bans::clear_pool_bans;
use ls_db::repo::pools::{
    PoolChampionRow, add_pool_exclusion, create_pool, insert_pool_champions, remove_pool_exclusion,
    replace_pool_champion, save_pool_swipe, set_role_pool,
};
use ls_db::repo::settings::{list_settings, set_meta_role};
use ls_db::{Db, DbError};
use ls_domain::config::analysis::POOL_GEN_DEFAULT_SIZE;
use ls_domain::config::client::POOL_ROLE_LABELS;
use ls_domain::view::{MetaAside, MetaView, Refusal};
use ls_domain::{ChampionId, Role};
use ls_live::Command;
use tauri::State;

use crate::state::AppState;
use crate::views::Champions;
use crate::views::meta::screen;
use crate::views::meta_aside::{
    GenCache, Inputs, Mode, data_version, failed, generate, lane_of, read_inputs, size_of,
};
use crate::views::pool::read_names;

/// Le refus d'une préférence que la base n'a pas pu écrire.
const NOT_SAVED: &str = "Préférences non enregistrées";
/// Description des pools créés par le générateur.
const GENERATED_DESCRIPTION: &str = "Généré sur la Méta du poste";

/// Ce que les actions partagent : la base, les portraits et les pools générés déjà calculés.
#[derive(Clone, Copy)]
pub struct Env<'a> {
    /// La base de l'application.
    pub db: &'a Db,
    /// Les portraits de Data Dragon.
    pub champions: &'a Champions,
    /// Les résultats du générateur.
    pub cache: &'a Arc<GenCache>,
}

/// Les champs d'un formulaire du panneau, tels que le Python les lit : texte brut, valeur par défaut si
/// absents ou invalides.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ask<'a> {
    /// Le poste.
    pub poste: &'a str,
    /// La taille de pool demandée.
    pub taille: &'a str,
    /// Le mode du générateur.
    pub mode: &'a str,
}

/// Le résultat de « Prendre » : le panneau à jour, et si le Live Coach doit recharger son pool.
#[derive(Debug)]
pub struct Taken {
    /// Le panneau, avec la note de l'échange ou son refus.
    pub aside: MetaAside,
    /// Le pool échangé est le pool par défaut.
    pub reload: bool,
}

/// `AAAA-MM-JJ` de `now_ms`, à l'heure locale (`date.today().isoformat()`).
fn local_date(now_ms: i64) -> String {
    jiff::Timestamp::from_millisecond(now_ms)
        .unwrap_or_default()
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .strftime("%Y-%m-%d")
        .to_string()
}

/// Le libellé d'un poste de l'écran Pool (`ROLE_LABELS` de `pools.py`).
fn pool_label(lane: Role) -> &'static str {
    POOL_ROLE_LABELS
        .iter()
        .find(|(key, _)| *key == lane.as_str())
        .map_or("", |(_, label)| label)
}

/// Le panneau du poste, à partir de ce qui vient d'être lu ; calcul lourd hors du fil des commandes.
async fn render(
    env: Env<'_>,
    inputs: Arc<Inputs>,
    lane: Role,
    notice: Option<String>,
    (size, mode): (usize, Mode),
) -> Result<MetaAside, Refusal> {
    let (champions, cache) = (env.champions.clone(), Arc::clone(env.cache));
    tokio::task::spawn_blocking(move || inputs.aside(&champions, lane, notice, size, mode, &cache))
        .await
        .map_err(|error| failed("Panneau non calculé", &error))
}

/// Relit le poste puis rend le panneau avec `notice`.
async fn panel(
    env: Env<'_>,
    lane: Role,
    notice: Option<String>,
    shape: (usize, Mode),
) -> Result<MetaAside, Refusal> {
    let inputs = Arc::new(read_inputs(env.db, lane).await?);
    render(env, inputs, lane, notice, shape).await
}

/// La taille et le mode demandés, ou ceux par défaut.
fn shape(ask: Ask<'_>) -> (usize, Mode) {
    (size_of(ask.taille), Mode::parse(ask.mode))
}

/// La page du poste `poste` : un poste valide est mémorisé, sinon le poste mémorisé est lu (`meta`).
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas.
pub async fn view_of(env: Env<'_>, poste: Option<&str>) -> Result<MetaView, Refusal> {
    let asked = poste.and_then(|text| text.parse::<Role>().ok());
    let lane = match asked {
        Some(lane) => {
            // Un poste non mémorisé ne retire rien à la page.
            if let Err(error) = set_meta_role(env.db, lane.as_str()).await {
                tracing::warn!("[ALERTE] Poste de la Méta non mémorisé : {error}");
            }
            lane
        }
        None => list_settings(env.db)
            .await
            .map_err(|error| failed("Réglages non lus", &error))?
            .and_then(|row| row.meta_role)
            .and_then(|text| text.parse().ok())
            .unwrap_or(Role::Top),
    };
    let inputs = read_inputs(env.db, lane).await?;
    let (champions, cache) = (env.champions.clone(), Arc::clone(env.cache));
    tokio::task::spawn_blocking(move || screen(&inputs, &champions, lane, &cache))
        .await
        .map_err(|error| failed("Page non calculée", &error))
}

/// Calcule le pool généré du poste, en cache ; rien n'est écrit. Un refus (pas assez de champions, base
/// illisible) s'affiche dans le panneau.
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas.
pub async fn generate_of(env: Env<'_>, ask: Ask<'_>) -> Result<MetaAside, Refusal> {
    let (lane, shape) = (lane_of(ask.poste), shape(ask));
    let inputs = Arc::new(read_inputs(env.db, lane).await?);
    let notice = generate(env.db, &inputs, lane, shape.0, shape.1, env.cache)
        .await
        .err()
        .map(|refusal| refusal.message);
    render(env, inputs, lane, notice, shape).await
}

/// Écrit le pool généré, ses champions et sa désignation au poste, en une seule transaction.
async fn write_generated(
    db: &Db,
    (name, lane): (&str, Role),
    champions: &[ChampionId],
) -> Result<(), DbError> {
    let mut tx = db.begin().await?;
    let id = create_pool(
        &mut tx,
        name,
        Some(lane.as_str()),
        Some(GENERATED_DESCRIPTION),
    )
    .await?;
    let rows: Vec<PoolChampionRow> = champions
        .iter()
        .zip(0_i64..)
        .map(|(champion, position)| PoolChampionRow {
            pool_id: id,
            position,
            champion_id: i64::from(champion.0),
        })
        .collect();
    insert_pool_champions(&mut tx, &rows).await?;
    set_role_pool(&mut tx, lane.as_str(), Some(id)).await?;
    tx.commit().await?;
    Ok(())
}

/// Crée le pool généré « <POSTE> GÉNÉRÉ <date> » au rôle du poste, puis le désigne au poste ; un nom pris
/// reçoit « (2) », « (3) »… Le Live Coach n'est pas rechargé : le pool neuf n'est jamais le pool par défaut.
async fn create(
    env: Env<'_>,
    ask: Ask<'_>,
    now_ms: i64,
) -> Result<(Role, String), (Role, Refusal)> {
    let lane = lane_of(ask.poste);
    let refuse = |refusal| (lane, refusal);
    let Ok(wanted) = ask.poste.parse::<Role>() else {
        return Err(refuse(Refusal::new("Poste inconnu")));
    };
    let (_, mode) = shape(ask);
    let inputs = Arc::new(read_inputs(env.db, wanted).await.map_err(refuse)?);
    let generated = generate(
        env.db,
        &inputs,
        wanted,
        size_of(ask.taille),
        mode,
        env.cache,
    )
    .await
    .map_err(refuse)?;
    let champions = generated
        .generated
        .as_ref()
        .map(|found| found.champions.clone())
        .unwrap_or_default();
    let base = format!(
        "{} GÉNÉRÉ {}",
        pool_label(wanted).to_uppercase(),
        local_date(now_ms)
    );
    let taken = |name: &str| inputs.pools.all().iter().any(|pool| pool.name == name);
    let (mut name, mut number) = (base.clone(), 2);
    while taken(&name) {
        name = format!("{base} ({number})");
        number += 1;
    }
    write_generated(env.db, (&name, wanted), &champions)
        .await
        .map_err(|error| {
            tracing::warn!("[ALERTE] Pool généré non écrit : {error}");
            refuse(Refusal::new("Pools non enregistrés"))
        })?;
    Ok((
        wanted,
        format!("« {name} » créé ; désigné au poste {}", pool_label(wanted)),
    ))
}

/// Crée le pool généré du poste et le désigne au poste ; un refus s'affiche dans le panneau.
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas.
pub async fn create_of(env: Env<'_>, ask: Ask<'_>, now_ms: i64) -> Result<MetaAside, Refusal> {
    let (lane, notice) = match create(env, ask, now_ms).await {
        Ok((lane, notice)) => (lane, notice),
        Err((lane, refusal)) => (lane, refusal.message),
    };
    panel(env, lane, Some(notice), shape(ask)).await
}

/// Le champion de la base que `typed` désigne, sans casse : son identifiant et son nom exact.
async fn known(db: &Db, typed: &str) -> Result<Option<(ChampionId, String)>, Refusal> {
    let wanted = typed.trim().to_lowercase();
    Ok(read_names(db)
        .await
        .map_err(|error| failed("Champions non lus", &error))?
        .into_iter()
        .find(|(_, name)| name.to_lowercase() == wanted))
}

/// Exclut `champion` du générateur du poste, ou le rétablit si `remove` ; sans casse.
async fn exclude(
    env: Env<'_>,
    ask: Ask<'_>,
    champion: &str,
    remove: bool,
) -> Result<String, Refusal> {
    let Some((id, name)) = known(env.db, champion).await? else {
        return Err(Refusal::new("Champion inconnu"));
    };
    let Ok(lane) = ask.poste.parse::<Role>() else {
        return Err(Refusal::new(NOT_SAVED));
    };
    let (role, id) = (lane.as_str(), i64::from(id.0));
    let written = if remove {
        remove_pool_exclusion(env.db, role, id).await
    } else {
        add_pool_exclusion(env.db, role, id).await
    };
    written.map_err(|error| {
        tracing::warn!("[ALERTE] Exclusion non écrite : {error}");
        Refusal::new(NOT_SAVED)
    })?;
    Ok(if remove {
        format!("{name} rétabli dans le générateur")
    } else {
        format!("{name} exclu du générateur")
    })
}

/// Exclut `champion` du générateur du poste (`retirer` à `1` le rétablit) ; un refus s'affiche dans le
/// panneau.
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas.
pub async fn exclude_of(
    env: Env<'_>,
    ask: Ask<'_>,
    champion: &str,
    retirer: &str,
) -> Result<MetaAside, Refusal> {
    let notice = exclude(env, ask, champion, retirer == "1")
        .await
        .unwrap_or_else(|refusal| refusal.message);
    panel(env, lane_of(ask.poste), Some(notice), shape(ask)).await
}

/// Écrit l'échange et efface les bans du pool, en une seule transaction.
async fn write_swap(
    db: &Db,
    pool: i64,
    (outgoing, incoming): (ChampionId, ChampionId),
) -> Result<(), DbError> {
    let mut tx = db.begin().await?;
    replace_pool_champion(&mut tx, pool, i64::from(outgoing.0), i64::from(incoming.0)).await?;
    clear_pool_bans(&mut tx, pool).await?;
    tx.commit().await?;
    Ok(())
}

/// L'échange accepté : écrit en base, et dit si le pool est le pool par défaut.
async fn take(
    env: Env<'_>,
    lane: Role,
    (incoming, outgoing): (&str, &str),
) -> Result<(String, bool), Refusal> {
    let inputs = Arc::new(read_inputs(env.db, lane).await?);
    let heavy = Arc::clone(&inputs);
    let (entering, leaving) = (incoming.to_owned(), outgoing.to_owned());
    let swap = tokio::task::spawn_blocking(move || heavy.swap(lane, &entering, &leaving))
        .await
        .map_err(|error| failed("Échange non calculé", &error))??;
    let Some(pool) = swap.pool_id else {
        return Err(Refusal::new("Pools non enregistrés"));
    };
    write_swap(env.db, pool, (swap.outgoing, swap.incoming))
        .await
        .map_err(|error| {
            tracing::warn!("[ALERTE] Échange non écrit : {error}");
            Refusal::new("Pools non enregistrés")
        })?;
    let reload = inputs
        .pools
        .default_pool()
        .is_some_and(|default| default.name == swap.pool_name);
    Ok((swap.notice, reload))
}

/// Remplace `sortant` par `entrant` dans le pool du poste, comme une édition de l'écran Pool : bans du pool
/// effacés, rechargement du Live Coach si c'est le pool par défaut. Un refus s'affiche dans le panneau.
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas.
pub async fn take_of(
    env: Env<'_>,
    poste: &str,
    entrant: &str,
    sortant: &str,
) -> Result<Taken, Refusal> {
    let lane = lane_of(poste);
    let (notice, reload) = match take(env, lane, (entrant, sortant)).await {
        Ok(done) => done,
        Err(refusal) => (refusal.message, false),
    };
    let defaults = (POOL_GEN_DEFAULT_SIZE, Mode::Average);
    let aside = panel(env, lane, Some(notice), defaults).await?;
    Ok(Taken { aside, reload })
}

/// Passe `entrant` pour le poste jusqu'à la prochaine mise à jour des données.
async fn pass(env: Env<'_>, lane: Role, incoming: &str) -> Result<String, Refusal> {
    let Some((id, _)) = known(env.db, incoming).await? else {
        return Err(Refusal::new(NOT_SAVED));
    };
    let version = data_version(env.db)
        .await
        .map_err(|error| failed("Version des données non lue", &error))?;
    save_pool_swipe(env.db, lane.as_str(), i64::from(id.0), version)
        .await
        .map_err(|error| {
            tracing::warn!("[ALERTE] Carte passée non écrite : {error}");
            Refusal::new(NOT_SAVED)
        })?;
    Ok(format!("{incoming} passé jusqu'à la prochaine mise à jour"))
}

/// Passe `entrant` pour le poste ; sans écriture dans les pools. Un refus s'affiche dans le panneau.
///
/// # Errors
///
/// [`Refusal`] si la base ne se lit pas.
pub async fn pass_of(env: Env<'_>, poste: &str, entrant: &str) -> Result<MetaAside, Refusal> {
    let lane = lane_of(poste);
    let notice = pass(env, lane, entrant)
        .await
        .unwrap_or_else(|refusal| refusal.message);
    panel(
        env,
        lane,
        Some(notice),
        (POOL_GEN_DEFAULT_SIZE, Mode::Average),
    )
    .await
}

/// La page du poste, avec ses matrices et son panneau.
#[tauri::command]
pub(crate) async fn meta_view(
    state: State<'_, AppState>,
    poste: Option<String>,
) -> Result<MetaView, Refusal> {
    let db = &state.shared.db;
    let champions = Champions::load(db, &state.assets).await;
    let env = Env {
        db,
        champions: &champions,
        cache: &state.generated,
    };
    view_of(env, poste.as_deref()).await
}

/// Calcule le pool généré du poste.
#[tauri::command]
pub(crate) async fn meta_generate(
    state: State<'_, AppState>,
    poste: String,
    taille: String,
    mode: String,
) -> Result<MetaAside, Refusal> {
    let db = &state.shared.db;
    let champions = Champions::load(db, &state.assets).await;
    let env = Env {
        db,
        champions: &champions,
        cache: &state.generated,
    };
    let ask = Ask {
        poste: &poste,
        taille: &taille,
        mode: &mode,
    };
    generate_of(env, ask).await
}

/// Crée le pool généré du poste et le désigne au poste.
#[tauri::command]
pub(crate) async fn meta_create(
    state: State<'_, AppState>,
    poste: String,
    taille: String,
    mode: String,
) -> Result<MetaAside, Refusal> {
    let db = &state.shared.db;
    let champions = Champions::load(db, &state.assets).await;
    let env = Env {
        db,
        champions: &champions,
        cache: &state.generated,
    };
    let ask = Ask {
        poste: &poste,
        taille: &taille,
        mode: &mode,
    };
    create_of(env, ask, state.shared.clock.now_ms()).await
}

/// Exclut un champion du générateur du poste, ou le rétablit.
#[tauri::command]
pub(crate) async fn meta_exclude(
    state: State<'_, AppState>,
    poste: String,
    taille: String,
    mode: String,
    champion: String,
    retirer: Option<String>,
) -> Result<MetaAside, Refusal> {
    let db = &state.shared.db;
    let champions = Champions::load(db, &state.assets).await;
    let env = Env {
        db,
        champions: &champions,
        cache: &state.generated,
    };
    let ask = Ask {
        poste: &poste,
        taille: &taille,
        mode: &mode,
    };
    exclude_of(env, ask, &champion, retirer.as_deref().unwrap_or("0")).await
}

/// Prend la suggestion : `sortant` devient `entrant` dans le pool du poste.
#[tauri::command]
pub(crate) async fn meta_take(
    state: State<'_, AppState>,
    poste: String,
    entrant: String,
    sortant: String,
) -> Result<MetaAside, Refusal> {
    let db = &state.shared.db;
    let champions = Champions::load(db, &state.assets).await;
    let env = Env {
        db,
        champions: &champions,
        cache: &state.generated,
    };
    let taken = take_of(env, &poste, &entrant, &sortant).await?;
    if taken.reload {
        state.shared.command(Command::Reload);
    }
    Ok(taken.aside)
}

/// Passe la suggestion jusqu'à la prochaine mise à jour des données.
#[tauri::command]
pub(crate) async fn meta_pass(
    state: State<'_, AppState>,
    poste: String,
    entrant: String,
) -> Result<MetaAside, Refusal> {
    let db = &state.shared.db;
    let champions = Champions::load(db, &state.assets).await;
    let env = Env {
        db,
        champions: &champions,
        cache: &state.generated,
    };
    pass_of(env, &poste, &entrant).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ls_db::repo::pools::{list_pool_exclusions, list_pool_swipes};
    use ls_db::repo::reference::{ChampionRow, insert_champions};

    use super::*;

    /// Une base avec deux champions et sans matchups : il n'y a rien à calculer, mais les écritures se font.
    async fn base() -> Db {
        let db = Db::open_in_memory().await.unwrap();
        let rows: Vec<_> = [(1, "Ahri"), (2, "Zed")]
            .into_iter()
            .map(|(id, name)| ChampionRow {
                id,
                slug: name.to_owned(),
                name: name.to_owned(),
                title: None,
            })
            .collect();
        let mut tx = db.begin().await.unwrap();
        insert_champions(&mut tx, &rows).await.unwrap();
        tx.commit().await.unwrap();
        db
    }

    fn champions() -> Champions {
        Champions::new([
            (1, "Ahri".to_owned(), "Ahri".to_owned()),
            (2, "Zed".to_owned(), "Zed".to_owned()),
        ])
    }

    fn ask(poste: &str) -> Ask<'_> {
        Ask {
            poste,
            taille: "5",
            mode: "moyenne",
        }
    }

    #[tokio::test]
    async fn l_exclusion_ignore_la_casse_et_se_retire() {
        let (db, champions, cache) = (base().await, champions(), Arc::new(GenCache::default()));
        let env = Env {
            db: &db,
            champions: &champions,
            cache: &cache,
        };
        let aside = exclude_of(env, ask("top"), "  aHRi ", "").await.unwrap();
        assert_eq!(aside.notice.as_deref(), Some("Ahri exclu du générateur"));
        assert_eq!(list_pool_exclusions(&db).await.unwrap().len(), 1);
        let aside = exclude_of(env, ask("top"), "Ahri", "1").await.unwrap();
        assert_eq!(
            aside.notice.as_deref(),
            Some("Ahri rétabli dans le générateur")
        );
        assert!(list_pool_exclusions(&db).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn un_refus_n_ecrit_rien() {
        let (db, champions, cache) = (base().await, champions(), Arc::new(GenCache::default()));
        let env = Env {
            db: &db,
            champions: &champions,
            cache: &cache,
        };
        let aside = exclude_of(env, ask("top"), "Inconnu", "").await.unwrap();
        assert_eq!(aside.notice.as_deref(), Some("Champion inconnu"));
        let aside = exclude_of(env, ask("mid"), "Ahri", "").await.unwrap();
        assert_eq!(
            aside.notice.as_deref(),
            Some("Préférences non enregistrées")
        );
        let aside = pass_of(env, "top", "Inconnu").await.unwrap();
        assert_eq!(
            aside.notice.as_deref(),
            Some("Préférences non enregistrées")
        );
        assert!(list_pool_exclusions(&db).await.unwrap().is_empty());
        assert!(list_pool_swipes(&db).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn passer_une_carte_est_ecrit_pour_la_version_courante() {
        let (db, champions, cache) = (base().await, champions(), Arc::new(GenCache::default()));
        let env = Env {
            db: &db,
            champions: &champions,
            cache: &cache,
        };
        let aside = pass_of(env, "top", "Zed").await.unwrap();
        assert_eq!(
            aside.notice.as_deref(),
            Some("Zed passé jusqu'à la prochaine mise à jour")
        );
        let swipes = list_pool_swipes(&db).await.unwrap();
        assert_eq!((swipes[0].role.as_str(), swipes[0].champion_id), ("top", 2));
    }
}
