//! Build ([`crate::Builds`]) écrite dans le client au lock-in, affinée quand le vis-à-vis est connu
//! (`draft/loadout_import.py`, `loadout_lcu.py`, SPEC-15 et SPEC-60).
//!
//! Runes, sets d'objets et sorts s'écrivent chacun de leur côté : l'échec de l'un n'empêche pas les
//! autres. Seuls la page et les sets préfixés [`LOADOUT_PREFIX`] sont supprimés ou remplacés ; ceux du
//! joueur ne sont jamais touchés.

use std::collections::BTreeMap;
use std::sync::Arc;

use ls_db::repo::settings::read_tier;
use ls_domain::config::DEFAULT_SCRAPE_TIER;
use ls_domain::config::draft::LOADOUT_PREFIX;
use ls_domain::{ChampionId, Role};
use ls_draft::loadout::build::{Block, Build, Substitution, option_name};
use ls_draft::loadout::lolalytics::{Trees, rune_trees};
use ls_draft::loadout::target::{Applied, Target, should_write};
use ls_draft::state::DraftState;
use ls_lcu::{Lcu, Method};
use ls_scrape::source::Source;
use serde_json::{Map, Value, json};

use crate::builds::{Ask, Pages};
use crate::draft::Setup;
use crate::monitor::Monitor;

/// Sort « Flash ».
const FLASH: i64 = 4;

/// Les touches des compétences, dans l'ordre des indices d'`OneTricks`.
const SKILL_KEYS: [&str; 4] = ["Q", "W", "E", "R"];

/// Ce que la boucle a écrit dans le client pendant cette draft.
#[derive(Debug, Default)]
pub(crate) struct Loadout {
    /// Page choisie à la main : elle prime sur l'import, en draft comme en partie (SPEC-21).
    manual: bool,
    /// Dernière cible tentée : une seule tentative par cible.
    last: Option<Target>,
    /// La dernière tentative a échoué : l'écran montre encore l'alerte.
    failed: bool,
    /// Build écrite.
    applied: Option<Applied>,
    /// Son libellé (« Olaf top »).
    label: String,
    /// Sa source, `onetricks` ou `lolalytics`.
    source: &'static str,
    /// Substitutions du duel, compétences, bottes et noms d'objets, pour l'écran.
    details: Map<String, Value>,
}

/// Une build calculée, pas encore écrite.
struct Computed {
    target: Applied,
    label: String,
    /// `onetricks` ou `lolalytics`.
    source: &'static str,
    substitutions: Vec<Substitution>,
    /// Page générale `OneTricks`, avec les noms d'objets propres au duel ; en repli, les noms du client
    /// au même format.
    page: Value,
}

impl Computed {
    fn item_name(&self, item: i64) -> String {
        let id = item.to_string();
        let name = self.page["itemData"].get(&id).and_then(Value::as_str);
        name.map_or_else(|| id.clone(), str::to_owned)
    }

    /// Substitutions du duel (catégorie, ancien, nouveau, parts, raison), compétences, bottes et noms.
    fn details(&self) -> Map<String, Value> {
        let build = &self.target.build;
        let option = |category: &str, ids: &[i64]| option_name(&self.page, category, ids);
        let substitutions: Vec<Value> = self
            .substitutions
            .iter()
            .map(|sub| {
                json!({
                    "category": sub.category,
                    "old": option(&sub.category, &sub.old),
                    "new": option(&sub.category, &sub.new),
                    "duel_share": sub.duel_share,
                    "general_share": sub.general_share,
                    "general_listed": sub.general_listed,
                    "duel_games": sub.duel_games,
                    "reason": format!(
                        "{:.0}% vs {}{:.0}% en général ({} parties)",
                        sub.duel_share * 100.0,
                        if sub.general_listed { "" } else { "<" },
                        sub.general_share * 100.0,
                        sub.duel_games,
                    ),
                })
            })
            .collect();
        let skills = build.skills.as_ref().map(|(order, playrate, levels)| {
            let keys = order.iter().filter_map(|&i| usize::try_from(i).ok());
            let keys: Vec<&str> = keys.filter_map(|i| SKILL_KEYS.get(i).copied()).collect();
            json!({"max_order": keys, "playrate": playrate, "levels": levels})
        });
        let items = build.item_blocks.iter().flat_map(|(_, items)| items);
        let names: Map<String, Value> = items
            .filter_map(|item| {
                let id = item.to_string();
                let name = self.page["itemData"].get(&id)?.clone();
                Some((id, name))
            })
            .collect();
        Map::from_iter([
            ("substitutions".to_owned(), json!(substitutions)),
            ("skills".to_owned(), json!(skills)),
            ("boots".to_owned(), json!(build.boots)),
            ("item_names".to_owned(), Value::Object(names)),
        ])
    }
}

