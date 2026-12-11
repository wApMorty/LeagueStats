"""Génère les cas de parité Python -> Rust (SPEC-61 §4.5, tâche 309 ; SPEC-62 §4.7, tâche 319).

Chaque sonde lit `tests/fixtures/parity/parity.db` (lecture seule), calcule la sortie Python de
la fonction testée et écrit un cas par fichier dans `tests/fixtures/parity/cases/<sonde>/` :
    {"probe", "input", "output", "tolerance": {"float_abs": 1e-9}}

Une sonde produit `(input, output)` ou `(input, output, tolerance)` ; sans tolérance, le défaut
est `{"float_abs": 1e-9}`.

Sondes :
- `champion_names` : normalisation des noms de champions (SPEC-61), un cas par nom.
- `reference_tables` : référentiel (SPEC-62 §4.7), deux cas par table (`champions`,
  `champion_roles`, `matchups`, `synergies`, `champion_scores`) :
  - `{"table", "part": "sums"}` : `count` total ; si la table a un poste (`role`) ou un
    périmètre (`scope`), `groups` par valeur, avec `count` et la somme de chaque mesure (`games`
    pour les matchups et synergies, `share` des parts, les six scores des scores). Tolérance
    `float_abs` 1e-6. Règle des sommes : les NULL sont ignorés, comme SQL `SUM` ; une somme sans
    aucune valeur non NULL vaut `null`. `champions` n'a que `count`.
  - `{"table", "part": "rows"}` : `count`, `first` (10 premières lignes), `last` (10 dernières),
    triées par la clé de la table Rust. Tolérance 1e-9.
  Les noms de colonnes sont ceux de la NOUVELLE base (SPEC-62 §4.3), pas ceux de parity.db.
- `predictions_split` : un cas par prédiction (ordre `rowid`), entrée `{ally, enemy, lanes}` en CSV
  brut, sortie le découpage de `src/repositories/predictions.py:181-182` (`roles` vaut `null` sans
  `lanes`).
- `one_per_opponent` : `_one_per_opponent(direct, indirect)` (SPEC-63 §4.9), 20 couples
  `(champion, lane)` de `matchups` plus 5 cas limites écrits à la main. Entrée `{direct, indirect}`
  (lignes `[id, wr, d1, d2, pr, n]`).
- `select_lanes` : `select_lanes(dict(pairs))` (seuil par défaut), un cas par champion de
  `champion_lanes` plus 4 distributions dégénérées. Entrée `{pairs}` (`[poste, part]`, top -> support).
- `completeness` : `check_completeness` sur `parity.db` et sur 3 copies en mémoire dégradées.
  Entrée `{champions, matchups, synergies}` (comptes par champion, 0 compris) ; sortie
  `{passed, blocking, warnings, incomplete}`.
- `mt_random` : `random.Random(seed)` de CPython (SPEC-64 §4.5), seeds 0 et 42, un générateur neuf
  par cas. Entrée `{seed, method, n?, k?}` ; `random` (1 000 tirages), `randrange` (200 tirages
  pour chaque `n` de `MT_RANDRANGE_NS`), `choice` (50 tirages sur `range(173)`), `sample`
  (`sample(range(n), k)`, chemin du pool et chemin de l'ensemble).
- `shrink` (SPEC-64 §4.5, tâche 332) : `fetch_samples` puis `estimate_shrink_k` et
  `estimate_signal_variance` par table (`part: signal`) ; `shrunk_lane_winrates` et `lane_strength`
  pour `None` et chaque poste (`part: shrunk_lane_winrates` / `lane_strength`, clés en noms) ;
  `read_shrink_k` et `shrink_is_measured` pour quatre contenus de `db_meta` (`part: stored`, les
  K de `db_meta` passés dans l'entrée). Sur une copie en mémoire de `parity.db` (`_memory_database`).
- `champion_scores` : `GlobalScoreCalculator.calculate_all` sur la copie, `save_champion_scores`
  capturé ; un cas par champion, sortie `{poste ou "all": six scores}`.
- `scoring` : 200 cas `kind: score` (champion, équipe ennemie partielle, bans, `enemy_lanes`,
  `player_lane`, `lane`, garde-fou ouvert un cas sur deux) sortie `score_against_team`,
  `avg_delta2`, `avg_winrate`, `synergy_bonus`, `final_score` ; 20 cas `kind: team_winrate`.
- `calibration` : trois jeux de prédictions labellisées (toutes, `spec43-v1`, `spec13-v1`) et un
  jeu dégénéré ; sortie `buckets`, `brier`, `suggest_scale`, `auc`, `scale_interval` (0,9 ; 200 ; graine 0).

USAGE:
    python -m scripts.parity.dump              # toutes les sondes
    python -m scripts.parity.dump champion_names
"""

