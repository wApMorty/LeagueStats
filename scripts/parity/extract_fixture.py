"""Extrait anonymisé de `data/db.db` pour les tests de parité (SPEC-61, tâche 308).

La source est ouverte en lecture seule (`mode=ro`) et n'est jamais modifiée (sha256 vérifié
avant et après). Sorties dans `tests/fixtures/parity/` :
    - parity.db     : tables de `WHITELIST`, colonnes listées seulement (aucun `puuid`) ;
    - pools.json    : listes de champions des pools personnalisés, sans nom ni rôle ;
    - manifest.json : patch, date UTC, lignes par table, sha256 de parity.db, filtered_by_pools.

Si parity.db dépasse `MAX_BYTES`, la copie est refaite en ne gardant que les matchups et
synergies des champions des pools.

USAGE:
    python -m scripts.parity.extract_fixture
"""

import hashlib
import json
import sqlite3
from datetime import datetime, timezone
from pathlib import Path

from src.pool_manager import get_user_data_path

PROJECT_ROOT = Path(__file__).resolve().parents[2]
SOURCE_DB = PROJECT_ROOT / "data" / "db.db"
DEST_DIR = PROJECT_ROOT / "tests" / "fixtures" / "parity"
PARITY_DB_NAME = "parity.db"
POOLS_NAME = "pools.json"
MANIFEST_NAME = "manifest.json"
POOLS_FILENAME = "champion_pools.json"
MAX_BYTES = 20 * 1024**2
PATCH_KEY = "last_update_patch"

# Liste blanche : seules ces tables et ces colonnes sont copiées, jamais une colonne lue dans la
# source (une colonne ajoutée plus tard, personnelle ou non, n'entre pas sans passer par ici).
_STATS = ["id", "champion", "winrate", "delta1", "delta2", "pickrate", "games", "lane"]
WHITELIST: dict[str, list[str]] = {
    "champions": ["id", "key", "name", "title", "created_at", "updated_at"],
    "champion_lanes": ["champion", "lane", "share"],
    "matchups": _STATS[:2] + ["enemy"] + _STATS[2:],
    "synergies": _STATS[:2] + ["ally"] + _STATS[2:],
    "champion_scores": [
        "id",
        "lane",
        "avg_delta2",
        "variance",
        "coverage",
        "peak_impact",
        "volatility",
        "target_ratio",
    ],
    "db_meta": ["key", "value", "updated_at"],
    "predictions": [
        "ally_champions",
        "ally_lanes",
        "enemy_champions",
        "strategy",
        "model_version",
        "predicted_probability",
        "outcome",
        "recommended_champion_id",
        "picked_champion_id",
    ],
}
# Tables réduites aux champions des pools quand l'extrait dépasse MAX_BYTES.
FILTERED_TABLES = ("matchups", "synergies")


def _ident(name: str) -> str:
    """Identifiant SQL entre guillemets (noms issus de WHITELIST ou du schéma validé)."""
    return '"' + name.replace('"', '""') + '"'


def _sha256(path: Path) -> str:
    """sha256 hexadécimal d'un fichier, lu par blocs."""
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def _load_pools(pools_path: Path) -> list[list[str]]:
    """Listes de champions des pools personnalisés, sans nom, rôle ni description."""
    if not pools_path.exists():
        raise SystemExit(f"[ERREUR] fichier de pools introuvable : {pools_path}")
    with open(pools_path, "r", encoding="utf-8") as f:
        data = json.load(f)
    return [list(pool.get("champions", [])) for pool in data.get("custom_pools", [])]


def _table_columns(conn: sqlite3.Connection, table: str) -> list[str]:
    """Colonnes de `main.<table>` dans l'ordre du schéma ; liste vide si la table est absente."""
    # PRAGMA n'accepte pas de paramètre : `table` vient de WHITELIST, jamais d'une saisie.
    rows = conn.execute(f"PRAGMA main.table_info({_ident(table)})").fetchall()
    return [row[1] for row in rows]


def _check_schema(conn: sqlite3.Connection) -> dict[str, list[str]]:
    """Vérifie la source contre WHITELIST et renvoie les colonnes à copier par table."""
    for table, columns in WHITELIST.items():
        present = _table_columns(conn, table)
        if not present:
            raise SystemExit(f"[ERREUR] table absente de la source : {table}")
        missing = [c for c in columns if c not in present]
        if missing:
            raise SystemExit(
                f"[ERREUR] colonne(s) attendue(s) absente(s) de {table} : {', '.join(missing)}"
            )
    return WHITELIST


