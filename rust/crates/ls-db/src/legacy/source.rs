//! Lecture contrôlée de la base Python : ouverture en lecture seule, version Alembic, colonnes
//! attendues, lignes des tables importées (SPEC-62 §4.5).
//!
//! Seul module de `ls-db` qui exécute du SQL à l'exécution : les requêtes sont des `&'static str`
//! paramétrées, le schéma Python ne vit pas dans les migrations.

use std::path::Path;

use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions, SqliteRow};
use sqlx::{FromRow, Sqlite};

use super::{ImportError, Scope};

/// Alembic head de la base Python importable.
pub(crate) const ALEMBIC_HEAD: &str = "c4e9a1f7b2d3";

/// Colonnes lues par table. Une colonne absente de la source fait refuser l'import (§4.5).
const EXPECTED_COLUMNS: &[(&str, &[&str])] = &[
    ("champions", &["id", "key", "name", "title"]),
    ("champion_lanes", &["champion", "lane", "share"]),
    (
        "matchups",
        &[
            "id", "champion", "enemy", "lane", "winrate", "delta1", "delta2", "pickrate", "games",
        ],
    ),
    (
        "synergies",
        &[
            "id", "champion", "ally", "lane", "winrate", "delta1", "delta2", "pickrate", "games",
        ],
    ),
    (
        "champion_scores",
        &[
            "id",
            "lane",
            "avg_delta2",
            "variance",
            "coverage",
            "peak_impact",
            "volatility",
            "target_ratio",
        ],
    ),
    (
        "game_records",
        &[
            "game_id",
            "queue_id",
            "game_creation_utc",
            "duration_s",
            "player_participant_id",
            "raw_game",
            "raw_timeline",
            "raw_eog",
            "captured_utc",
            "puuid",
        ],
    ),
    (
        "predictions",
        &[
            "id",
            "created_utc",
            "ally_champions",
            "enemy_champions",
            "ally_lanes",
            "predicted_probability",
            "model_version",
            "outcome",
            "game_id",
            "strategy",
            "puuid",
            "recommended_champion_id",
            "picked_champion_id",
            "adherence_gap_pts",
        ],
    ),
    (
        "rank_snapshots",
        &[
            "id",
            "captured_utc",
            "queue",
            "tier",
            "division",
            "lp",
            "wins",
            "losses",
            "lp_delta",
            "game_id",
            "puuid",
        ],
    ),
    (
        "coaching_goals",
        &[
            "id",
            "metric",
            "role",
            "target",
            "origin",
            "status",
            "reference",
            "started_utc",
            "acquired_utc",
        ],
    ),
    ("goal_verdicts", &["goal_id", "game_id", "value", "held"]),
    (
        "game_findings",
        &["game_id", "metric", "polarity", "z", "reference", "rank"],
    ),
    (
        "game_metrics",
        &[
            "game_id",
            "participant_id",
            "metric",
            "is_player",
            "role",
            "champion_id",
            "value",
            "norm_mean",
            "norm_sd",
            "norm_n",
            "z_norm",
            "objective_value",
            "objective_sd",
            "objective_source",
            "z_objective",
            "grid_version",
        ],
    ),
    (
        "game_impact",
        &[
            "game_id",
            "participant_id",
            "event_time_ms",
            "event_type",
            "delta_p",
            "model_version",
        ],
    ),
    (
        "game_plans",
        &[
            "id",
            "champion",
            "role",
            "opponent",
            "identity",
            "power_spikes",
            "prio_1",
            "prio_2",
            "prio_3",
            "prio_note",
            "wave_plan",
            "wave_note",
            "threats",
            "mid_game",
            "source",
            "updated_utc",
        ],
    ),
];

const SQL_CHAMPIONS: &str = r#"SELECT id, "key", name, title FROM champions ORDER BY id"#;
const SQL_CHAMPION_LANES: &str =
    "SELECT champion, lane, share FROM champion_lanes ORDER BY champion, lane";
const SQL_MATCHUPS: &str = "SELECT id, champion, enemy, lane, winrate, delta1, delta2, pickrate, \
     games FROM matchups ORDER BY id";
const SQL_SYNERGIES: &str = "SELECT id, champion, ally, lane, winrate, delta1, delta2, pickrate, \
     games FROM synergies ORDER BY id";
const SQL_CHAMPION_SCORES: &str = "SELECT id, lane, avg_delta2, variance, coverage, peak_impact, \
     volatility, target_ratio FROM champion_scores ORDER BY id, lane";
