//! La colonne loadout de la draft : les arbres de runes que dessine la page, la page prévue pour un
//! champion, les pages `OneTricks` au choix, et leur validation (`src/client/draft_loadout.py`).
//!
//! Fonctions pures : l'instantané, les arbres de Data Dragon et les pages `OneTricks` déjà lues entrent,
//! la vue de [`ls_domain::view`] sort (sonde de parité `client_loadout`). Le chargement des pages et
//! l'écriture dans le client sont à `commands/loadout.rs`.

use std::collections::{BTreeMap, BTreeSet};

use ls_domain::config::draft::LOADOUT_RUNE_PAGES;
use ls_domain::view::{
    ItemBlock, LoadoutPages, LoadoutPlan, PageChoice, PagesReady, PlanReady, Refusal, Rune,
    RunePage, RuneStyle, RunesPayload, ShardRow, SpellOption, Unavailable,
};
use ls_draft::loadout::build::{Build, adapt_to_matchup, pick_build, rune_pages};
use ls_draft::snapshot::DraftSnapshot;
use ls_live::{Loaded, Pages};
use serde_json::Value;

/// Couleur de chaque arbre, par identifiant de style Riot.
const TREE_COLORS: [(i64, &str); 5] = [
    (8000, "oklch(0.86 0.13 85)"),
    (8100, "oklch(0.70 0.21 20)"),
    (8200, "oklch(0.72 0.17 280)"),
    (8400, "oklch(0.78 0.15 150)"),
    (8300, "oklch(0.80 0.12 210)"),
];
/// Aucun site n'a donné la build.
const NO_SOURCE: &str = "Rien d'utilisable sur OneTricks ni LoLalytics pour ce champion";
/// Couleur d'un arbre que la table ne connaît pas.
const DEFAULT_COLOR: &str = "oklch(0.8 0.1 165)";

