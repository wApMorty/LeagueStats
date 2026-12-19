//! La colonne loadout de la draft : arbres de runes, page prévue, pages `OneTricks` au choix, plan de
//! jeu compact, page choisie à la main et envoyée au client (`/draft/runes`, `/draft/loadout`,
//! `/draft/loadout/pages`, `/draft/plan`, `/draft/loadout/manual` et `/draft/loadout/send` du client
//! Python).
//!
//! Une page n'est écrite dans le client qu'après avoir été validée contre les arbres de runes : une page
//! incomplète ou invalide est refusée sans aucune écriture.

use std::collections::HashMap;
use std::sync::Arc;

use ls_db::repo::plans::list_game_plans;
use ls_db::repo::reference::list_champions;
use ls_db::repo::settings::read_tier;
use ls_domain::ChampionId;
use ls_domain::config::DEFAULT_SCRAPE_TIER;
use ls_domain::view::{
    LoadoutPages, LoadoutPlan, PlanView, Refusal, RunePage, RunesPayload, SendOutcome, Unavailable,
};
use ls_draft::duel;
use ls_draft::loadout::build::Build;
use ls_draft::loadout::lolalytics::rune_trees;
use ls_draft::snapshot::DraftSnapshot;
use ls_lcu::Lcu;
use ls_live::{Ask, Command, Loaded, Shared, write_page};
use ls_model::lane_indices::{expected, load_indices};
use ls_scrape::source::Source;
use serde_json::Value;
use tauri::State;

use crate::state::AppState;
use crate::views::loadout::{self, SPELLS, normalize_page, validate_page};
use crate::views::plan::{plan_view, resolve};

const NO_DRAFT: &str = "Pas de champ select en cours";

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

/// La build de ce champion à mon poste, face à mon vis-à-vis s'il est connu : celle que la boucle écrit
/// au verrouillage, par le même chargeur.
async fn load<S: Source>(
    shared: &Shared,
    source: &S,
    styles: &[Value],
    snapshot: &DraftSnapshot,
    champion_id: u32,
) -> Option<Loaded> {
    let name = name_of(snapshot, champion_id)?;
    let versus = snapshot.versus.as_deref();
    let rival = snapshot
        .champions
        .iter()
        .find(|row| Some(row.champion.as_str()) == versus);
    let tier = read_tier(&shared.db).await;
    let ask = Ask {
        champion: (ChampionId(champion_id), name),
        lane: snapshot.local_role,
        opponent: rival.map(|row| (ChampionId(row.champion_id), row.champion.as_str())),
        tier: tier.as_deref().unwrap_or(DEFAULT_SCRAPE_TIER),
        trees: &rune_trees(styles),
    };
    shared.builds.load(source, &ask).await
}

/// Les arbres, les fragments et les sorts de la page de runes et de son éditeur.
#[tauri::command]
pub(crate) async fn draft_runes(state: State<'_, AppState>) -> Result<RunesPayload, Refusal> {
    Ok(loadout::runes_payload(&styles(&state).await))
}

