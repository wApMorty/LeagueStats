//! La colonne loadout de la draft : arbres de runes, page prévue, pages `OneTricks` au choix, plan de
//! jeu compact, page choisie à la main et envoyée au client (`/draft/runes`, `/draft/loadout`,
//! `/draft/loadout/pages`, `/draft/plan`, `/draft/loadout/manual` et `/draft/loadout/send` du client
//! Python).
//!
//! Une page n'est écrite dans le client qu'après avoir été validée contre les arbres de runes : une page
//! incomplète ou invalide est refusée sans aucune écriture.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use ls_db::repo::plans::list_game_plans;
use ls_db::repo::reference::list_champions;
use ls_domain::Role;
use ls_domain::config::draft::LOADOUT_TIMEOUT_S;
use ls_domain::view::{
    LoadoutPages, LoadoutPlan, PlanView, Refusal, RunePage, RunesPayload, SendOutcome, Unavailable,
};
use ls_draft::duel;
use ls_draft::loadout::build::{Build, trim};
use ls_draft::snapshot::DraftSnapshot;
use ls_lcu::Lcu;
use ls_live::{Command, write_page};
use ls_model::lane_indices::{expected, load_indices};
use ls_scrape::onetricks::fetch_page_value;
use ls_scrape::source::Source;
use serde_json::Value;
use tauri::State;
use tokio::sync::Mutex;

use crate::state::AppState;
use crate::views::loadout::{self, SPELLS, normalize_page, validate_page};
use crate::views::plan::{plan_view, resolve};

const NO_DRAFT: &str = "Pas de champ select en cours";

/// Une page `OneTricks` réduite par (champion, poste, vis-à-vis). Seuls les succès sont gardés : un
/// échec passager est retenté à la demande suivante.
type PageKey = (String, Option<Role>, Option<String>);

/// Les pages `OneTricks` lues pendant la session, propres à l'application. Au plus une lecture à la
/// fois : `/draft/loadout` et `/draft/plan` demandent la même page en même temps, une seule requête.
// ponytail: verrou global (deux pages par draft), un verrou par clé si des pages se chargent en masse.
#[derive(Debug, Default)]
pub(crate) struct PageCache(Mutex<BTreeMap<PageKey, Arc<Value>>>);

impl PageCache {
    /// La page de `champion` à `lane`, face à `opponent` si donné ; `None` au bout de
    /// [`LOADOUT_TIMEOUT_S`], ou si elle est absente ou illisible.
    pub(crate) async fn get<S: Source>(
        &self,
        source: &S,
        champion: &str,
        lane: Option<Role>,
        opponent: Option<&str>,
    ) -> Option<Arc<Value>> {
        let key = (champion.to_owned(), lane, opponent.map(str::to_owned));
        let mut pages = self.0.lock().await;
        if let Some(page) = pages.get(&key) {
            return Some(Arc::clone(page));
        }
        let read = fetch_page_value(source, champion, lane, opponent);
        let raw = tokio::time::timeout(Duration::from_secs_f64(LOADOUT_TIMEOUT_S), read)
            .await
            .ok()??;
        let page = Arc::new(trim(&raw)?);
        pages.insert(key, Arc::clone(&page));
        Some(page)
    }
}

/// Les deux pages d'un champion : à mon poste, puis face à mon vis-à-vis s'il est connu.
async fn pair(
    state: &AppState,
    snapshot: &DraftSnapshot,
    champion: &str,
) -> (Option<Arc<Value>>, Option<Arc<Value>>) {
    let lane = snapshot.local_role;
    let general = state.pages.get(&*state.source, champion, lane, None).await;
    let duel = match (&general, snapshot.versus.as_deref()) {
        (Some(_), Some(versus)) if !versus.is_empty() => {
            state
                .pages
                .get(&*state.source, champion, lane, Some(versus))
                .await
        }
        _ => None,
    };
    (general, duel)
}

/// Les arbres de runes de Data Dragon ; vides si le fichier n'est pas lisible.
async fn styles(state: &AppState) -> Arc<Vec<Value>> {
    state.assets.rune_styles().await.unwrap_or_default()
}