import json
import random
import sqlite3
import sys
from collections.abc import Callable, Iterable
from pathlib import Path
from types import SimpleNamespace
from typing import Any

from src.analysis import calibration, champion_scores, scoring, shrink
from src.champion_name_normalization import (
    denormalize_champion_name_from_url,
    normalize_champion_name_for_onetricks,
    normalize_champion_name_for_url,
)
from src.config_constants import analysis_config, data_quality_config, scraping_config
from src.db import Database
from src.data_quality import check_completeness
from src.lane_discovery import select_lanes
from src.parser import _one_per_opponent

PROJECT_ROOT = Path(__file__).resolve().parents[2]
PARITY_DB = PROJECT_ROOT / "tests" / "fixtures" / "parity" / "parity.db"
CASES_DIR = PROJECT_ROOT / "tests" / "fixtures" / "parity" / "cases"
TOLERANCE = {"float_abs": 1e-9}
SUM_TOLERANCE = {"float_abs": 1e-6}

# Cas limites (espaces, apostrophes, alias, chaîne vide) absents de la base.
EXTRA_CHAMPION_NAMES = ["Jarvan IV", "Kai'Sa", "Dr. Mundo", "MonkeyKing", "Wukong", ""]

SCORE_COLUMNS = (
    "avg_delta2",
    "variance",
    "coverage",
    "peak_impact",
    "volatility",
    "target_ratio",
)
# Colonnes REAL de la nouvelle base : un entier stocké sort en flottant (`1.0`).
REAL_COLUMNS = {"share", "winrate", "delta1", "delta2", "pickrate", *SCORE_COLUMNS}
MATCHUP_COLUMNS = ("winrate", "delta1", "delta2", "pickrate", "games")

# Tables du référentiel : requête sur parity.db (schéma legacy), colonnes et clé de tri de la
# nouvelle base (SPEC-62 §4.3). `group` : colonne de regroupement des sommes ; `sums` : mesures.
REFERENCE_TABLES: dict[str, dict[str, Any]] = {
    "champions": {
        "sql": 'SELECT id, "key", name, title FROM champions',
        "columns": ("id", "slug", "name", "title"),
        "key": ("id",),
        "group": None,
        "sums": (),
    },
    "champion_roles": {
        "sql": "SELECT champion, lane, share FROM champion_lanes",
        "columns": ("champion_id", "role", "share"),
        "key": ("champion_id", "role"),
        "group": "role",
        "sums": ("share",),
    },
    "matchups": {
        "sql": "SELECT champion, enemy, lane, winrate, delta1, delta2, pickrate, games FROM matchups",
        "columns": ("champion_id", "enemy_id", "role", *MATCHUP_COLUMNS),
        "key": ("champion_id", "enemy_id", "role"),
        "group": "role",
        "sums": MATCHUP_COLUMNS,
    },
    "synergies": {
        "sql": "SELECT champion, ally, lane, winrate, delta1, delta2, pickrate, games FROM synergies",
        "columns": ("champion_id", "ally_id", "role", *MATCHUP_COLUMNS),
        "key": ("champion_id", "ally_id", "role"),
        "group": "role",
        "sums": MATCHUP_COLUMNS,
    },
    "champion_scores": {
        "sql": "SELECT id, lane, " + ", ".join(SCORE_COLUMNS) + " FROM champion_scores",
        "columns": ("champion_id", "scope", *SCORE_COLUMNS),
        "key": ("champion_id", "scope"),
        "group": "scope",
        "sums": SCORE_COLUMNS,
    },
}


