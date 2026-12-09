//! Import des fichiers JSON personnels de la version Python (SPEC-62 §4.3, §4.5) : pools,
//! préférences, calibration, modèle. Lecture par `serde_json`, conversion en lignes des dépôts,
//! avertissements dans le rapport ; aucune écriture ici.
//!
//! Règles (plan 318, décision « rôles des pools ») : `mid` → `middle` et `adc` → `bottom`, comme
//! `_ROLE_TO_LANE` du Python ; les cinq postes tels quels ; toute autre valeur → sans poste.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::report::ImportReport;
use super::{ImportError, LegacySource, Scope, parse_timestamp_ms};
use crate::repo::artifacts::ArtifactRow;
use crate::repo::pools::{PoolChampionRow, PoolExclusionRow, PoolRow, PoolSwipeRow, RolePoolRow};
use crate::repo::settings::{SettingsRow, StrategyRow};

/// Fichier des pools personnalisés.
const POOLS_FILE: &str = "champion_pools.json";
/// Fichier des préférences de l'utilisateur.
const PREFS_FILE: &str = "user_prefs.json";
/// Fichier de calibration appliquée, facultatif.
const CALIBRATION_FILE: &str = "calibration.json";
/// Clés de `user_prefs.json` reprises ; les autres sont signalées.
const PREFERENCE_KEYS: &[&str] = &[
    "auto_hover",
    "auto_accept_queue",
    "auto_ban_hover",
    "pool_name",
    "pools_by_role",
    "motion",
    "active_strategy",
    "strategies",
    "pool_swipe",
    "pool_exclusions",
    "meta_lane",
    "scrape_tier",
];

/// Lignes issues des JSON, prêtes à écrire, plus le nombre d'entrées lues par table.
#[derive(Debug, Default)]
pub(crate) struct JsonRows {
    pub pools: Vec<PoolRow>,
    pub pool_champions: Vec<PoolChampionRow>,
    pub role_pools: Vec<RolePoolRow>,
    pub pool_exclusions: Vec<PoolExclusionRow>,
    pub pool_swipes: Vec<PoolSwipeRow>,
    pub settings: Option<SettingsRow>,
    pub strategies: Vec<StrategyRow>,
    pub artifacts: Vec<ArtifactRow>,
    /// Entrées lues par table de destination.
    pub read: BTreeMap<&'static str, usize>,
}

#[derive(Deserialize)]
struct PoolsFile {
    #[serde(default)]
    custom_pools: Vec<PoolJson>,
}

#[derive(Deserialize)]
struct PoolJson {
    name: String,
    #[serde(default)]
    champions: Vec<String>,
    description: Option<String>,
    role: Option<String>,
    created_by: Option<String>,
    tags: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct PrefsFile {
    auto_hover: Option<bool>,
    auto_accept_queue: Option<bool>,
    auto_ban_hover: Option<bool>,
    pool_name: Option<String>,
    pools_by_role: Option<BTreeMap<String, String>>,
    motion: Option<String>,
    active_strategy: Option<String>,
    #[serde(default)]
    strategies: Vec<StrategyJson>,
    pool_swipe: Option<SwipeJson>,
    pool_exclusions: Option<BTreeMap<String, Vec<String>>>,
    meta_lane: Option<String>,
    scrape_tier: Option<String>,
}

#[derive(Deserialize)]
struct StrategyJson {
    name: String,
    force: f64,
    duel: f64,
    other: f64,
    synergy: f64,
    mastery: f64,
    search: bool,
}

#[derive(Deserialize)]
struct SwipeJson {
    version: String,
    #[serde(default)]
    passed: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct ModelFile {
    meta: ModelMeta,
}

#[derive(Deserialize)]
struct ModelMeta {
    trained: String,
}

#[derive(Deserialize)]
struct CalibrationFile {
    #[serde(rename = "MODEL_VERSION")]
    model_version: String,
}

/// Poste d'une valeur de pool, de préférence ou de méta : `mid` et `adc` ramenés aux postes
/// du schéma (`_ROLE_TO_LANE` du Python). `None` si la valeur n'est pas un poste.
#[must_use]
pub(crate) fn lane_role(value: &str) -> Option<&'static str> {
    match value {
        "top" => Some("top"),
        "jungle" => Some("jungle"),
        "middle" | "mid" => Some("middle"),
        "bottom" | "adc" => Some("bottom"),
        "support" => Some("support"),
        _ => None,
    }
}

/// Lit les JSON personnels du périmètre `personal` et les convertit. Les absences de fichier
/// ne sont pas des erreurs : un `[INFO]` dans `report`, rien d'importé pour ce fichier.
///
/// `slugs` associe chaque `champions.slug` de la destination à son `ChampionId`.
///
/// # Errors
///
/// [`ImportError::Io`] (lecture, ou `--model` absent), [`ImportError::Json`] (JSON invalide ou
/// champ requis absent), [`ImportError::BadTimestamp`] (horodatage illisible).
pub(crate) fn read(
    src: &LegacySource,
    slugs: &BTreeMap<String, i64>,
    scope: Scope,
    report: &mut ImportReport,
) -> Result<JsonRows, ImportError> {
    let mut out = JsonRows::default();
    if !scope.personal {
        return Ok(out);
    }
    match &src.json_dir {
        Some(dir) => {
            let ids = pools(dir, slugs, report, &mut out)?;
            preferences(dir, &ids, slugs, report, &mut out)?;
            calibration(dir, report, &mut out)?;
        }
        None => report
            .infos
            .push("aucun --json-dir : pools, préférences et calibration non importés".into()),
    }
    match &src.model {
        Some(model) => winprob(model, &mut out)?,
        None => report
            .infos
            .push("aucun --model : artefact winprob non importé".into()),
    }
    Ok(out)
}

/// Contenu du fichier, ou `None` s'il est absent.
fn read_optional(path: &Path) -> Result<Option<String>, ImportError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(io_error(path, source)),
    }
}