/// Le champion de l'instantané, par identifiant.
fn name_of(snapshot: &DraftSnapshot, champion_id: u32) -> Option<&str> {
    snapshot
        .champions
        .iter()
        .find(|row| row.champion_id == champion_id)
        .map(|row| row.champion.as_str())
}

/// Les arbres, les fragments et les sorts de la page de runes et de son éditeur.
#[tauri::command]
pub(crate) async fn draft_runes(state: State<'_, AppState>) -> Result<RunesPayload, Refusal> {
    Ok(loadout::runes_payload(&styles(&state).await))
}

/// La page de runes, les sorts et les objets prévus pour ce champion (`OneTricks`, ou déjà dans le
/// client).
#[tauri::command]
pub(crate) async fn draft_loadout(
    state: State<'_, AppState>,
    champion_id: u32,
) -> Result<LoadoutPlan, Refusal> {
    let Some(snapshot) = state.shared.latest().draft else {
        return Ok(LoadoutPlan::Unavailable(Unavailable::new(NO_DRAFT)));
    };
    let (general, duel) = match name_of(&snapshot, champion_id) {
        Some(name) if loadout::applied(&snapshot, champion_id).is_none() => {
            pair(&state, &snapshot, name).await
        }
        _ => (None, None),
    };
    Ok(loadout::plan(
        &snapshot,
        champion_id,
        &styles(&state).await,
        general.as_deref(),
        duel.as_deref(),
    ))
}

/// Les pages de runes `OneTricks` au choix pour ce champion, avec leurs parts.
#[tauri::command]
pub(crate) async fn draft_loadout_pages(
    state: State<'_, AppState>,
    champion_id: u32,
) -> Result<LoadoutPages, Refusal> {
    let Some(snapshot) = state.shared.latest().draft else {
        return Ok(LoadoutPages::Unavailable(Unavailable::new(NO_DRAFT)));
    };
    let (general, duel) = match name_of(&snapshot, champion_id) {
        Some(name) => pair(&state, &snapshot, name).await,
        None => (None, None),
    };
    Ok(loadout::pages(
        &snapshot,
        champion_id,
        &styles(&state).await,
        general.as_deref(),
        duel.as_deref(),
    ))
}

/// L'identifiant d'un champion de la base d'après son nom ou sa clé, casse ignorée.
fn id_of_name(
    champions: &[ls_db::repo::reference::ChampionRow],
    name: Option<&str>,
) -> Option<i64> {
    let name = name.filter(|name| !name.is_empty())?;
    champions
        .iter()
        .find(|row| row.name.eq_ignore_ascii_case(name) || row.slug.eq_ignore_ascii_case(name))
        .map(|row| row.id)
}

/// Le plan de jeu de ce champion contre mon vis-à-vis de lane ; `None` si rien n'est à montrer, jamais
/// d'erreur : la colonne loadout ne doit pas casser.
async fn plan_for(state: &AppState, champion_id: u32) -> Option<PlanView> {
    let snapshot = state.shared.latest().draft?;
    let lane = snapshot.local_role?;
    let name = name_of(&snapshot, champion_id)?;
    let versus = snapshot.versus.as_deref().filter(|name| !name.is_empty());
    let duel = match versus {
        Some(versus) => {
            let page = state
                .pages
                .get(&*state.source, name, Some(lane), Some(versus))
                .await;
            duel::read(page.as_deref())
        }
        None => None,
    };
    let db = &state.shared.db;
    let champions = list_champions(db).await.ok()?;
    let rows = list_game_plans(db).await.ok()?;
    let indices = load_indices(db).await;
    let opponent = id_of_name(&champions, versus);
    let champion = i64::from(champion_id);
    let names: HashMap<i64, String> = champions
        .iter()
        .map(|row| (row.id, row.name.clone()))
        .collect();
    let sheet = resolve(&rows, champion, lane.as_str(), opponent);
    let measured = opponent.map_or_else(Vec::new, |opponent| {
        expected(&indices, lane, champion, opponent)
    });
    let mut view = plan_view(
        sheet.as_ref(),
        &measured,
        &names,
        Some(champion),
        opponent,
        duel.as_ref(),
    );
    // Sans fiche, `plan_view` ne connaît pas le poste : le lien « l'écrire » l'emporte à l'écran Plans.
    view.role.get_or_insert_with(|| lane.as_str().to_owned());
    view.champion.is_some().then_some(view)
}