def _copy(
    conn: sqlite3.Connection,
    dest_db: Path,
    plan: dict[str, list[str]],
    pool_names: list[str] | None,
) -> dict[str, int]:
    """Recrée `dest_db` à partir de `main` ; renvoie le nombre de lignes par table.

    `pool_names` non None : matchups et synergies filtrés sur les champions de ces noms.
    """
    if dest_db.exists():
        dest_db.unlink()
    conn.execute("ATTACH DATABASE ? AS dest", (str(dest_db),))
    counts: dict[str, int] = {}
    try:
        for table, columns in plan.items():
            cols_sql = ", ".join(_ident(c) for c in columns)
            where = ""
            params: tuple[str, ...] = ()
            if pool_names is not None and table in FILTERED_TABLES:
                where = (
                    " WHERE champion IN (SELECT id FROM main.champions"
                    " WHERE name IN (SELECT value FROM json_each(?)))"
                )
                params = (json.dumps(pool_names),)
            conn.execute(
                f"CREATE TABLE dest.{_ident(table)} AS "
                f"SELECT {cols_sql} FROM main.{_ident(table)}{where}",
                params,
            )
            counts[table] = conn.execute(f"SELECT COUNT(*) FROM dest.{_ident(table)}").fetchone()[0]
        conn.execute("VACUUM dest")
    finally:
        conn.execute("DETACH DATABASE dest")
    return counts


def extract(
    source: Path,
    dest_dir: Path,
    pools_path: Path,
    max_bytes: int = MAX_BYTES,
) -> dict:
    """Écrit parity.db, pools.json et manifest.json dans `dest_dir` ; renvoie le manifest.

    Raises:
        SystemExit: colonne ou table attendue absente, colonne interdite, pools introuvables,
            ou source modifiée pendant l'extraction.
    """
    pools = _load_pools(pools_path)
    dest_dir.mkdir(parents=True, exist_ok=True)
    dest_db = dest_dir / PARITY_DB_NAME
    source_sha_before = _sha256(source)

    uri = f"file:{source.resolve().as_posix()}?mode=ro"
    conn = sqlite3.connect(uri, uri=True, isolation_level=None)
    try:
        plan = _check_schema(conn)
        counts = _copy(conn, dest_db, plan, None)
        filtered = False
        if dest_db.stat().st_size > max_bytes:
            pool_names = sorted({name for pool in pools for name in pool})
            counts = _copy(conn, dest_db, plan, pool_names)
            filtered = True
            if dest_db.stat().st_size > max_bytes:
                print(f"[ALERTE] parity.db reste au-dessus de {max_bytes} octets après filtre")
        patch_row = conn.execute(
            "SELECT value FROM main.db_meta WHERE key = ?", (PATCH_KEY,)
        ).fetchone()
    finally:
        conn.close()

    if _sha256(source) != source_sha_before:
        raise SystemExit("[ERREUR] la base source a été modifiée pendant l'extraction")

    with open(dest_dir / POOLS_NAME, "w", encoding="utf-8") as f:
        json.dump(pools, f, indent=2, ensure_ascii=False)
        f.write("\n")

    manifest = {
        "patch": patch_row[0] if patch_row else None,
        "date_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "rows": counts,
        "parity_db_sha256": _sha256(dest_db),
        "filtered_by_pools": filtered,
    }
    with open(dest_dir / MANIFEST_NAME, "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2, ensure_ascii=False)
        f.write("\n")
    return manifest


def main() -> None:
    """Extrait `data/db.db` vers `tests/fixtures/parity/`."""
    if not SOURCE_DB.exists():
        raise SystemExit(f"[ERREUR] base source introuvable : {SOURCE_DB}")
    pools_path = Path(get_user_data_path(POOLS_FILENAME))
    manifest = extract(SOURCE_DB, DEST_DIR, pools_path)
    print(
        f"[OK] {DEST_DIR / PARITY_DB_NAME} : patch {manifest['patch']}, "
        f"filtré par pools : {manifest['filtered_by_pools']}"
    )
    for table, count in manifest["rows"].items():
        print(f"[DATA] {table} : {count} lignes")


if __name__ == "__main__":
    main()