impl Loadout {
    /// Champion de la build écrite.
    pub(crate) fn champion(&self) -> Option<ChampionId> {
        self.applied.as_ref().map(|applied| applied.champion)
    }

    /// Ce qui est écrit dans le client, pour l'écran ; `None` avant le lock-in. `with_duel` ajoute les
    /// substitutions du duel, les compétences et les noms d'objets.
    pub(crate) fn describe(&self, with_duel: bool) -> Option<Value> {
        let applied = self.applied.as_ref()?;
        let build = &applied.build;
        let blocks = build.item_blocks.iter();
        let blocks: Vec<Value> = blocks
            .map(|(title, items)| json!({"title": title, "items": items}))
            .collect();
        let mut state = json!({
            "champion_id": applied.champion.0,
            "label": self.label,
            "source": self.source,
            "primary_style": build.primary_style,
            "sub_style": build.sub_style,
            "perks": build.perks,
            "shards": build.shards,
            "spells": build.spells,
            "item_blocks": blocks,
            "games": build.games,
        });
        if let Some(fields) = state.as_object_mut().filter(|_| with_duel) {
            fields.extend(self.details.clone());
        }
        Some(state)
    }

    /// La page est choisie à la main, ou rendue à l'import, qui la refait au prochain passage.
    pub(crate) fn set_manual(&mut self, manual: bool) {
        if self.manual && !manual {
            *self = Self::default();
        }
        self.manual = manual;
    }

    fn set(&mut self, computed: Computed) {
        self.details = computed.details();
        self.label = computed.label;
        self.source = computed.source;
        self.applied = Some(computed.target);
    }
}

impl<L: Lcu + 'static, S: Source + Send + 'static> Monitor<L, S> {
    /// Écrit la build de mon champion verrouillé, une fois par (champion, poste, vis-à-vis).
    pub(crate) async fn import_loadout(
        &mut self,
        setup: &Setup,
        session: &Value,
        state: &DraftState,
    ) {
        if self.draft.loadout.manual {
            return;
        }
        let last = self.draft.loadout.last;
        let Some(target) = Target::next(session, state, setup.lane, last.as_ref()) else {
            return;
        };
        self.draft.loadout.last = Some(target);
        let Some(computed) = Box::pin(self.compute(setup, target)).await else {
            self.draft.loadout.failed = true;
            return;
        };
        let write = should_write(&computed.target, self.draft.loadout.applied.as_ref());
        let failures = if write {
            apply_build(&*self.lcu, &computed).await
        } else {
            Vec::new()
        };
        if std::mem::take(&mut self.draft.loadout.failed) && failures.is_empty() {
            let label = &computed.label;
            self.shared
                .alert(format!("Build finalement importée pour {label}"));
        }
        if !write {
            return;
        }
        for (part, reason) in &failures {
            self.shared
                .alert(format!("Build {}, {part} : {reason}", computed.label));
        }
        if failures.len() < 3 {
            let games = computed.target.build.games;
            let Computed { label, source, .. } = &computed;
            tracing::info!("[OK] Build importée : {label} ({games} parties, {source})");
        }
        self.draft.loadout.set(computed);
    }

    /// Recalcule la build pour un autre poste ou vis-à-vis, sans rien écrire dans le client : en partie,
    /// les runes ne changent plus, seul l'écran suit (SPEC-27). Faux si la page manque : la build
    /// d'avant est gardée ; de même si elle est choisie à la main.
    pub(crate) async fn retarget_loadout(&mut self, setup: &Setup, target: Target) -> bool {
        if self.draft.loadout.manual {
            return false;
        }
        match Box::pin(self.compute(setup, target)).await {
            Some(computed) => {
                self.draft.loadout.set(computed);
                true
            }
            None => false,
        }
    }