def _champion_names_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `champion_names` : noms de la base et cas limites, passés dans les 3 fonctions."""
    rows = conn.execute("SELECT name FROM champions").fetchall()
    names = sorted({row[0] for row in rows} | set(EXTRA_CHAMPION_NAMES))
    for name in names:
        for_url = normalize_champion_name_for_url(name)
        output = {
            "for_url": for_url,
            "from_url": denormalize_champion_name_from_url(for_url),
            "for_onetricks": normalize_champion_name_for_onetricks(name),
        }
        yield name, output


def _reference_rows(conn: sqlite3.Connection, table: str) -> list[dict[str, Any]]:
    """Lignes de `table` dans le schéma de la nouvelle base, triées par la clé Rust."""
    spec = REFERENCE_TABLES[table]
    rows: list[dict[str, Any]] = []
    for raw in conn.execute(spec["sql"]):
        row: dict[str, Any] = {}
        for column, value in zip(spec["columns"], raw, strict=True):
            if value is not None and column in REAL_COLUMNS:
                value = float(value)
            row[column] = value
        rows.append(row)
    rows.sort(key=lambda r: tuple(r[k] for k in spec["key"]))
    return rows


def _sum(values: list[Any]) -> Any:
    """Somme des valeurs non NULL ; `None` si aucune (comme SQL `SUM`)."""
    present = [v for v in values if v is not None]
    return sum(present) if present else None


def _sums(rows: list[dict[str, Any]], spec: dict[str, Any]) -> dict[str, Any]:
    """Compte total, et par groupe : compte et somme de chaque mesure."""
    output: dict[str, Any] = {"count": len(rows)}
    group = spec["group"]
    if group is None:
        return output
    groups: dict[str, Any] = {}
    for value in sorted({row[group] for row in rows}):
        members = [row for row in rows if row[group] == value]
        entry: dict[str, Any] = {"count": len(members)}
        for measure in spec["sums"]:
            entry[measure] = _sum([row[measure] for row in members])
        groups[value] = entry
    output["groups"] = groups
    return output


def _rows_part(rows: list[dict[str, Any]]) -> dict[str, Any]:
    """Compte, 10 premières et 10 dernières lignes (ordre de tri de la clé)."""
    return {"count": len(rows), "first": rows[:10], "last": rows[-10:]}


def _reference_tables_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `reference_tables` : `sums` (tolérance 1e-6) puis `rows` pour chaque table."""
    for table, spec in REFERENCE_TABLES.items():
        rows = _reference_rows(conn, table)
        yield {"table": table, "part": "sums"}, _sums(rows, spec), SUM_TOLERANCE
        yield {"table": table, "part": "rows"}, _rows_part(rows)


def _predictions_split_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `predictions_split` : découpage des CSV d'une prédiction, comme le Python."""
    query = "SELECT ally_champions, ally_lanes, enemy_champions FROM predictions ORDER BY rowid"
    for ally_csv, lanes_csv, enemy_csv in conn.execute(query):
        case_input = {"ally": ally_csv, "enemy": enemy_csv, "lanes": lanes_csv}
        output = {
            "ally": [int(c) for c in ally_csv.split(",") if c],
            "enemy": [int(c) for c in enemy_csv.split(",") if c],
            "roles": None if lanes_csv is None else lanes_csv.split(","),
        }
        yield case_input, output


LANES = scraping_config.LANES  # top -> support : ordre des sorties et des entrées
ONE_PER_OPPONENT_COUPLES = 20
# Cas limites écrits à la main : égalité de parties, doublon direct et indirect, direct seul,
# indirect seul, deux listes vides.
ONE_PER_OPPONENT_EDGE_CASES: list[tuple[list[list[Any]], list[list[Any]]]] = [
    ([], [[1, 50.0, 0.1, 0.2, 1.0, 100], [1, 51.0, 0.3, 0.4, 2.0, 100]]),
    ([[2, 60.0, 1.0, 1.0, 3.0, 7]], [[3, 40.0, 0.0, 0.0, 4.0, 90], [2, 45.0, 0.0, 0.0, 5.0, 30]]),
    ([[5, 55.0, 0.5, 0.5, 6.0, 12]], []),
    (
        [],
        [
            [6, 49.0, -1.0, -1.0, 2.5, 10],
            [6, 48.0, -2.0, -2.0, 2.0, 20],
            [7, 52.0, 1.0, 1.0, 3.0, 5],
        ],
    ),
    ([], []),
]
# Distributions dégénérées : sous le seuil, égalité au sommet, un seul poste, vide.
SELECT_LANES_DEGENERATE: list[list[list[Any]]] = [
    [["top", 1.0], ["jungle", 2.0], ["middle", 3.0], ["bottom", 2.5], ["support", 0.5]],
    [["top", 40.0], ["jungle", 10.0], ["middle", 40.0], ["bottom", 5.0], ["support", 5.0]],
    [["support", 100.0]],
    [],
]
MATCHUPS_COUNT_SQL = (
    "SELECT c.id, COUNT(m.champion) FROM champions c "
    "LEFT JOIN matchups m ON m.champion = c.id GROUP BY c.id"
)
SYNERGIES_COUNT_SQL = (
    "SELECT c.id, COUNT(s.champion) FROM champions c "
    "LEFT JOIN synergies s ON s.champion = c.id GROUP BY c.id"
)