/// Le plan de jeu compact sous la page de runes ; `None` : un bloc vide, jamais la colonne cassée.
#[tauri::command]
pub(crate) async fn draft_plan(
    state: State<'_, AppState>,
    champion_id: u32,
) -> Result<Option<PlanView>, Refusal> {
    Ok(plan_for(&state, champion_id).await)
}

/// La page est modifiée à la main (l'import du lock-in s'efface) ou rétablie (il reprend).
#[tauri::command]
pub(crate) fn draft_loadout_manual(state: State<'_, AppState>, on: bool) {
    state.shared.command(Command::ManualLoadout(on));
}

/// Ce que l'écran envoie : la page rangée par l'éditeur, en listes d'identifiants.
pub(crate) struct Sent<'a> {
    pub(crate) primary: i64,
    pub(crate) sub: i64,
    pub(crate) perks: &'a [i64],
    pub(crate) shards: &'a [i64],
    pub(crate) spells: [i64; 2],
}

/// Le nom de la page écrite : « Olaf top », ou « Page » sans champion montré.
fn label_of(snapshot: Option<&DraftSnapshot>) -> String {
    let Some(snapshot) = snapshot else {
        return "Page".to_owned();
    };
    let me = snapshot.allies.iter().find(|player| player.is_local);
    let shown = me.and_then(|me| {
        let champion = if me.champion_id == 0 {
            me.hover_id
        } else {
            me.champion_id
        };
        name_of(snapshot, champion)
    });
    match shown {
        Some(name) => format!(
            "{name} {}",
            snapshot.local_role.map_or("", |lane| lane.as_str())
        )
        .trim()
        .to_owned(),
        None => "Page".to_owned(),
    }
}

/// Valide la page contre les arbres, puis l'écrit dans le client avec les sorts. Un refus avant toute
/// écriture si elle est incomplète ou invalide, ou si le client refuse tout.
pub(crate) async fn send<L: Lcu>(
    lcu: &L,
    styles: &[Value],
    snapshot: Option<&DraftSnapshot>,
    sent: &Sent<'_>,
) -> Result<SendOutcome, Refusal> {
    let mut distinct = sent.perks.to_vec();
    distinct.sort_unstable();
    distinct.dedup();
    let page: Option<RunePage> = (sent.perks.len() == 6 && distinct.len() == 6)
        .then(|| normalize_page(styles, sent.primary, sent.sub, sent.perks, sent.shards))
        .flatten();
    let Some(page) = page else {
        return Err(Refusal::new("Page de runes incomplète"));
    };
    validate_page(styles, &page)?;
    let [first, second] = sent.spells;
    if first == second
        || ![first, second]
            .iter()
            .all(|id| SPELLS.iter().any(|(known, ..)| known == id))
    {
        return Err(Refusal::new("Sorts d'invocateur invalides"));
    }
    let mut perks = vec![page.keystone];
    perks.extend(&page.rows);
    perks.extend(&page.subs);
    let build = Build {
        primary_style: page.primary,
        sub_style: page.sub,
        perks,
        shards: page.shards.clone(),
        item_blocks: Vec::new(),
        spells: [first, second],
        games: 0,
        path_games: 0,
        skills: None,
        boots: Vec::new(),
        item_sets: Vec::new(),
    };
    let failures = write_page(lcu, &build, &label_of(snapshot)).await;
    let reason = |part: &str| {
        failures
            .iter()
            .find(|(known, _)| *known == part)
            .map(|(_, reason)| (*reason).to_owned())
    };
    let outcome = SendOutcome {
        runes: reason("runes"),
        sorts: reason("sorts"),
    };
    if let (Some(runes), Some(sorts)) = (&outcome.runes, &outcome.sorts) {
        return Err(Refusal::new(format!(
            "Le client LoL a refusé la page et les sorts : {runes}; {sorts}"
        )));
    }
    Ok(outcome)
}