    /// Build de `target`, adaptée au duel si sa page est là : `OneTricks`, sinon `LoLalytics`. `None`, et
    /// une alerte, si aucun des deux ne la donne.
    /// À appeler sur le tas (`Box::pin`) : la lecture des deux sites alourdirait sinon toute la boucle.
    async fn compute(&mut self, setup: &Setup, target: Target) -> Option<Computed> {
        let Target {
            champion,
            lane,
            opponent,
        } = target;
        let name = setup.name(champion);
        let label = lane.map_or(name.clone(), |lane| format!("{name} {}", lane.as_str()));
        let rival = opponent.map(|id| (id, setup.name(id)));
        let styles = self.lcu.get("/lol-perks/v1/styles").await.value();
        let trees = rune_trees(
            styles
                .as_ref()
                .and_then(Value::as_array)
                .map_or(&[], Vec::as_slice),
        );
        let tier = read_tier(&self.shared.db).await;
        let ask = Ask {
            champion: (champion, &name),
            lane,
            opponent: rival.as_ref().map(|(id, name)| (*id, name.as_str())),
            tier: tier.as_deref().unwrap_or(DEFAULT_SCRAPE_TIER),
            trees: &trees,
        };
        let Some(loaded) = self.shared.builds.load(&*self.source, &ask).await else {
            self.shared.alert(format!(
                "Build non importée pour {label} : rien d'utilisable sur OneTricks ni LoLalytics"
            ));
            return None;
        };
        if let Some((_, rival)) = rival.filter(|_| !loaded.pages.has_duel()) {
            tracing::info!("[INFO] Duel vs {rival} : page indisponible, build générale");
        }
        let source = loaded.pages.source();
        let page = match loaded.pages {
            Pages::OneTricks { general, duel } => {
                let mut page = (*general).clone();
                if let Some(duel) = duel {
                    // Un premier objet propre au duel a son nom dans la page du duel seulement.
                    let mut names = duel["itemData"].as_object().cloned().unwrap_or_default();
                    names.extend(general["itemData"].as_object().cloned().unwrap_or_default());
                    page["itemData"] = Value::Object(names);
                }
                page
            }
            Pages::LoLalytics { .. } => names_page(&*self.lcu, &trees).await,
        };
        Some(Computed {
            target: Applied {
                champion,
                lane,
                build: loaded.build,
            },
            label,
            source,
            substitutions: loaded.substitutions,
            page,
        })
    }

    /// Page `OneTricks` réduite, lue une seule fois par session.
    pub(crate) async fn page(
        &self,
        setup: &Setup,
        champion: ChampionId,
        lane: Option<Role>,
        opponent: Option<ChampionId>,
    ) -> Option<Arc<Value>> {
        let (champion, opponent) = (setup.name(champion), opponent.map(|id| setup.name(id)));
        let builds = &self.shared.builds;
        let read = builds.page(&*self.source, &champion, lane, opponent.as_deref());
        read.await
    }
}

/// Écrit une page de runes et deux sorts choisis à la main, indépendamment ; rend ce qui a échoué
/// (`"runes"`, `"sorts"`) avec la raison. La page s'appelle [`LOADOUT_PREFIX`] suivi de `label` : les
/// pages du joueur ne sont jamais touchées. L'appelant dépose ensuite
/// [`Command::ManualLoadout`](crate::Command::ManualLoadout), sans quoi l'import l'écraserait.
pub async fn write_page<L: Lcu>(
    lcu: &L,
    build: &Build,
    label: &str,
) -> Vec<(&'static str, &'static str)> {
    let outcome = [
        ("runes", apply_runes(lcu, build, label).await),
        ("sorts", apply_spells(lcu, build.spells).await),
    ];
    failures(outcome)
}

fn failures<const N: usize>(
    outcome: [(&'static str, Result<(), &'static str>); N],
) -> Vec<(&'static str, &'static str)> {
    outcome
        .into_iter()
        .filter_map(|(part, done)| Some((part, done.err()?)))
        .collect()
}

/// Les trois écritures, indépendantes ; rend celles qui ont échoué, avec la raison.
async fn apply_build<L: Lcu>(lcu: &L, computed: &Computed) -> Vec<(&'static str, &'static str)> {
    let build = &computed.target.build;
    let outcome = [
        ("runes", apply_runes(lcu, build, &computed.label).await),
        ("objets", apply_items(lcu, computed).await),
        ("sorts", apply_spells(lcu, build.spells).await),
    ];
    failures(outcome)
}

fn owned_by_coach(element: &Value, field: &str) -> bool {
    let name = element.get(field).and_then(Value::as_str);
    name.is_some_and(|name| name.starts_with(LOADOUT_PREFIX))
}