const SQL_GAME_RECORDS: &str = "SELECT game_id, queue_id, game_creation_utc, duration_s, \
     player_participant_id, raw_game, raw_timeline, raw_eog, captured_utc, puuid \
     FROM game_records ORDER BY game_id";
const SQL_PREDICTIONS: &str = "SELECT id, created_utc, ally_champions, enemy_champions, ally_lanes, \
     predicted_probability, model_version, outcome, game_id, strategy, puuid, \
     recommended_champion_id, picked_champion_id, adherence_gap_pts FROM predictions ORDER BY id";
const SQL_RANK_SNAPSHOTS: &str = "SELECT id, captured_utc, queue, tier, division, lp, wins, losses, \
     lp_delta, game_id, puuid FROM rank_snapshots ORDER BY id";
const SQL_COACHING_GOALS: &str = "SELECT id, metric, role, target, origin, status, reference, \
     started_utc, acquired_utc FROM coaching_goals ORDER BY id";
const SQL_GOAL_VERDICTS: &str =
    "SELECT goal_id, game_id, value, held FROM goal_verdicts ORDER BY goal_id, game_id";
const SQL_GAME_FINDINGS: &str = "SELECT game_id, metric, polarity, z, reference, rank \
     FROM game_findings ORDER BY game_id, metric";
const SQL_GAME_METRICS: &str = "SELECT game_id, participant_id, metric, is_player, role, champion_id, \
     value, norm_mean, norm_sd, norm_n, z_norm, objective_value, objective_sd, objective_source, \
     z_objective, grid_version FROM game_metrics ORDER BY game_id, participant_id, metric";
const SQL_GAME_IMPACT: &str = "SELECT game_id, participant_id, event_time_ms, event_type, delta_p, \
     model_version FROM game_impact ORDER BY game_id, event_time_ms";
const SQL_GAME_PLANS: &str = "SELECT id, champion, role, opponent, identity, power_spikes, prio_1, \
     prio_2, prio_3, prio_note, wave_plan, wave_note, threats, mid_game, source, updated_utc \
     FROM game_plans ORDER BY id";

/// Champion du référentiel Python (`champions`).
#[derive(Debug, FromRow)]
pub(crate) struct LegacyChampion {
    pub id: i64,
    pub key: String,
    pub name: String,
    pub title: Option<String>,
}

/// Part d'un champion dans un poste (`champion_lanes`).
#[derive(Debug, FromRow)]
pub(crate) struct LegacyChampionLane {
    pub champion: i64,
    pub lane: String,
    pub share: f64,
}

/// Mesures d'un champion contre un adversaire (`matchups`).
#[derive(Debug, FromRow)]
pub(crate) struct LegacyMatchup {
    pub champion: i64,
    pub enemy: i64,
    pub lane: Option<String>,
    pub winrate: f64,
    pub delta1: f64,
    pub delta2: f64,
    pub pickrate: f64,
    pub games: i64,
}

/// Mesures d'un champion avec un allié (`synergies`).
#[derive(Debug, FromRow)]
pub(crate) struct LegacySynergy {
    pub champion: i64,
    pub ally: i64,
    pub lane: Option<String>,
    pub winrate: f64,
    pub delta1: f64,
    pub delta2: f64,
    pub pickrate: f64,
    pub games: i64,
}

/// Scores d'un champion pour un poste ou `all` (`champion_scores`).
#[derive(Debug, FromRow)]
pub(crate) struct LegacyScore {
    pub id: i64,
    pub lane: String,
    pub avg_delta2: Option<f64>,
    pub variance: Option<f64>,
    pub coverage: Option<f64>,
    pub peak_impact: Option<f64>,
    pub volatility: Option<f64>,
    pub target_ratio: Option<f64>,
}

/// Partie enregistrée (`game_records`), avec son `puuid` et ses bruts texte.
#[derive(Debug, FromRow)]
pub(crate) struct LegacyGameRecord {
    pub game_id: i64,
    pub queue_id: i64,
    pub game_creation_utc: String,
    pub duration_s: Option<i64>,
    pub player_participant_id: Option<i64>,
    pub raw_game: String,
    pub raw_timeline: Option<String>,
    pub raw_eog: Option<String>,
    pub captured_utc: String,
    pub puuid: Option<String>,
}