fn io_error(path: &Path, source: std::io::Error) -> ImportError {
    ImportError::Io {
        path: path.to_owned(),
        source,
    }
}

fn parse<T: DeserializeOwned>(path: &Path, text: &str) -> Result<T, ImportError> {
    serde_json::from_str(text).map_err(|source| ImportError::Json {
        path: path.to_owned(),
        source,
    })
}

fn count(out: &mut JsonRows, table: &'static str, n: usize) {
    *out.read.entry(table).or_insert(0) += n;
}

/// Pools (`custom_pools`) : `pools` et `pool_champions`. Rend les identifiants par nom de pool.
fn pools(
    dir: &Path,
    slugs: &BTreeMap<String, i64>,
    report: &mut ImportReport,
    out: &mut JsonRows,
) -> Result<BTreeMap<String, i64>, ImportError> {
    let path: PathBuf = dir.join(POOLS_FILE);
    let Some(text) = read_optional(&path)? else {
        report
            .infos
            .push(format!("{POOLS_FILE} absent : aucun pool importé"));
        return Ok(BTreeMap::new());
    };
    let file: PoolsFile = parse(&path, &text)?;
    count(out, "pools", file.custom_pools.len());
    let mut ids = BTreeMap::new();
    for (id, pool) in (1_i64..).zip(&file.custom_pools) {
        ids.insert(pool.name.clone(), id);
        let role = match pool.role.as_deref() {
            None => None,
            Some(value) => {
                let mapped = lane_role(value);
                if mapped.is_none() {
                    report.warnings.push(format!(
                        "pool « {} » : rôle « {value} » inconnu, pool importé sans poste",
                        pool.name
                    ));
                }
                mapped.map(str::to_owned)
            }
        };
        if let Some(by) = &pool.created_by
            && by != "user"
        {
            report.warnings.push(format!(
                "pool « {} » : created_by « {by} » ignoré (valeur importée : user)",
                pool.name
            ));
        }
        if let Some(tags) = &pool.tags
            && !tags.as_array().is_some_and(Vec::is_empty)
        {
            report
                .warnings
                .push(format!("pool « {} » : tags {tags} ignorés", pool.name));
        }
        out.pools.push(PoolRow {
            id,
            name: pool.name.clone(),
            role,
            description: pool.description.clone(),
        });
        count(out, "pool_champions", pool.champions.len());
        let mut seen = BTreeSet::new();
        let mut position = 0_i64;
        for name in &pool.champions {
            let Some(&champion_id) = slugs.get(name) else {
                report.warnings.push(format!(
                    "pool « {} » : champion « {name} » inconnu, ignoré",
                    pool.name
                ));
                continue;
            };
            if !seen.insert(champion_id) {
                report.warnings.push(format!(
                    "pool « {} » : champion « {name} » en double, ignoré",
                    pool.name
                ));
                continue;
            }
            out.pool_champions.push(PoolChampionRow {
                pool_id: id,
                position,
                champion_id,
            });
            position += 1;
        }
    }
    Ok(ids)
}