/// La page de runes, les sorts et les objets prévus pour ce champion (`OneTricks`, `LoLalytics` en repli,
/// ou déjà dans le client).
#[tauri::command]
pub(crate) async fn draft_loadout(
    state: State<'_, AppState>,
    champion_id: u32,
) -> Result<LoadoutPlan, Refusal> {
    let Some(snapshot) = state.shared.latest().draft else {
        return Ok(LoadoutPlan::Unavailable(Unavailable::new(NO_DRAFT)));
    };
    let styles = styles(&state).await;
    let loaded = match loadout::applied(&snapshot, champion_id) {
        Some(_) => None,
        None => {
            load(
                &state.shared,
                &*state.source,
                &styles,
                &snapshot,
                champion_id,
            )
            .await
        }
    };
    let loaded = loaded.as_ref();
    Ok(loadout::plan_loaded(
        &snapshot,
        champion_id,
        &styles,
        loaded,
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
    let styles = styles(&state).await;
    let loaded = load(
        &state.shared,
        &*state.source,
        &styles,
        &snapshot,
        champion_id,
    )
    .await;
    let loaded = loaded.as_ref();
    Ok(loadout::pages_loaded(
        &snapshot,
        champion_id,
        &styles,
        loaded,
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
                .shared
                .builds
                .page(&*state.source, name, Some(lane), Some(versus))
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

    use ls_db::Db;
    use ls_domain::Role;
    use ls_lcu::Method;
    use ls_live::{Builds, Clock};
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

    /// Une source qui compte ses lectures d'`OneTricks`, le sert ou le refuse ; `LoLalytics` sert Yorick
    /// et son duel contre Aatrox.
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
        async fn stats_page(
            &self,
            slug: &str,
            _: Role,
            opponent: Option<&str>,
            _: &str,
        ) -> Result<String, ScrapeError> {
            assert_eq!(slug, "yorick");
            let page = match opponent {
                None => include_str!("../../../ls-scrape/tests/fixtures/lolalytics_yorick.html"),
                Some(_) => include_str!(
                    "../../../ls-scrape/tests/fixtures/lolalytics_yorick_vs_aatrox.html"
                ),
            };
            Ok(page.to_owned())
        }
    }

    #[tokio::test]
    async fn une_page_onetricks_se_lit_une_fois_par_cle_et_un_refus_vaut_pour_la_draft() {
        let builds = Builds::default();
        let source = Counting(AtomicUsize::new(0), true);
        let lane = Some(Role::Top);
        let first = builds.page(&source, "Teemo", lane, None).await.unwrap();
        assert_eq!(first["patchStats"]["all"], 12);
        builds.page(&source, "Teemo", lane, None).await.unwrap();
        assert_eq!(source.0.load(Ordering::SeqCst), 1);
        builds
            .page(&source, "Teemo", lane, Some("Darius"))
            .await
            .unwrap();
        builds
            .page(&source, "Teemo", Some(Role::Jungle), None)
            .await
            .unwrap();
        assert_eq!(source.0.load(Ordering::SeqCst), 3);
        // Un refus est gardé pour la draft : la suivante relit.
        let down = Counting(AtomicUsize::new(0), false);
        assert!(builds.page(&down, "Ahri", lane, None).await.is_none());
        assert!(builds.page(&down, "Ahri", lane, None).await.is_none());
        assert_eq!(down.0.load(Ordering::SeqCst), 1);
        builds.forget_refusals();
        assert!(builds.page(&down, "Ahri", lane, None).await.is_none());
        assert_eq!(down.0.load(Ordering::SeqCst), 2);
    }

    /// Yorick top face à Aatrox, rien d'écrit dans le client.
    fn yorick() -> DraftSnapshot {
        let row = |id: u32, name: &str| {
            json!({"champion_id": id, "champion": name, "roles": ["top"],
                "win_probability": null, "ban_gain": null})
        };
        serde_json::from_value(json!({
            "phase": "FINALIZATION", "kind": null, "my_turn": false, "acting_cell": null,
            "local_cell": 3, "local_role": "top", "versus": "Aatrox", "time_left_ms": null,
            "time_total_ms": null, "my_ban": null, "my_ban_hover": null, "allies": [], "enemies": [],
            "ally_bans": [], "enemy_bans": [], "recommendations": [], "skipped": [],
            "base_probability": null, "projected_probability": null, "ban_advice": [],
            "swaps": [], "swap_advice": [], "champions": [row(83, "Yorick"), row(266, "Aatrox")],
            "pool_name": null, "pool": [], "advice": null, "loadout": null, "strategy": null,
            "strategies": [], "pick_advice": null, "exposure": false,
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn en_repli_l_apercu_montre_la_build_qui_sera_ecrite_et_sa_source() {
        let shared = Shared::new(Db::open_in_memory().await.unwrap(), None, Clock::manual(0));
        let source = Counting(AtomicUsize::new(0), false);
        let styles = styles();
        let mut snapshot = yorick();
        let loaded = load(&shared, &source, &styles, &snapshot, 83).await;
        let LoadoutPlan::Ready(preview) =
            loadout::plan_loaded(&snapshot, 83, &styles, loaded.as_ref())
        else {
            panic!("aperçu indisponible");
        };
        assert_eq!(preview.source, "lolalytics");
        assert_eq!(preview.opponent.as_deref(), Some("Aatrox"));
        // Les trois pages au choix n'existent pas chez LoLalytics : la raison est dite.
        let LoadoutPages::Unavailable(none) =
            loadout::pages_loaded(&snapshot, 83, &styles, loaded.as_ref())
        else {
            panic!("pages rendues sans OneTricks");
        };
        assert!(none.reason.contains("LoLalytics"), "{}", none.reason);

        // Une fois la même build écrite, l'écran montre la même page et garde son origine.
        let build = loaded.unwrap().build;
        let blocks = build.item_blocks.iter();
        let blocks: Vec<Value> = blocks
            .map(|(title, items)| json!({"title": title, "items": items}))
            .collect();
        snapshot.loadout = Some(json!({
            "champion_id": 83, "label": "Yorick top", "source": "lolalytics",
            "primary_style": build.primary_style, "sub_style": build.sub_style,
            "perks": build.perks, "shards": build.shards, "spells": build.spells,
            "item_blocks": blocks, "games": build.games,
        }));
        let LoadoutPlan::Ready(written) = loadout::plan_loaded(&snapshot, 83, &styles, None) else {
            panic!("page écrite illisible");
        };
        assert_eq!(written.source, "client");
        assert_eq!(written.origin.as_deref(), Some("lolalytics"));
        assert_eq!(
            (
                &written.page,
                &written.spells,
                &written.items,
                written.games
            ),
            (
                &preview.page,
                &preview.spells,
                &preview.items,
                preview.games
            )
        );

        // Aucune source : la raison les nomme toutes les deux ; un champion inconnu est dit inconnu.
        let reason = |id| match loadout::plan_loaded(&yorick(), id, &styles, None) {
            LoadoutPlan::Unavailable(none) => none.reason,
            LoadoutPlan::Ready(_) => panic!("page sans source"),
        };
        assert!(reason(83).contains("OneTricks") && reason(83).contains("LoLalytics"));
        assert_eq!(reason(999), "Champion inconnu");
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