/// Écrit la page et les sorts choisis dans le client ; ils priment alors sur l'import du lock-in.
#[tauri::command]
pub(crate) async fn draft_loadout_send(
    state: State<'_, AppState>,
    primary: i64,
    sub: i64,
    perks: Vec<i64>,
    shards: Vec<i64>,
    spell1: i64,
    spell2: i64,
) -> Result<SendOutcome, Refusal> {
    let latest = state.shared.latest().draft;
    let sent = Sent {
        primary,
        sub,
        perks: &perks,
        shards: &shards,
        spells: [spell1, spell2],
    };
    let outcome = send(&*state.lcu, &styles(&state).await, latest.as_deref(), &sent).await?;
    state.shared.command(Command::ManualLoadout(true));
    Ok(outcome)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use ls_lcu::Method;
    use ls_scrape::error::ScrapeError;
    use serde_json::json;

    use super::*;
    use crate::commands::fake::Fake;

    /// Les arbres du client relevé (`tests/fixtures/lcu_forms/styles.json`), au format de Data Dragon.
    fn styles() -> Vec<Value> {
        let raw: Vec<Value> = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/lcu_forms/styles.json"
        ))
        .unwrap();
        raw.iter()
            .map(|style| {
                let id = style["id"].as_i64().unwrap();
                let key = style["idName"].as_str().unwrap();
                let slots: Vec<Value> = style["slots"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .take(4)
                    .map(|slot| {
                        let runes: Vec<Value> = slot["perks"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|rune| {
                                json!({
                                    "id": rune,
                                    "name": format!("Rune {rune}"),
                                    "icon": format!("perk-images/Styles/{key}/{rune}.png"),
                                })
                            })
                            .collect();
                        json!({ "runes": runes })
                    })
                    .collect();
                json!({
                    "id": id,
                    "key": key,
                    "name": style["name"],
                    "icon": format!("perk-images/Styles/{id}_{key}.png"),
                    "slots": slots,
                })
            })
            .collect()
    }

    const JINX: Sent<'static> = Sent {
        primary: 8000,
        sub: 8300,
        perks: &[8008, 8009, 8017, 8313, 8321, 9103],
        shards: &[5005, 5008, 5011],
        spells: [4, 7],
    };

    #[tokio::test]
    async fn une_page_incomplete_ou_invalide_est_refusee_sans_aucune_ecriture() {
        let lcu = Fake::new(vec![], true);
        let styles = styles();
        let refused = |sent: Sent<'static>| {
            let (lcu, styles) = (&lcu, &styles);
            async move { send(lcu, styles, None, &sent).await.unwrap_err().message }
        };
        let short = Sent {
            perks: &[8008, 8009, 8017, 8313, 8321],
            ..JINX
        };
        assert_eq!(refused(short).await, "Page de runes incomplète");
        let twice = Sent {
            perks: &[8008, 8009, 8009, 8017, 8313, 8321],
            ..JINX
        };
        assert_eq!(refused(twice).await, "Page de runes incomplète");
        // Une rune majeure de l'arbre secondaire, deux fois la même rangée au secondaire.
        let foreign = Sent {
            perks: &[9101, 8009, 9103, 8017, 8313, 8321],
            ..JINX
        };
        assert_eq!(refused(foreign).await, "Page de runes incomplète");
        let one_tree = Sent { sub: 8000, ..JINX };
        assert_eq!(refused(one_tree).await, "Page de runes incomplète");
        let shard = Sent {
            shards: &[5005, 5008, 9999],
            ..JINX
        };
        assert_eq!(refused(shard).await, "Fragment invalide");
        let spells = Sent {
            spells: [4, 4],
            ..JINX
        };
        assert_eq!(refused(spells).await, "Sorts d'invocateur invalides");
        let unknown = Sent {
            spells: [4, 999],
            ..JINX
        };
        assert_eq!(refused(unknown).await, "Sorts d'invocateur invalides");
        assert!(lcu.writes().is_empty());
        assert_eq!(lcu.reads(), 0, "rien n'est lu non plus");
    }

    #[tokio::test]
    async fn une_page_valide_part_dans_le_client_avec_les_sorts() {
        let lcu = Fake::new(
            vec![
                ("/lol-perks/v1/pages", json!([])),
                ("/lol-perks/v1/inventory", json!({"ownedPageCount": 20})),
                ("/lol-perks/v1/styles", json!([])),
                (
                    "/lol-champ-select/v1/session",
                    json!({"localPlayerCellId": 3, "myTeam": [{"cellId": 3, "spell1Id": 4, "spell2Id": 7}]}),
                ),
            ],
            true,
        );
        let outcome = send(&lcu, &styles(), None, &JINX).await.unwrap();
        assert_eq!(
            outcome,
            SendOutcome {
                runes: None,
                sorts: None
            }
        );
        let writes = lcu.writes();
        assert_eq!(writes.len(), 2, "{writes:?}");
        assert_eq!(
            (writes[0].0, writes[0].1.as_str()),
            (Method::Post, "/lol-perks/v1/pages")
        );
        let body = writes[0].2.clone().unwrap();
        assert_eq!(body["name"], "LS Page");
        assert_eq!(
            body["selectedPerkIds"],
            json!([8008, 8009, 9103, 8017, 8321, 8313, 5005, 5008, 5011])
        );
        assert_eq!(writes[1].2, Some(json!({"spell1Id": 4, "spell2Id": 7})),);
        // Le client refuse tout : un refus, avec les deux raisons.
        let lcu = Fake::new(vec![], false);
        let refusal = send(&lcu, &styles(), None, &JINX).await.unwrap_err();
        assert!(
            refusal
                .message
                .starts_with("Le client LoL a refusé la page et les sorts : "),
            "{}",
            refusal.message
        );
    }

    /// Une source qui compte ses lectures et sert la même page.
    struct Counting(AtomicUsize, bool);

    impl Source for Counting {
        async fn ddragon(&self) -> Result<String, ScrapeError> {
            Err(ScrapeError::Decode("non servi".to_owned()))
        }
        async fn build_page(
            &self,
            _: &str,
            _: Option<Role>,
            _: &str,
        ) -> Result<String, ScrapeError> {
            Err(ScrapeError::Decode("non servi".to_owned()))
        }
        async fn team(&self, _: &str, _: Role, _: &str) -> Result<String, ScrapeError> {
            Err(ScrapeError::Decode("non servi".to_owned()))
        }
        async fn onetricks_page(
            &self,
            _: &str,
            _: Option<&str>,
            _: Option<&str>,
        ) -> Result<String, ScrapeError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            if !self.1 {
                return Err(ScrapeError::Decode("hors ligne".to_owned()));
            }
            let props = json!({"firstItemStats": {"all": {}}, "patchStats": {"all": 12}});
            Ok(format!(
                r#"<script id="__NEXT_DATA__" type="application/json">{{"props":{{"pageProps":{props}}}}}</script>"#
            ))
        }
    }

    #[tokio::test]
    async fn une_page_onetricks_se_lit_une_fois_par_cle_et_un_echec_n_est_pas_garde() {
        let cache = PageCache::default();
        let source = Counting(AtomicUsize::new(0), true);
        let lane = Some(Role::Top);
        let first = cache.get(&source, "Teemo", lane, None).await.unwrap();
        assert_eq!(first["patchStats"]["all"], 12);
        cache.get(&source, "Teemo", lane, None).await.unwrap();
        assert_eq!(source.0.load(Ordering::SeqCst), 1);
        cache
            .get(&source, "Teemo", lane, Some("Darius"))
            .await
            .unwrap();
        cache
            .get(&source, "Teemo", Some(Role::Jungle), None)
            .await
            .unwrap();
        assert_eq!(source.0.load(Ordering::SeqCst), 3);
        // Un échec n'est pas retenu : la demande suivante relit.
        let down = Counting(AtomicUsize::new(0), false);
        assert!(cache.get(&down, "Ahri", lane, None).await.is_none());
        assert!(cache.get(&down, "Ahri", lane, None).await.is_none());
        assert_eq!(down.0.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn un_champion_se_retrouve_par_son_nom_ou_sa_cle_sans_la_casse() {
        use ls_db::repo::reference::ChampionRow;
        let rows = [ChampionRow {
            id: 31,
            slug: "Chogath".to_owned(),
            name: "Cho'Gath".to_owned(),
            title: None,
        }];
        assert_eq!(id_of_name(&rows, Some("chogath")), Some(31));
        assert_eq!(id_of_name(&rows, Some("CHO'GATH")), Some(31));
        assert_eq!(id_of_name(&rows, Some("Ahri")), None);
        assert_eq!(id_of_name(&rows, Some("")), None);
        assert_eq!(id_of_name(&rows, None), None);
    }
}