/// Les noms d'objets, de runes et de sorts du client, au format des pages `OneTricks` réduites. Une
/// table absente laisse les identifiants.
async fn names_page<L: Lcu>(lcu: &L, trees: &Trees) -> Value {
    let table = async |name: &str| -> BTreeMap<i64, String> {
        let path = format!("/lol-game-data/assets/v1/{name}.json");
        let rows = lcu.get(&path).await.value();
        let rows = rows
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        rows.filter_map(|row| Some((row["id"].as_i64()?, row["name"].as_str()?.to_owned())))
            .collect()
    };
    let (items, runes, spells) =
        tokio::join!(table("items"), table("perks"), table("summoner-spells"));
    let mut styles: BTreeMap<i64, [Vec<Value>; 4]> = BTreeMap::new();
    for (rune, (style, row)) in trees {
        if let Some(slot) = styles.entry(*style).or_default().get_mut(*row) {
            slot.push(json!({"id": rune, "name": runes.get(rune)}));
        }
    }
    let styles: Map<String, Value> = styles
        .into_iter()
        .map(|(style, slots)| {
            let slots = slots.map(|runes| json!({"runes": runes}));
            (style.to_string(), json!({"slots": slots}))
        })
        .collect();
    json!({"itemData": items, "summonerSpells": spells, "runes": {"subStyle": styles}})
}

/// Remplace la page du coach ; ne touche jamais aux pages du joueur.
async fn apply_runes<L: Lcu>(lcu: &L, build: &Build, label: &str) -> Result<(), &'static str> {
    const PAGES: &str = "/lol-perks/v1/pages";
    let pages = lcu.get(PAGES).await.value();
    let Some(pages) = pages.as_ref().and_then(Value::as_array) else {
        return Err("pages de runes illisibles");
    };
    let (ours, theirs): (Vec<&Value>, Vec<&Value>) =
        pages.iter().partition(|page| owned_by_coach(page, "name"));
    for id in ours.iter().filter_map(|page| page.get("id")?.as_i64()) {
        let path = format!("{PAGES}/{id}");
        lcu.request(Method::Delete, &path, None).await;
    }
    let deletable = |page: &&&Value| page["isDeletable"].as_bool() == Some(true);
    let used = theirs.iter().filter(deletable).count() as u64;
    let inventory = lcu.get("/lol-perks/v1/inventory").await.value();
    let owned = inventory.and_then(|i| i.get("ownedPageCount")?.as_u64());
    if owned.is_some_and(|owned| used >= owned) {
        return Err("aucun emplacement de page de runes libre");
    }
    let mut perks = ordered_perks(lcu, build).await;
    perks.extend(&build.shards);
    let body = json!({
        "name": format!("{LOADOUT_PREFIX}{label}"),
        "primaryStyleId": build.primary_style,
        "subStyleId": build.sub_style,
        "selectedPerkIds": perks,
        "current": true,
    });
    let created = lcu.request(Method::Post, PAGES, Some(&body)).await.value();
    created
        .map(|_| ())
        .ok_or("page de runes refusée par le client")
}

/// Runes rangées par emplacement, arbre principal puis secondaire : l'ordre qu'attend le client, quand
/// `OneTricks` les donne triées par identifiant. Sans styles lisibles, l'ordre reçu.
async fn ordered_perks<L: Lcu>(lcu: &L, build: &Build) -> Vec<i64> {
    let styles = lcu.get("/lol-perks/v1/styles").await.value();
    let read = || -> Option<Vec<i64>> {
        let styles = styles.as_ref()?.as_array()?;
        let mut ordered = Vec::new();
        for id in [build.primary_style, build.sub_style] {
            let style = styles.iter().find(|s| s["id"].as_i64() == Some(id))?;
            for slot in style.get("slots")?.as_array()? {
                let perks = slot.get("perks")?.as_array()?.iter();
                let perks = perks.filter_map(Value::as_i64);
                ordered.extend(perks.filter(|perk| build.perks.contains(perk)));
            }
        }
        let sorted = |perks: &[i64]| {
            let mut perks = perks.to_vec();
            perks.sort_unstable();
            perks
        };
        (sorted(&ordered) == sorted(&build.perks)).then_some(ordered)
    };
    read().unwrap_or_else(|| build.perks.clone())
}

