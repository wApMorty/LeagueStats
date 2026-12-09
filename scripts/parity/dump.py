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

USAGE:
    python -m scripts.parity.dump              # toutes les sondes
    python -m scripts.parity.dump champion_names
"""

import json
import sqlite3
import sys
from collections.abc import Callable, Iterable
from pathlib import Path
from typing import Any

from src.champion_name_normalization import (
    denormalize_champion_name_from_url,
    normalize_champion_name_for_onetricks,
    normalize_champion_name_for_url,
)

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


PROBES: dict[str, Callable[[sqlite3.Connection], Iterable[tuple[Any, ...]]]] = {
    "champion_names": _champion_names_probe,
    "reference_tables": _reference_tables_probe,
    "predictions_split": _predictions_split_probe,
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