/// Préférences (`user_prefs.json`) : `settings`, `role_pools`, `strategies`, `pool_exclusions`,
/// `pool_swipes`. Signale les clés inconnues et liste les clés reprises.
fn preferences(
    dir: &Path,
    pool_ids: &BTreeMap<String, i64>,
    slugs: &BTreeMap<String, i64>,
    report: &mut ImportReport,
    out: &mut JsonRows,
) -> Result<(), ImportError> {
    let path = dir.join(PREFS_FILE);
    let Some(text) = read_optional(&path)? else {
        report
            .infos
            .push(format!("{PREFS_FILE} absent : aucune préférence importée"));
        return Ok(());
    };
    let value: serde_json::Value = parse(&path, &text)?;
    if let Some(map) = value.as_object() {
        for key in PREFERENCE_KEYS {
            if map.contains_key(*key) {
                report.preferences.push((*key).to_owned());
            }
        }
        for key in map.keys() {
            if !PREFERENCE_KEYS.contains(&key.as_str()) {
                report
                    .warnings
                    .push(format!("clé de préférence inconnue « {key} » ignorée"));
            }
        }
    }
    let prefs: PrefsFile = serde_json::from_value(value).map_err(|source| ImportError::Json {
        path: path.clone(),
        source,
    })?;

    let active_pool_id = prefs.pool_name.as_deref().and_then(|name| {
        let id = pool_ids.get(name).copied();
        if id.is_none() {
            report
                .warnings
                .push(format!("pool_name « {name} » : pool absent, ignoré"));
        }
        id
    });
    let meta_role = prefs.meta_lane.as_deref().and_then(|lane| {
        let role = lane_role(lane).map(str::to_owned);
        if role.is_none() {
            report
                .warnings
                .push(format!("meta_lane « {lane} » : poste inconnu, ignoré"));
        }
        role
    });
    out.settings = Some(SettingsRow {
        id: 1,
        auto_hover: prefs.auto_hover,
        auto_accept_queue: prefs.auto_accept_queue,
        auto_ban_hover: prefs.auto_ban_hover,
        active_pool_id,
        motion: prefs.motion,
        active_strategy: prefs.active_strategy,
        meta_role,
        scrape_tier: prefs.scrape_tier,
    });
    out.read.insert("settings", 1);

    if let Some(by_role) = &prefs.pools_by_role {
        role_pools(by_role, pool_ids, report, out);
    }

    count(out, "strategies", prefs.strategies.len());
    for strategy in prefs.strategies {
        out.strategies.push(StrategyRow {
            name: strategy.name,
            force: strategy.force,
            duel: strategy.duel,
            other: strategy.other,
            synergy: strategy.synergy,
            mastery: strategy.mastery,
            search: strategy.search,
        });
    }

    if let Some(exclusions) = &prefs.pool_exclusions {
        pool_exclusions(exclusions, slugs, report, out);
    }
    if let Some(swipe) = &prefs.pool_swipe {
        let data_version_ms =
            parse_timestamp_ms(&swipe.version).ok_or_else(|| ImportError::BadTimestamp {
                table: "pool_swipes",
                key: "pool_swipe.version".into(),
                value: swipe.version.clone(),
            })?;
        pool_swipes(&swipe.passed, data_version_ms, slugs, report, out);
    }
    Ok(())
}

/// Exclusions par poste (`pool_exclusions`) : champions inconnus et postes inconnus signalés.
fn pool_exclusions(
    exclusions: &BTreeMap<String, Vec<String>>,
    slugs: &BTreeMap<String, i64>,
    report: &mut ImportReport,
    out: &mut JsonRows,
) {
    let mut seen = BTreeSet::new();
    for (role, names) in exclusions {
        count(out, "pool_exclusions", names.len());
        let Some(role) = lane_role(role) else {
            report.warnings.push(format!(
                "pool_exclusions « {role} » : poste inconnu, ignoré"
            ));
            continue;
        };
        for name in names {
            let Some(&champion_id) = slugs.get(name) else {
                report.warnings.push(format!(
                    "pool_exclusions {role} : champion « {name} » inconnu, ignoré"
                ));
                continue;
            };
            if !seen.insert((role, champion_id)) {
                report.warnings.push(format!(
                    "pool_exclusions {role} : champion « {name} » en double, ignoré"
                ));
                continue;
            }
            out.pool_exclusions.push(PoolExclusionRow {
                role: role.to_owned(),
                champion_id,
            });
        }
    }
}