/// Remplace les sets du coach par un set par build classée ; ceux du joueur sont renvoyés à l'identique.
async fn apply_items<L: Lcu>(lcu: &L, computed: &Computed) -> Result<(), &'static str> {
    let summoner = lcu.current_summoner().await.value();
    // Un nombre chez le client, un jeton (`n0001`) dans un enregistrement anonymisé.
    let summoner = match summoner.as_ref().and_then(|s| s.get("summonerId")) {
        Some(Value::Number(id)) => id.to_string(),
        Some(Value::String(id)) => id.clone(),
        _ => return Err("invocateur inconnu"),
    };
    let path = format!("/lol-item-sets/v1/item-sets/{summoner}/sets");
    let Some(Value::Object(mut current)) = lcu.get(&path).await.value() else {
        return Err("sets d'objets illisibles");
    };
    let mut sets = match current.remove("itemSets") {
        Some(Value::Array(sets)) => sets,
        None | Some(Value::Null) => Vec::new(),
        Some(_) => return Err("sets d'objets illisibles"),
    };
    sets.retain(|set| !owned_by_coach(set, "title"));
    let Applied {
        champion, build, ..
    } = &computed.target;
    let title = format!("{LOADOUT_PREFIX}{}", computed.label);
    if build.item_sets.is_empty() {
        sets.push(item_set(&build.item_blocks, &title, 0, *champion));
    }
    for (index, set) in build.item_sets.iter().enumerate() {
        let first = computed.item_name(set.first_item);
        let title = format!("{title} {} {first}", index + 1);
        sets.push(item_set(&set.blocks, &title, index, *champion));
    }
    current.insert("itemSets".to_owned(), Value::Array(sets));
    let body = Value::Object(current);
    let saved = lcu.request(Method::Put, &path, Some(&body)).await.value();
    saved
        .map(|_| ())
        .ok_or("sets d'objets refusés par le client")
}

/// Un set d'objets au format du client. Un objet répété dans un bloc y figure une fois, avec son
/// compte.
fn item_set(blocks: &[Block], title: &str, sortrank: usize, champion: ChampionId) -> Value {
    let blocks: Vec<Value> = blocks
        .iter()
        .filter(|(_, items)| !items.is_empty())
        .map(|(title, items)| {
            let mut counts: Vec<(i64, u32)> = Vec::new();
            for &item in items {
                match counts.iter_mut().find(|(id, _)| *id == item) {
                    Some((_, count)) => *count += 1,
                    None => counts.push((item, 1)),
                }
            }
            let items: Vec<Value> = counts
                .iter()
                .map(|(id, count)| json!({"id": id.to_string(), "count": count}))
                .collect();
            json!({"type": title, "items": items})
        })
        .collect();
    json!({
        "uid": uuid::Uuid::new_v4().to_string(),
        "title": title,
        "type": "custom",
        "map": "any",
        "mode": "any",
        "priority": false,
        "sortrank": sortrank,
        "startedFrom": "blank",
        "associatedChampions": [champion.0],
        "associatedMaps": [],
        "blocks": blocks,
    })
}

/// Mes deux sorts dans la session de champ select.
async fn my_spells<L: Lcu>(lcu: &L) -> [Option<i64>; 2] {
    let session = lcu.champ_select_session().await.value();
    let me = session.as_ref().and_then(|session| {
        let cell = session.get("localPlayerCellId")?.as_i64()?;
        let team = session.get("myTeam")?.as_array()?;
        team.iter().find(|p| p["cellId"].as_i64() == Some(cell))
    });
    ["spell1Id", "spell2Id"].map(|key| me?.get(key)?.as_i64())
}

/// Pose les sorts en gardant Flash sur la touche où le joueur l'avait.
async fn apply_spells<L: Lcu>(lcu: &L, spells: [i64; 2]) -> Result<(), &'static str> {
    let mut spells = spells;
    let before = my_spells(lcu).await;
    if let Some(slot) = spells.iter().position(|&spell| spell == FLASH)
        && before[1 - slot] == Some(FLASH)
    {
        spells.swap(0, 1);
    }
    let path = "/lol-champ-select/v1/session/my-selection";
    let body = json!({"spell1Id": spells[0], "spell2Id": spells[1]});
    let done = lcu.request(Method::Patch, path, Some(&body)).await.value();
    if done.is_none() {
        return Err("sorts refusés par le client");
    }
    // Relu dans la session : accepté puis ignoré (fin de draft) doit se voir.
    if my_spells(lcu).await != spells.map(Some) {
        return Err("sorts ignorés par le client");
    }
    Ok(())
}