/// Prédiction (`predictions`) : listes CSV brutes.
#[derive(Debug, FromRow)]
pub(crate) struct LegacyPrediction {
    pub id: i64,
    pub created_utc: String,
    pub ally_champions: String,
    pub enemy_champions: String,
    pub ally_lanes: Option<String>,
    pub predicted_probability: f64,
    pub model_version: String,
    pub outcome: Option<i64>,
    pub game_id: Option<i64>,
    pub strategy: Option<String>,
    pub puuid: Option<String>,
    pub recommended_champion_id: Option<i64>,
    pub picked_champion_id: Option<i64>,
    pub adherence_gap_pts: Option<f64>,
}

/// Relevé de rang (`rank_snapshots`).
#[derive(Debug, FromRow)]
pub(crate) struct LegacyRank {
    pub id: i64,
    pub captured_utc: String,
    pub queue: String,
    pub tier: String,
    pub division: Option<String>,
    pub lp: i64,
    pub wins: Option<i64>,
    pub losses: Option<i64>,
    pub lp_delta: Option<i64>,
    pub game_id: Option<i64>,
    pub puuid: Option<String>,
}

/// Objectif de coaching (`coaching_goals`).
#[derive(Debug, FromRow)]
pub(crate) struct LegacyGoal {
    pub id: i64,
    pub metric: String,
    pub role: String,
    pub target: f64,
    pub origin: String,
    pub status: String,
    pub reference: String,
    pub started_utc: String,
    pub acquired_utc: Option<String>,
}

/// Verdict d'un objectif sur une partie (`goal_verdicts`).
#[derive(Debug, FromRow)]
pub(crate) struct LegacyVerdict {
    pub goal_id: i64,
    pub game_id: i64,
    pub value: f64,
    pub held: i64,
}

/// Constat d'une partie (`game_findings`).
#[derive(Debug, FromRow)]
pub(crate) struct LegacyFinding {
    pub game_id: i64,
    pub metric: String,
    pub polarity: String,
    pub z: f64,
    pub reference: String,
    pub rank: i64,
}

/// Métrique d'un participant dans une partie (`game_metrics`).
#[derive(Debug, FromRow)]
pub(crate) struct LegacyMetric {
    pub game_id: i64,
    pub participant_id: i64,
    pub metric: String,
    pub is_player: i64,
    pub role: Option<String>,
    pub champion_id: Option<i64>,
    pub value: f64,
    pub norm_mean: Option<f64>,
    pub norm_sd: Option<f64>,
    pub norm_n: Option<i64>,
    pub z_norm: Option<f64>,
    pub objective_value: Option<f64>,
    pub objective_sd: Option<f64>,
    pub objective_source: Option<String>,
    pub z_objective: Option<f64>,
    pub grid_version: Option<i64>,
}

/// Impact d'un événement (`game_impact`, sans clé primaire : doublons réels).
#[derive(Debug, FromRow)]
pub(crate) struct LegacyImpact {
    pub game_id: i64,
    pub participant_id: i64,
    pub event_time_ms: i64,
    pub event_type: String,
    pub delta_p: f64,
    pub model_version: String,
}

/// Plan de matchup (`game_plans`).
#[derive(Debug, FromRow)]
pub(crate) struct LegacyPlan {
    pub id: i64,
    pub champion: i64,
    pub role: String,
    pub opponent: i64,
    pub identity: Option<String>,
    pub power_spikes: Option<String>,
    pub prio_1: Option<String>,
    pub prio_2: Option<String>,
    pub prio_3: Option<String>,
    pub prio_note: Option<String>,
    pub wave_plan: Option<String>,
    pub wave_note: Option<String>,
    pub threats: Option<String>,
    pub mid_game: Option<String>,
    pub source: Option<String>,
    pub updated_utc: String,
}

/// Lignes lues dans la source, par table ; vide hors du périmètre.
#[derive(Debug, Default)]
pub(crate) struct SourceRows {
    pub champions: Vec<LegacyChampion>,
    pub champion_lanes: Vec<LegacyChampionLane>,
    pub matchups: Vec<LegacyMatchup>,
    pub synergies: Vec<LegacySynergy>,
    pub champion_scores: Vec<LegacyScore>,
    pub game_records: Vec<LegacyGameRecord>,
    pub predictions: Vec<LegacyPrediction>,
    pub rank_snapshots: Vec<LegacyRank>,
    pub coaching_goals: Vec<LegacyGoal>,
    pub goal_verdicts: Vec<LegacyVerdict>,
    pub game_findings: Vec<LegacyFinding>,
    pub game_metrics: Vec<LegacyMetric>,
    pub game_impact: Vec<LegacyImpact>,
    pub game_plans: Vec<LegacyPlan>,
}