/// Swipes (`pool_swipe.passed`) : chaque champion écarté, avec la version des données.
fn pool_swipes(
    passed: &BTreeMap<String, Vec<String>>,
    data_version_ms: i64,
    slugs: &BTreeMap<String, i64>,
    report: &mut ImportReport,
    out: &mut JsonRows,
) {
    let mut seen = BTreeSet::new();
    for (role, names) in passed {
        count(out, "pool_swipes", names.len());
        let Some(role) = lane_role(role) else {
            report
                .warnings
                .push(format!("pool_swipe « {role} » : poste inconnu, ignoré"));
            continue;
        };
        for name in names {
            let Some(&champion_id) = slugs.get(name) else {
                report.warnings.push(format!(
                    "pool_swipe {role} : champion « {name} » inconnu, ignoré"
                ));
                continue;
            };
            if !seen.insert((role, champion_id)) {
                report.warnings.push(format!(
                    "pool_swipe {role} : champion « {name} » en double, ignoré"
                ));
                continue;
            }
            out.pool_swipes.push(PoolSwipeRow {
                role: role.to_owned(),
                champion_id,
                data_version_ms,
            });
        }
    }
}

/// Postes → pool actif (`pools_by_role`) : un poste inconnu ou un pool absent est signalé.
fn role_pools(
    by_role: &BTreeMap<String, String>,
    pool_ids: &BTreeMap<String, i64>,
    report: &mut ImportReport,
    out: &mut JsonRows,
) {
    count(out, "role_pools", by_role.len());
    for (role, pool) in by_role {
        let Some(role) = lane_role(role) else {
            report
                .warnings
                .push(format!("pools_by_role « {role} » : poste inconnu, ignoré"));
            continue;
        };
        match pool_ids.get(pool) {
            Some(&pool_id) => out.role_pools.push(RolePoolRow {
                role: role.to_owned(),
                pool_id,
            }),
            None => report.warnings.push(format!(
                "pools_by_role « {role} » : pool « {pool} » absent, ignoré"
            )),
        }
    }
}

/// Calibration (`calibration.json`, facultatif) : artefact `calibration`. Sa version est son
/// `MODEL_VERSION` ; sa date, la date de modification du fichier (SPEC-62 D3).
fn calibration(
    dir: &Path,
    report: &mut ImportReport,
    out: &mut JsonRows,
) -> Result<(), ImportError> {
    let path = dir.join(CALIBRATION_FILE);
    let Some(text) = read_optional(&path)? else {
        report.infos.push(format!(
            "{CALIBRATION_FILE} absent : aucun artefact calibration importé"
        ));
        return Ok(());
    };
    let file: CalibrationFile = parse(&path, &text)?;
    let modified = std::fs::metadata(&path)
        .and_then(|meta| meta.modified())
        .map_err(|source| io_error(&path, source))?;
    let created_ms = jiff::Timestamp::try_from(modified)
        .map(jiff::Timestamp::as_millisecond)
        .map_err(|_| ImportError::BadTimestamp {
            table: "model_artifacts",
            key: "calibration".into(),
            value: path.display().to_string(),
        })?;
    count(out, "model_artifacts", 1);
    out.artifacts.push(ArtifactRow {
        name: "calibration".into(),
        version: file.model_version,
        content: text,
        created_ms,
    });
    Ok(())
}

/// Modèle `winprob_model.json` : artefact `winprob`, version et date = `meta.trained`.
fn winprob(path: &Path, out: &mut JsonRows) -> Result<(), ImportError> {
    let text = std::fs::read_to_string(path).map_err(|source| io_error(path, source))?;
    let model: ModelFile = parse(path, &text)?;
    let created_ms =
        parse_timestamp_ms(&model.meta.trained).ok_or_else(|| ImportError::BadTimestamp {
            table: "model_artifacts",
            key: "winprob".into(),
            value: model.meta.trained.clone(),
        })?;
    count(out, "model_artifacts", 1);
    out.artifacts.push(ArtifactRow {
        name: "winprob".into(),
        version: model.meta.trained,
        content: text,
        created_ms,
    });
    Ok(())
}