def _lanes_by_champion(conn: sqlite3.Connection) -> dict[int, dict[str, float]]:
    """Parts par poste de chaque champion, d'après `champion_lanes`."""
    lanes_of: dict[int, dict[str, float]] = {}
    for champion, lane, share in conn.execute("SELECT champion, lane, share FROM champion_lanes"):
        lanes_of.setdefault(champion, {})[lane] = share
    return lanes_of


def _one_per_opponent_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `one_per_opponent` : direct et indirect construits comme `matchups_for`."""
    lanes_of = _lanes_by_champion(conn)
    couples = conn.execute(
        "SELECT DISTINCT champion, lane FROM matchups ORDER BY champion, lane LIMIT ?",
        (ONE_PER_OPPONENT_COUPLES,),
    ).fetchall()
    for champion, lane in couples:
        rows = conn.execute(
            "SELECT enemy, winrate, delta1, delta2, pickrate, games FROM matchups "
            "WHERE champion = ? AND lane = ? ORDER BY enemy",
            (champion, lane),
        ).fetchall()
        # Direct : l'adversaire joue ce poste au-dessus du seuil de poste (`champion_lanes` a les
        # 5 postes de chaque champion : sans seuil, tout serait direct et la règle du plus joué
        # ne serait jamais exercée). Indirect : une copie par autre poste de l'adversaire,
        # parties pondérées par sa part, postes top -> support.
        threshold = scraping_config.LANE_PICKRATE_THRESHOLD
        direct = [list(row) for row in rows if lanes_of.get(row[0], {}).get(lane, 0) > threshold]
        indirect = []
        for other in LANES:
            if other == lane:
                continue
            for enemy, winrate, delta1, delta2, pickrate, games in rows:
                share = lanes_of.get(enemy, {}).get(other)
                if share is not None:
                    games_share = round(games * share / 100)
                    indirect.append([enemy, winrate, delta1, delta2, pickrate, games_share])
        yield {"direct": direct, "indirect": indirect}, _one_per_opponent(direct, indirect)
    for direct, indirect in ONE_PER_OPPONENT_EDGE_CASES:
        yield {"direct": direct, "indirect": indirect}, _one_per_opponent(direct, indirect)


def _lane_pairs(lanes: dict[str, float]) -> list[list[Any]]:
    """Paires `[poste, part]` dans l'ordre top -> support."""
    return [[lane, lanes[lane]] for lane in LANES if lane in lanes]