/// Les fragments : `(titre, [(identifiant Riot, nom, icône)])` par rangée.
type ShardTable = [(&'static str, [(i64, &'static str, &'static str); 3]); 3];
const SHARD_ROWS: ShardTable = [
    (
        "Offensif",
        [
            (5008, "Force adaptative", "AdaptiveForce"),
            (5005, "Vitesse d'attaque", "AttackSpeed"),
            (5007, "Accélération de compétence", "CDRScaling"),
        ],
    ),
    (
        "Flexible",
        [
            (5008, "Force adaptative", "AdaptiveForce"),
            (5010, "Vitesse de déplacement", "MovementSpeed"),
            (5001, "PV croissants", "HealthScaling"),
        ],
    ),
    (
        "Défensif",
        [
            (5011, "PV +65", "HealthPlus"),
            (5013, "Ténacité et ralentissement", "Tenacity"),
            (5001, "PV croissants", "HealthScaling"),
        ],
    ),
];

/// Les neuf sorts du mode classique : (identifiant Riot, clé Data Dragon, nom).
pub(crate) const SPELLS: [(i64, &str, &str); 9] = [
    (4, "SummonerFlash", "Flash"),
    (12, "SummonerTeleport", "Téléport"),
    (14, "SummonerDot", "Embrasement"),
    (6, "SummonerHaste", "Fantôme"),
    (3, "SummonerExhaust", "Fatigue"),
    (7, "SummonerHeal", "Soins"),
    (21, "SummonerBarrier", "Barrière"),
    (1, "SummonerBoost", "Purge"),
    (11, "SummonerSmite", "Châtiment"),
];

/// Les trois blocs d'objets montrés.
const SHOWN_BLOCKS: [&str; 3] = ["Départ", "Core", "Bottes"];

/// Un entier JSON, ou un décimal tronqué (`int()` du Python).
#[allow(clippy::cast_possible_truncation)]
fn to_int(value: &Value) -> Option<i64> {
    let number = value.as_number()?;
    number.as_i64().or_else(|| {
        let float = number.as_f64()?;
        (float.abs() < 9.0e18).then_some(float.trunc() as i64)
    })
}

/// Une page `OneTricks` non vide (la valeur de vérité d'un dictionnaire Python).
fn present(page: Option<&Value>) -> Option<&Value> {
    page.filter(|page| page.as_object().is_some_and(|fields| !fields.is_empty()))
}

/// Les arbres de Data Dragon : identifiant, nom, icône et rangées de runes `(id, nom, icône)`.
fn read_styles(styles: &[Value]) -> Vec<RuneStyle> {
    let rune = |rune: &Value| {
        Some(Rune {
            id: rune.get("id")?.as_i64()?,
            name: rune.get("name")?.as_str()?.to_owned(),
            icon: rune.get("icon")?.as_str()?.to_owned(),
        })
    };
    let style = |style: &Value| {
        let id = style.get("id")?.as_i64()?;
        let slots = style
            .get("slots")?
            .as_array()?
            .iter()
            .map(|slot| slot.get("runes")?.as_array()?.iter().map(rune).collect())
            .collect::<Option<Vec<Vec<Rune>>>>()?;
        let color = TREE_COLORS
            .iter()
            .find_map(|(known, color)| (*known == id).then_some(*color))
            .unwrap_or(DEFAULT_COLOR);
        Some(RuneStyle {
            id,
            name: style.get("name")?.as_str()?.to_owned(),
            icon: style.get("icon")?.as_str()?.to_owned(),
            color: color.to_owned(),
            slots,
        })
    };
    styles.iter().filter_map(style).collect()
}

/// Ce que la page de runes dessine : arbres (couleur, icône, rangées), fragments, sorts.
#[must_use]
pub fn runes_payload(styles: &[Value]) -> RunesPayload {
    RunesPayload {
        styles: read_styles(styles),
        shards: SHARD_ROWS
            .iter()
            .map(|(title, options)| ShardRow {
                title: (*title).to_owned(),
                options: options
                    .iter()
                    .map(|(id, name, icon)| Rune {
                        id: *id,
                        name: (*name).to_owned(),
                        icon: format!("perk-images/StatMods/StatMods{icon}Icon.png"),
                    })
                    .collect(),
            })
            .collect(),
        spells: SPELLS
            .iter()
            .map(|(id, key, name)| SpellOption {
                id: *id,
                key: (*key).to_owned(),
                name: (*name).to_owned(),
            })
            .collect(),
    }
}

/// Les identifiants des rangées de chaque arbre.
fn index(styles: &[Value]) -> BTreeMap<i64, Vec<Vec<i64>>> {
    read_styles(styles)
        .into_iter()
        .map(|style| {
            let slots = style
                .slots
                .iter()
                .map(|slot| slot.iter().map(|rune| rune.id).collect())
                .collect();
            (style.id, slots)
        })
        .collect()
}

/// Une liste de runes (dans un ordre quelconque) -> la page rangée ; `None` si elle est incomplète ou
/// ne respecte pas les arbres.
#[must_use]
pub fn normalize_page(
    styles: &[Value],
    primary: i64,
    sub: i64,
    perks: &[i64],
    shards: &[i64],
) -> Option<RunePage> {
    let trees = index(styles);
    if shards.len() != 3 {
        return None;
    }
    let (main, second) = (trees.get(&primary)?, trees.get(&sub)?);
    let chosen: BTreeSet<i64> = perks.iter().copied().collect();
    let first_chosen = |row: &Vec<i64>| row.iter().copied().find(|rune| chosen.contains(rune));
    let keystone = first_chosen(main.first()?)?;
    let rows = (1..=3)
        .map(|row| first_chosen(main.get(row)?))
        .collect::<Option<Vec<i64>>>()?;
    let subs: Vec<i64> = (1..=3)
        .filter_map(|row| second.get(row))
        .flatten()
        .copied()
        .filter(|rune| chosen.contains(rune))
        .collect();
    (subs.len() == 2).then(|| RunePage {
        primary,
        sub,
        keystone,
        rows,
        subs,
        shards: shards.to_vec(),
    })
}

/// Refuse une page qui ne respecte pas les arbres : une rune par rangée, deux rangées au secondaire,
/// des fragments permis.
///
/// # Errors
///
/// [`Refusal`] qui dit pourquoi.
pub fn validate_page(styles: &[Value], page: &RunePage) -> Result<(), Refusal> {
    let trees = index(styles);
    let (primary, sub) = (page.primary, page.sub);
    let (Some(main), Some(second)) = (trees.get(&primary), trees.get(&sub)) else {
        return Err(Refusal::new("Arbres de runes incompatibles"));
    };
    if primary == sub {
        return Err(Refusal::new("Arbres de runes incompatibles"));
    }
    if !main.first().is_some_and(|row| row.contains(&page.keystone)) {
        return Err(Refusal::new("Rune majeure invalide"));
    }
    for (row, rune) in page.rows.iter().enumerate() {
        if !main.get(row + 1).is_some_and(|slot| slot.contains(rune)) {
            return Err(Refusal::new("Rune de l'arbre principal invalide"));
        }
    }
    let rows_of_subs: Vec<Option<usize>> = page
        .subs
        .iter()
        .map(|rune| (1..=3).find(|&row| second.get(row).is_some_and(|slot| slot.contains(rune))))
        .collect();
    let distinct: BTreeSet<Option<usize>> = rows_of_subs.iter().copied().collect();
    if rows_of_subs.contains(&None) || distinct.len() != 2 {
        return Err(Refusal::new(
            "Les deux runes secondaires doivent venir de rangées différentes",
        ));
    }
    for (shard, (_, options)) in page.shards.iter().zip(SHARD_ROWS) {
        if !options.iter().any(|(id, ..)| id == shard) {
            return Err(Refusal::new("Fragment invalide"));
        }
    }
    Ok(())
}

/// Les trois blocs montrés (départ, core, bottes), titres sans le pourcentage.
fn items(build: &Build) -> Vec<ItemBlock> {
    let mut blocks: Vec<ItemBlock> = Vec::new();
    for (title, ids) in &build.item_blocks {
        let base = title.split(" (").next().unwrap_or(title);
        if SHOWN_BLOCKS.contains(&base)
            && !ids.is_empty()
            && blocks.iter().all(|block| block.title != base)
        {
            blocks.push(ItemBlock {
                title: base.to_owned(),
                ids: ids.clone(),
            });
        }
    }
    blocks
}

/// La build déjà écrite dans le client (`loadout` de l'instantané), relue comme une [`Build`].
fn applied_build(applied: &Value) -> Option<Build> {
    let ints = |key: &str| -> Option<Vec<i64>> {
        applied.get(key)?.as_array()?.iter().map(to_int).collect()
    };
    let blocks = applied
        .get("item_blocks")?
        .as_array()?
        .iter()
        .map(|block| {
            let ids = block.get("items")?.as_array()?.iter().map(to_int);
            Some((
                block.get("title")?.as_str()?.to_owned(),
                ids.collect::<Option<_>>()?,
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    let spells = ints("spells")?;
    Some(Build {
        primary_style: to_int(applied.get("primary_style")?)?,
        sub_style: to_int(applied.get("sub_style")?)?,
        perks: ints("perks")?,
        shards: ints("shards")?,
        item_blocks: blocks,
        spells: [*spells.first()?, *spells.get(1)?],
        games: to_int(applied.get("games")?)?,
        path_games: 0,
        skills: None,
        boots: Vec::new(),
        item_sets: Vec::new(),
    })
}

/// Le champion que l'instantané liste, par identifiant.
fn champion_row(
    snapshot: &DraftSnapshot,
    champion_id: u32,
) -> Option<&ls_draft::snapshot::SnapshotChampion> {
    snapshot
        .champions
        .iter()
        .find(|row| row.champion_id == champion_id)
}

/// La build écrite dans le client pour ce champion, s'il y en a une : alors aucune page `OneTricks`
/// n'est à lire pour [`plan`].
#[must_use]
pub fn applied(snapshot: &DraftSnapshot, champion_id: u32) -> Option<&Value> {
    snapshot.loadout.as_ref().filter(|loadout| {
        loadout.get("champion_id").and_then(Value::as_u64) == Some(u64::from(champion_id))
    })
}

/// Build générale, affinée au duel quand l'adversaire de lane est connu (comme l'import du lock-in) ;
/// l'adversaire n'est rendu que si la build est celle du duel.
fn onetricks_build(
    general: Option<&Value>,
    duel: Option<&Value>,
    opponent: Option<&str>,
) -> (Option<Build>, Option<String>) {
    let Some(general) = general else {
        return (None, None);
    };
    let build = pick_build(general);
    if build.is_some()
        && let Some(opponent) = opponent.filter(|name| !name.is_empty())
        && let Some((adapted, _)) = present(duel).and_then(|duel| adapt_to_matchup(general, duel))
    {
        return (Some(adapted), Some(opponent.to_owned()));
    }
    (build, None)
}

fn unavailable(reason: &str) -> Unavailable {
    Unavailable::new(reason)
}

/// La page prévue pour `champion_id` ; indisponible (avec la raison) si on ne peut pas la lire.
/// `general` et `duel` : les pages `OneTricks` du champion à mon poste, sans puis avec mon vis-à-vis
/// (inutiles si [`applied`] répond).
#[must_use]
pub fn plan(
    snapshot: &DraftSnapshot,
    champion_id: u32,
    styles: &[Value],
    general: Option<&Value>,
    duel: Option<&Value>,
) -> LoadoutPlan {
    if champion_row(snapshot, champion_id).is_none() {
        return LoadoutPlan::Unavailable(unavailable("Champion inconnu"));
    }
    let applied = applied(snapshot, champion_id);
    let (build, source, opponent) = if let Some(applied) = applied {
        (applied_build(applied), "client", None)
    } else {
        let (build, opponent) = onetricks_build(general, duel, snapshot.versus.as_deref());
        (build, "onetricks", opponent)
    };
    let Some(build) = build else {
        return LoadoutPlan::Unavailable(unavailable(
            "Page OneTricks indisponible pour ce champion",
        ));
    };
    let origin = applied.and_then(|applied| applied.get("source")?.as_str());
    ready(styles, champion_id, &build, (source, origin), opponent)
}

/// Comme [`plan`], depuis la build du chargeur commun ; `None` : aucune source ne l'a donnée (inutile si
/// [`applied`] répond).
#[must_use]
pub fn plan_loaded(
    snapshot: &DraftSnapshot,
    champion_id: u32,
    styles: &[Value],
    loaded: Option<&Loaded>,
) -> LoadoutPlan {
    if applied(snapshot, champion_id).is_some() || champion_row(snapshot, champion_id).is_none() {
        return plan(snapshot, champion_id, styles, None, None);
    }
    let Some(loaded) = loaded else {
        return LoadoutPlan::Unavailable(unavailable(NO_SOURCE));
    };
    if let Pages::OneTricks { general, duel } = &loaded.pages {
        return plan(
            snapshot,
            champion_id,
            styles,
            Some(general),
            duel.as_deref(),
        );
    }
    let opponent = snapshot.versus.clone().filter(|_| loaded.pages.has_duel());
    let source = (loaded.pages.source(), None);
    ready(styles, champion_id, &loaded.build, source, opponent)
}

/// La page de `build`, rangée par les arbres ; `source` : d'où elle vient, puis son site si elle est déjà
/// dans le client.
fn ready(
    styles: &[Value],
    champion_id: u32,
    build: &Build,
    (source, origin): (&str, Option<&str>),
    opponent: Option<String>,
) -> LoadoutPlan {
    let Some(page) = normalize_page(
        styles,
        build.primary_style,
        build.sub_style,
        &build.perks,
        &build.shards,
    ) else {
        return LoadoutPlan::Unavailable(unavailable("Arbres de runes indisponibles"));
    };
    LoadoutPlan::Ready(Box::new(PlanReady {
        available: true,
        source: source.to_owned(),
        origin: origin.map(str::to_owned),
        champion_id,
        games: build.games,
        opponent,
        page,
        spells: build.spells.to_vec(),
        items: items(build),
    }))
}

/// Comme [`pages`], depuis les pages du chargeur commun ; `LoLalytics` ne publie que des runes une à une.
#[must_use]
pub fn pages_loaded(
    snapshot: &DraftSnapshot,
    champion_id: u32,
    styles: &[Value],
    loaded: Option<&Loaded>,
) -> LoadoutPages {
    let (general, duel) = match loaded.map(|loaded| &loaded.pages) {
        Some(Pages::OneTricks { general, duel }) => (Some(&**general), duel.as_deref()),
        Some(Pages::LoLalytics { .. }) => {
            return LoadoutPages::Unavailable(unavailable(
                "Build tirée de LoLalytics, qui ne publie pas de pages de runes complètes",
            ));
        }
        None if champion_row(snapshot, champion_id).is_some() => {
            return LoadoutPages::Unavailable(unavailable(NO_SOURCE));
        }
        None => (None, None),
    };
    pages(snapshot, champion_id, styles, general, duel)
}

/// `round(share * games)` du Python : l'arrondi va au pair.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn parts(share: f64, games: i64) -> i64 {
    (share * games as f64).round_ties_even() as i64
}

/// Les pages `OneTricks` au choix pour `champion_id` ; indisponible (avec la raison) sinon.
#[must_use]
pub fn pages(
    snapshot: &DraftSnapshot,
    champion_id: u32,
    styles: &[Value],
    general: Option<&Value>,
    duel: Option<&Value>,
) -> LoadoutPages {
    if champion_row(snapshot, champion_id).is_none() {
        return LoadoutPages::Unavailable(unavailable("Champion inconnu"));
    }
    let (build, opponent) = onetricks_build(general, duel, snapshot.versus.as_deref());
    let (Some(build), Some(general)) = (build, general) else {
        return LoadoutPages::Unavailable(unavailable(
            "Page OneTricks indisponible pour ce champion",
        ));
    };
    let duel = opponent.as_ref().and(present(duel));
    let total = |page: &Value| to_int(page.get("patchStats")?.get("all")?);
    let Some(games) = total(general) else {
        return LoadoutPages::Unavailable(unavailable(
            "Page OneTricks indisponible pour ce champion",
        ));
    };
    let duel_games = duel.and_then(total);
    let listed: Vec<PageChoice> = rune_pages(general, &build, duel, LOADOUT_RUNE_PAGES)
        .into_iter()
        .filter_map(|candidate| {
            let page = normalize_page(
                styles,
                candidate.primary_style,
                candidate.sub_style,
                &candidate.perks,
                &build.shards,
            )?;
            Some(PageChoice {
                page,
                share: candidate.share,
                games: candidate.share.map(|share| parts(share, games)),
                duel_share: candidate.duel_share,
                duel_games: candidate
                    .duel_share
                    .zip(duel_games)
                    .map(|(share, games)| parts(share, games)),
            })
        })
        .collect();
    if listed.is_empty() {
        return LoadoutPages::Unavailable(unavailable("Aucune page de runes lisible"));
    }
    LoadoutPages::Ready(Box::new(PagesReady {
        available: true,
        champion_id,
        games,
        opponent,
        duel_games,
        shards: build.shards.clone(),
        pages: listed,
    }))
}