/// Ouvre la base Python en lecture seule (`read_only`, pas `immutable` : le Live Coach peut
/// écrire pendant l'import).
pub(crate) async fn open(path: &Path) -> Result<SqlitePool, ImportError> {
    let options = SqliteConnectOptions::new().filename(path).read_only(true);
    Ok(SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?)
}

/// Refuse une source dont `alembic_version` ne vaut pas [`ALEMBIC_HEAD`]. Sans la table
/// (`parity.db`), rien à vérifier.
pub(crate) async fn check_alembic(pool: &SqlitePool) -> Result<(), ImportError> {
    let exists = sqlx::query_scalar::<Sqlite, i64>(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'alembic_version'",
    )
    .fetch_one(pool)
    .await?;
    if exists == 0 {
        return Ok(());
    }
    let found = sqlx::query_scalar::<Sqlite, String>("SELECT version_num FROM alembic_version")
        .fetch_all(pool)
        .await?;
    if found.iter().map(String::as_str).eq([ALEMBIC_HEAD]) {
        Ok(())
    } else {
        Err(ImportError::AlembicMismatch {
            found: found.join(","),
        })
    }
}

/// Vérifie que `table` porte toutes les colonnes lues (`pragma_table_info`).
async fn check_columns(pool: &SqlitePool, table: &'static str) -> Result<(), ImportError> {
    let expected = EXPECTED_COLUMNS
        .iter()
        .find(|(name, _)| *name == table)
        .map_or(&[][..], |(_, columns)| *columns);
    let present = sqlx::query_scalar::<Sqlite, String>("SELECT name FROM pragma_table_info(?)")
        .bind(table)
        .fetch_all(pool)
        .await?;
    for column in expected {
        if !present.iter().any(|name| name == column) {
            return Err(ImportError::MissingColumn { table, column });
        }
    }
    Ok(())
}

/// Contrôle les colonnes de `table`, puis lit toutes ses lignes avec `sql`.
async fn fetch<T>(
    pool: &SqlitePool,
    table: &'static str,
    sql: &'static str,
) -> Result<Vec<T>, ImportError>
where
    T: for<'r> FromRow<'r, SqliteRow> + Send + Unpin,
{
    check_columns(pool, table).await?;
    Ok(sqlx::query_as::<Sqlite, T>(sql).fetch_all(pool).await?)
}

/// Lit les tables du périmètre demandé.
pub(crate) async fn read(pool: &SqlitePool, scope: Scope) -> Result<SourceRows, ImportError> {
    let mut rows = SourceRows::default();
    if scope.reference {
        rows.champions = fetch(pool, "champions", SQL_CHAMPIONS).await?;
        rows.champion_lanes = fetch(pool, "champion_lanes", SQL_CHAMPION_LANES).await?;
        rows.matchups = fetch(pool, "matchups", SQL_MATCHUPS).await?;
        rows.synergies = fetch(pool, "synergies", SQL_SYNERGIES).await?;
        rows.champion_scores = fetch(pool, "champion_scores", SQL_CHAMPION_SCORES).await?;
    }
    if scope.personal {
        rows.game_records = fetch(pool, "game_records", SQL_GAME_RECORDS).await?;
        rows.predictions = fetch(pool, "predictions", SQL_PREDICTIONS).await?;
        rows.rank_snapshots = fetch(pool, "rank_snapshots", SQL_RANK_SNAPSHOTS).await?;
        rows.coaching_goals = fetch(pool, "coaching_goals", SQL_COACHING_GOALS).await?;
        rows.goal_verdicts = fetch(pool, "goal_verdicts", SQL_GOAL_VERDICTS).await?;
        rows.game_findings = fetch(pool, "game_findings", SQL_GAME_FINDINGS).await?;
        rows.game_metrics = fetch(pool, "game_metrics", SQL_GAME_METRICS).await?;
        rows.game_impact = fetch(pool, "game_impact", SQL_GAME_IMPACT).await?;
        rows.game_plans = fetch(pool, "game_plans", SQL_GAME_PLANS).await?;
    }
    Ok(rows)
}
