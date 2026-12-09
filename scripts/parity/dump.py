"""Génère les cas de parité Python -> Rust (SPEC-61 §4.5, tâche 309).

Chaque sonde lit `tests/fixtures/parity/parity.db` (lecture seule), calcule la sortie Python de
la fonction testée et écrit un cas par fichier dans `tests/fixtures/parity/cases/<sonde>/` :
    {"probe", "input", "output", "tolerance": {"float_abs": 1e-9}}

Sortie déterministe : cas triés, `json.dumps` avec `sort_keys` et `indent=1`, fins de ligne LF.
Le dossier de chaque sonde est vidé puis réécrit à chaque exécution.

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

# Cas limites (espaces, apostrophes, alias, chaîne vide) absents de la base.
EXTRA_CHAMPION_NAMES = ["Jarvan IV", "Kai'Sa", "Dr. Mundo", "MonkeyKing", "Wukong", ""]


def _champion_names_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, Any]]:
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


PROBES: dict[str, Callable[[sqlite3.Connection], Iterable[tuple[Any, Any]]]] = {
    "champion_names": _champion_names_probe,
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
    for case_input, case_output in PROBES[name](conn):
        case = {
            "probe": name,
            "input": case_input,
            "output": case_output,
            "tolerance": TOLERANCE,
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