def _select_lanes_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `select_lanes` : un cas par champion, puis les distributions dégénérées."""
    lanes_of = _lanes_by_champion(conn)
    for champion in sorted(lanes_of):
        pairs = _lane_pairs(lanes_of[champion])
        yield {"pairs": pairs}, select_lanes(dict(pairs))
    for pairs in SELECT_LANES_DEGENERATE:
        yield {"pairs": pairs}, select_lanes(dict(pairs))


def _completeness_case(conn: sqlite3.Connection) -> tuple[dict[str, Any], dict[str, Any]]:
    """Entrée (comptes par champion) et sortie de `check_completeness` sur `conn`."""
    champions = [row[0] for row in conn.execute("SELECT id FROM champions ORDER BY id")]
    id_by_name = {name: cid for name, cid in conn.execute("SELECT name, id FROM champions")}
    matchups = dict(conn.execute(MATCHUPS_COUNT_SQL).fetchall())
    synergies = dict(conn.execute(SYNERGIES_COUNT_SQL).fetchall())
    report = check_completeness(SimpleNamespace(connection=conn))
    incomplete_names = set(report.incomplete_matchup_champions) | set(
        report.incomplete_synergy_champions
    )
    case_input = {"champions": champions, "matchups": matchups, "synergies": synergies}
    output = {
        "passed": report.passed,
        "blocking": len(report.blocking_failures),
        "warnings": len(report.warnings),
        "incomplete": sorted(id_by_name[name] for name in incomplete_names),
    }
    return case_input, output


def _mutated_copy(
    conn: sqlite3.Connection, statements: list[tuple[str, tuple[Any, ...]]]
) -> sqlite3.Connection:
    """Copie en mémoire de `conn`, à laquelle on applique `statements` (suppressions)."""
    dst = sqlite3.connect(":memory:")
    conn.backup(dst)
    for sql, params in statements:
        dst.execute(sql, params)
    return dst


def _completeness_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `completeness` : parity.db, puis trois copies dégradées."""
    yield _completeness_case(conn)
    ids = [row[0] for row in conn.execute("SELECT id FROM champions ORDER BY id")]
    scenarios = [
        # un champion sans matchups
        [("DELETE FROM matchups WHERE champion = ?", (ids[0],))],
        # 10 % des champions sans matchups (ids les plus petits)
        [("DELETE FROM matchups WHERE champion = ?", (cid,)) for cid in ids[: len(ids) // 10]],
        # matchups ramenés sous le total minimal (on garde les premiers rowid)
        [
            (
                "DELETE FROM matchups WHERE rowid NOT IN "
                "(SELECT rowid FROM matchups ORDER BY rowid LIMIT ?)",
                (data_quality_config.MIN_TOTAL_MATCHUPS - 1,),
            )
        ],
    ]
    for statements in scenarios:
        copy = _mutated_copy(conn, statements)
        try:
            yield _completeness_case(copy)
        finally:
            copy.close()


MT_SEEDS = (0, 42)
MT_RANDRANGE_NS = (1, 7, 173, 2**31, 2**40)
MT_SAMPLES = ((30, 10), (1000, 500), (40, 40), (100_000, 10))


def _mt_random_probe(_conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `mt_random` : suites de `random.Random(seed)` (un générateur neuf par cas)."""
    for seed in MT_SEEDS:
        rng = random.Random(seed)
        yield {"seed": seed, "method": "random"}, [rng.random() for _ in range(1000)]
        for n in MT_RANDRANGE_NS:
            rng = random.Random(seed)
            yield {"seed": seed, "method": "randrange", "n": n}, [
                rng.randrange(n) for _ in range(200)
            ]
        rng = random.Random(seed)
        population = list(range(173))
        yield {"seed": seed, "method": "choice", "n": 173}, [
            rng.choice(population) for _ in range(50)
        ]
        for n, k in MT_SAMPLES:
            rng = random.Random(seed)
            yield {"seed": seed, "method": "sample", "n": n, "k": k}, rng.sample(range(n), k)


SHRINK_LANES = (None, *LANES)
SHRINK_META_CASES: list[dict[str, str]] = [
    {"shrink_k_matchup": "1552.0", "shrink_k_synergy": "5854.9"},
    {"shrink_k_matchup": "1552.0"},
    {"shrink_k_matchup": "0", "shrink_k_synergy": "abc"},
    {},
]
SCORING_CASES = 200
TEAM_WINRATE_CASES = 20
CALIBRATION_CI = (
    analysis_config.CALIBRATION_CI_CONFIDENCE,
    analysis_config.CALIBRATION_CI_RESAMPLES,
)
CALIBRATION_SEED = 0


def _memory_database(conn: sqlite3.Connection) -> Database:
    """`Database` des src/ sur une copie en mémoire de `conn` (parity.db, jamais écrit)."""
    copy = sqlite3.connect(":memory:")
    conn.backup(copy)
    db = Database(":memory:")
    db.connection = copy
    db._init_repositories()
    return db


def _shrink_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `shrink` : K et variance du signal par table, winrates rétrécis, K stockés."""
    db = _memory_database(conn)
    for table in ("matchups", "synergies"):
        samples = shrink.fetch_samples(db, table)
        yield (
            {"part": "signal", "table": table},
            {
                "k": shrink.estimate_shrink_k(samples),
                "signal_variance": shrink.estimate_signal_variance(samples),
            },
        )
    for part, function in (
        ("shrunk_lane_winrates", shrink.shrunk_lane_winrates),
        ("lane_strength", shrink.lane_strength),
    ):
        for lane in SHRINK_LANES:
            values = function(db, lane)
            yield {"part": part, "lane": lane}, {name: value for name, value in values.items()}
    for meta in SHRINK_META_CASES:
        db.connection.execute("DELETE FROM db_meta WHERE key LIKE 'shrink_k_%'")
        for key, value in meta.items():
            # Table legacy sans clé unique : INSERT direct, pas `set_meta` (ON CONFLICT).
            db.connection.execute(
                "INSERT INTO db_meta (key, value, updated_at) VALUES (?, ?, '')", (key, value)
            )
        yield (
            {"part": "stored", "db_meta": meta},
            {
                "matchups": shrink.read_shrink_k(db, "matchups"),
                "synergies": shrink.read_shrink_k(db, "synergies"),
                "measured": shrink.shrink_is_measured(db),
            },
        )


def _champion_scores_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `champion_scores` : les lignes que `calculate_all` écrirait, par champion."""
    db = _memory_database(conn)
    captured: list[dict[str, Any]] = []
    db.save_champion_scores = lambda **kwargs: captured.append(kwargs)  # capture, pas d'écriture
    calculator = champion_scores.GlobalScoreCalculator(db, scoring.ChampionScorer(db))
    calculator.calculate_all()
    for champion_id, name in sorted(db.get_all_champion_names().items()):
        rows = {}
        for row in captured:
            if row["champion_id"] == champion_id:
                rows[row["lane"]] = {column: row[column] for column in SCORE_COLUMNS}
        yield {"champion": name}, rows


def _scoring_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `scoring` : scores d'un champion contre une équipe partielle, et winrates d'équipe."""
    db = _memory_database(conn)
    scorer = scoring.ChampionScorer(db)
    names = db.get_all_champion_names()
    all_names = sorted(names.values())
    predictions = [
        row
        for row in conn.execute(
            "SELECT ally_champions, ally_lanes, enemy_champions FROM predictions ORDER BY rowid"
        )
        if row[0] and row[2]
    ]
    rng = random.Random(0)
    for index in range(SCORING_CASES):
        ally_csv, lanes_csv, enemy_csv = predictions[rng.randrange(len(predictions))]
        allies = [names[int(c)] for c in ally_csv.split(",") if c]
        enemies = [names[int(c)] for c in enemy_csv.split(",") if c]
        roles = lanes_csv.split(",") if lanes_csv else []
        champion_index = rng.randrange(len(allies))
        champion = allies[champion_index]
        rest = [ally for i, ally in enumerate(allies) if i != champion_index]
        if len(roles) == len(allies):
            player_lane = roles[champion_index]
        else:
            player_lane = rng.choice(LANES)
        team = enemies[: rng.randrange(6)]
        banned = rng.sample(all_names, rng.randrange(4))
        enemy_lanes = {enemy: rng.choice(LANES) for enemy in team} if rng.random() < 0.5 else None
        lane = rng.choice((None, *LANES))
        scorer._lane_restante_enabled = index % 2 == 0  # garde-fou ouvert un cas sur deux
        matchups = db.get_champion_matchups_by_name(champion, lane=lane)
        score = scorer.score_against_team(
            matchups,
            team,
            champion_name=champion,
            banned_champions=banned,
            lane=lane,
            enemy_lanes=enemy_lanes,
            player_lane=player_lane,
        )
        case_input = {
            "kind": "score",
            "champion": champion,
            "team": team,
            "banned": banned,
            "lane": lane,
            "enemy_lanes": enemy_lanes,
            "player_lane": player_lane,
            "allies": rest,
            "gate": scorer._lane_restante_enabled,
        }
        yield case_input, {
            "avg_delta2": scorer.avg_delta2(matchups),
            "avg_winrate": scorer.avg_winrate(matchups),
            "score_against_team": score,
            "synergy_bonus": scorer.calculate_synergy_bonus(champion, rest, lane=lane),
            "final_score": scorer.calculate_final_score_with_synergies(score, champion, rest),
        }
    winrate_rng = random.Random(1)
    for index in range(TEAM_WINRATE_CASES):
        winrates = [round(winrate_rng.uniform(40, 60), 3) for _ in range(index % 6)]
        yield (
            {"kind": "team_winrate", "winrates": winrates},
            {
                "team_winrate": scorer.calculate_team_winrate(winrates)["team_winrate"],
                "estimate": scoring.estimate_win_probability(winrates),
            },
        )


def _calibration_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `calibration` : buckets, Brier, Platt, intervalle bootstrap et AUC par jeu."""
    db = _memory_database(conn)
    sets = (
        ("toutes", None),
        ("spec43-v1", "spec43-v1"),
        ("spec13-v1", "spec13-v1"),
    )
    for name, model_version in sets:
        # `fetch_labeled_predictions` lit la colonne `puuid` (SPEC-57), absente de parity.db :
        # même filtre (issue connue, version de modèle), lu directement, ordre de rowid.
        rows = [
            list(row)
            for row in db.connection.execute(
                "SELECT predicted_probability, outcome FROM predictions "
                "WHERE outcome IS NOT NULL AND (? IS NULL OR model_version = ?) ORDER BY rowid",
                (model_version, model_version),
            )
        ]
        yield {
            "set": name,
            "rows": rows,
            "ci": list(CALIBRATION_CI),
            "seed": CALIBRATION_SEED,
        }, _calibration_output(rows)
    degenerate = [[0.6, 1], [0.7, 1]]
    yield {
        "set": "sans perdant",
        "rows": degenerate,
        "ci": list(CALIBRATION_CI),
        "seed": CALIBRATION_SEED,
    }, _calibration_output(degenerate)


def _calibration_output(rows: list[list[Any]]) -> dict[str, Any]:
    """Sortie de la sonde `calibration` pour un jeu de lignes `[probabilité, issue]`."""
    pairs = [(p, o) for p, o in rows]
    confidence, resamples = CALIBRATION_CI
    return {
        "buckets": calibration.calibration_buckets(pairs),
        "brier": calibration.brier_score(pairs),
        "suggest_scale": calibration.suggest_scale(pairs),
        "auc": calibration.auc(pairs),
        "scale_interval": list(
            calibration.scale_interval(pairs, confidence, resamples, CALIBRATION_SEED)
        ),
    }


PROBES: dict[str, Callable[[sqlite3.Connection], Iterable[tuple[Any, ...]]]] = {
    "champion_names": _champion_names_probe,
    "reference_tables": _reference_tables_probe,
    "predictions_split": _predictions_split_probe,
    "one_per_opponent": _one_per_opponent_probe,
    "select_lanes": _select_lanes_probe,
    "completeness": _completeness_probe,
    "mt_random": _mt_random_probe,
    "shrink": _shrink_probe,
    "champion_scores": _champion_scores_probe,
    "scoring": _scoring_probe,
    "calibration": _calibration_probe,
}


def _encode(case: dict[str, Any]) -> bytes:
    """Sérialise un cas de façon déterministe (octets UTF-8, fin de ligne LF)."""
    text = json.dumps(case, sort_keys=True, indent=1, ensure_ascii=False) + "\n"
    return text.encode("utf-8")


def dump_probe(name: str, conn: sqlite3.Connection) -> int:
    """Réécrit `cases/<name>/` à partir de la sonde `name` ; retourne le nombre de cas."""
    target = CASES_DIR / name
    if target.exists():
        for old in target.glob("*.json"):
            old.unlink()
    target.mkdir(parents=True, exist_ok=True)
    count = 0
    for item in PROBES[name](conn):
        case_input, case_output, *tolerance = item
        case = {
            "probe": name,
            "input": case_input,
            "output": case_output,
            "tolerance": tolerance[0] if tolerance else TOLERANCE,
        }
        (target / f"{count:03d}.json").write_bytes(_encode(case))
        count += 1
    return count


def main(probe: str | None = None) -> None:
    """Régénère les cas de la sonde `probe` (ou de toutes les sondes si `None`)."""
    names = [probe] if probe else sorted(PROBES)
    unknown = [n for n in names if n not in PROBES]
    if unknown:
        raise SystemExit(f"[ERREUR] sonde inconnue : {', '.join(unknown)}")
    uri = f"file:{PARITY_DB.resolve().as_posix()}?mode=ro"
    conn = sqlite3.connect(uri, uri=True)
    try:
        for name in names:
            count = dump_probe(name, conn)
            print(f"[OK] {name} : {count} cas dans {CASES_DIR / name}")
    finally:
        conn.close()


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else None)
