"""Extrait anonymisé de `data/db.db` et `data/crawl.db` pour les tests de parité (SPEC-61, SPEC-64).

Les sources sont ouvertes en lecture seule (`mode=ro`) et ne sont jamais modifiées (sha256 vérifié
avant et après). Sorties dans `tests/fixtures/parity/` :
    - parity.db       : tables de `WHITELIST` (colonnes listées seulement), et `game_records`
                        (40 dernières parties personnelles, `raw_*` anonymisés) ;
    - crawl_parity.db : 500 parties du crawl tirées avec une graine fixe (`crawl_games` décompressé,
                        anonymisé, recompressé) et leurs `crawl_histories` ;
    - pools.json      : listes de champions des pools personnalisés, sans nom ni rôle ;
    - manifest.json   : patch, date UTC, lignes par table, sha256 des bases, filtered_by_pools.

Chaque identifiant de compte (clés de `SENSITIVE_KEYS`, `name`/`tag` d'un objet joueur) est remplacé
par un jeton stable (`p0001` pour un `puuid`, `n0001` pour le reste), le même pour toutes les parties
et tables. Une garde finale (`_assert_no_puuid`) échoue si un identifiant de forme connue subsiste.

Si parity.db dépasse `MAX_BYTES`, la copie est refaite en ne gardant que les matchups et
synergies des champions des pools.

USAGE:
    python -m scripts.parity.extract_fixture [--no-crawl]
"""

import argparse
import hashlib
import json
import random
import re
import sqlite3
import zlib
from datetime import datetime, timezone
from pathlib import Path

from src.pool_manager import get_user_data_path

PROJECT_ROOT = Path(__file__).resolve().parents[2]
SOURCE_DB = PROJECT_ROOT / "data" / "db.db"
CRAWL_DB = PROJECT_ROOT / "data" / "crawl.db"
DEST_DIR = PROJECT_ROOT / "tests" / "fixtures" / "parity"
PARITY_DB_NAME = "parity.db"
CRAWL_PARITY_DB_NAME = "crawl_parity.db"
POOLS_NAME = "pools.json"
MANIFEST_NAME = "manifest.json"
POOLS_FILENAME = "champion_pools.json"
MAX_BYTES = 20 * 1024**2
PATCH_KEY = "last_update_patch"
PERSONAL_GAMES = 40
CRAWL_GAMES = 500
CRAWL_SEED = 0
CRAWL_TABLES = ("crawl_games", "crawl_histories")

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
# Parties personnelles : colonnes copiées dans parity.db (`captured_utc` exclu), `raw_*` anonymisés.
PERSONAL_COLUMNS: dict[str, str] = {
    "game_id": "INTEGER",
    "queue_id": "INTEGER",
    "game_creation_utc": "TEXT",
    "duration_s": "INTEGER",
    "player_participant_id": "INTEGER",
    "raw_game": "TEXT",
    "raw_timeline": "TEXT",
    "raw_eog": "TEXT",
    "puuid": "TEXT",
}
# Clés dont la valeur identifie un compte ou un pseudo (relevées dans raw_game, raw_eog, raw_timeline
# et le raw décompressé du crawl). Les nombres (participantId, championId, gameId) ne bougent pas.
SENSITIVE_KEYS = frozenset(
    {
        "puuid",
        "summonerId",
        "accountId",
        "currentAccountId",
        "gameName",
        "tagLine",
        "summonerName",
        "riotIdGameName",
        "riotIdTagLine",
        "riotIdTagline",
        "multiUserChatId",
    }
)
# Clés identifiantes seulement dans un objet joueur (objet qui contient aussi une clé `puuid`).
PLAYER_NAME_KEYS = frozenset({"name", "tag"})
# Tables réduites aux champions des pools quand l'extrait dépasse MAX_BYTES.
FILTERED_TABLES = ("matchups", "synergies")
# Formes d'identifiant de compte à refuser dans toute colonne texte ou blob zlib de l'extrait.
_ACCOUNT_ID_PATTERNS = (
    (
        "UUID",
        re.compile(
            r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}",
            re.IGNORECASE,
        ),
    ),
    ("78 caractères", re.compile(r"[A-Za-z0-9_-]{78}")),
)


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


def _token(tokens: dict[str, dict[str, str]], kind: str, value: object) -> str:
    """Jeton stable de `value` dans l'espace `kind` (`p` pour un puuid, `n` pour le reste)."""
    table = tokens.setdefault(kind, {})
    key = str(value)
    if key not in table:
        table[key] = f"{kind}{len(table) + 1:04d}"
    return table[key]


def anonymize(value: object, tokens: dict[str, dict[str, str]]) -> object:
    """Copie de `value` (JSON décodé) où les identifiants de compte sont remplacés par des jetons.

    `name` et `tag` ne sont remplacés que dans un objet qui contient aussi une clé `puuid`.
    `tokens` est partagé entre les appels : un même identifiant donne le même jeton.
    """
    if isinstance(value, list):
        return [anonymize(item, tokens) for item in value]
    if not isinstance(value, dict):
        return value
    is_player = "puuid" in value
    out: dict[str, object] = {}
    for key, item in value.items():
        if key in SENSITIVE_KEYS or (is_player and key in PLAYER_NAME_KEYS):
            out[key] = _replace(key, item, tokens)
        else:
            out[key] = anonymize(item, tokens)
    return out


def _replace(key: str, item: object, tokens: dict[str, dict[str, str]]) -> object:
    """Valeur d'une clé identifiante : jeton, ou inchangée si vide ou nulle."""
    if item is None or item == "":
        return item
    if isinstance(item, (dict, list)):
        return anonymize(item, tokens)
    return _token(tokens, "p" if key == "puuid" else "n", item)


def _as_text(value: object) -> str | None:
    """Texte d'une valeur de cellule : chaîne telle quelle, blob décompressé si zlib."""
    if isinstance(value, str):
        return value
    if isinstance(value, bytes):
        try:
            return zlib.decompress(value).decode("utf-8", "replace")
        except zlib.error:
            return value.decode("utf-8", "replace")
    return None


def _assert_no_puuid(path: Path) -> None:
    """Lève SystemExit si une colonne texte ou un blob zlib de `path` contient un identifiant.

    Motifs : UUID des `puuid` LCU (36 caractères) et forme de 78 caractères de l'API Riot.
    """
    conn = sqlite3.connect(f"file:{path.resolve().as_posix()}?mode=ro", uri=True)
    try:
        tables = [r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type='table'")]
        for table in tables:
            for row in conn.execute(f"SELECT * FROM {_ident(table)}"):
                for value in row:
                    text = _as_text(value)
                    if text is None:
                        continue
                    for label, pattern in _ACCOUNT_ID_PATTERNS:
                        if pattern.search(text):
                            raise SystemExit(
                                f"[ERREUR] identifiant de compte non anonymisé ({label}) "
                                f"dans {path.name}, table {table}"
                            )
    finally:
        conn.close()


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
    """Vérifie la source contre WHITELIST et PERSONAL_COLUMNS ; renvoie les colonnes par table."""
    for table, columns in {**WHITELIST, "game_records": list(PERSONAL_COLUMNS)}.items():
        present = _table_columns(conn, table)
        if not present:
            raise SystemExit(f"[ERREUR] table absente de la source : {table}")
        missing = [c for c in columns if c not in present]
        if missing:
            raise SystemExit(
                f"[ERREUR] colonne(s) attendue(s) absente(s) de {table} : {', '.join(missing)}"
            )
    return WHITELIST


def _copy_personal(conn: sqlite3.Connection, tokens: dict[str, dict[str, str]]) -> int:
    """Copie les 40 dernières parties personnelles anonymisées dans `dest.game_records`."""
    names = list(PERSONAL_COLUMNS)
    cols_sql = ", ".join(_ident(c) for c in names)
    conn.execute(
        f"CREATE TABLE dest.game_records ({', '.join(f'{_ident(c)} {t}' for c, t in PERSONAL_COLUMNS.items())})"
    )
    rows = conn.execute(
        f"SELECT {cols_sql} FROM main.game_records ORDER BY game_creation_utc DESC LIMIT ?",
        (PERSONAL_GAMES,),
    ).fetchall()
    out = []
    for row in rows:
        record = dict(zip(names, row))
        for key in ("raw_game", "raw_timeline", "raw_eog"):
            if record[key] is not None:
                record[key] = json.dumps(
                    anonymize(json.loads(record[key]), tokens), ensure_ascii=False
                )
        if record["puuid"] is not None:
            record["puuid"] = _token(tokens, "p", record["puuid"])
        out.append(tuple(record[c] for c in names))
    marks = ", ".join("?" for _ in names)
    conn.executemany(f"INSERT INTO dest.game_records ({cols_sql}) VALUES ({marks})", out)
    return len(out)


def _copy(
    conn: sqlite3.Connection,
    dest_db: Path,
    plan: dict[str, list[str]],
    pool_names: list[str] | None,
    tokens: dict[str, dict[str, str]],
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
        counts["game_records"] = _copy_personal(conn, tokens)
        conn.execute("VACUUM dest")
    finally:
        conn.execute("DETACH DATABASE dest")
    return counts


def _insert(out: sqlite3.Connection, table: str, names: list[str], rows: list[list]) -> None:
    """Insère `rows` dans `table` de la base de sortie, colonnes `names`."""
    cols_sql = ", ".join(_ident(c) for c in names)
    marks = ", ".join("?" for _ in names)
    out.executemany(f"INSERT INTO {_ident(table)} ({cols_sql}) VALUES ({marks})", rows)


def extract_crawl(
    crawl_source: Path,
    dest_dir: Path,
    tokens: dict[str, dict[str, str]] | None = None,
) -> dict[str, int]:
    """Écrit `crawl_parity.db` dans `dest_dir` ; renvoie le nombre de lignes par table.

    `CRAWL_GAMES` parties dont `raw` n'est ni NULL ni vide, tirées par `random.Random(CRAWL_SEED)`
    sur les `game_id` triés. `crawl_frontier` n'est pas copiée (que des `puuid`).

    Raises:
        SystemExit: source modifiée pendant l'extraction, ou identifiant restant dans la sortie.
    """
    if tokens is None:
        tokens = {}
    dest_dir.mkdir(parents=True, exist_ok=True)
    dest = dest_dir / CRAWL_PARITY_DB_NAME
    if dest.exists():
        dest.unlink()
    source_sha_before = _sha256(crawl_source)

    uri = f"file:{crawl_source.resolve().as_posix()}?mode=ro"
    src = sqlite3.connect(uri, uri=True, isolation_level=None)
    out = sqlite3.connect(dest)
    try:
        ids = [
            r[0]
            for r in src.execute(
                "SELECT game_id FROM main.crawl_games"
                " WHERE raw IS NOT NULL AND length(raw) > 0 ORDER BY game_id"
            )
        ]
        chosen = sorted(random.Random(CRAWL_SEED).sample(ids, min(CRAWL_GAMES, len(ids))))
        params = (json.dumps(chosen),)
        for table in CRAWL_TABLES:
            (ddl,) = src.execute(
                "SELECT sql FROM main.sqlite_master WHERE type='table' AND name=?",
                (table,),
            ).fetchone()
            out.execute(ddl)
        counts = {
            "crawl_games": _copy_crawl_games(src, out, params, tokens),
            "crawl_histories": _copy_crawl_histories(src, out, params, tokens),
        }
        out.commit()
    finally:
        out.close()
        src.close()

    if _sha256(crawl_source) != source_sha_before:
        raise SystemExit("[ERREUR] la base crawl source a été modifiée pendant l'extraction")
    _assert_no_puuid(dest)
    return counts


def _copy_crawl_games(
    src: sqlite3.Connection,
    out: sqlite3.Connection,
    params: tuple[str],
    tokens: dict[str, dict[str, str]],
) -> int:
    """Copie les parties choisies : `raw` décompressé, anonymisé, recompressé (zlib, défaut)."""
    cur = src.execute(
        "SELECT * FROM main.crawl_games WHERE game_id IN (SELECT value FROM json_each(?))"
        " ORDER BY game_id",
        params,
    )
    names = [d[0] for d in cur.description]
    raw_at = names.index("raw")
    rows = []
    for row in cur.fetchall():
        row = list(row)
        if row[raw_at]:
            game = json.loads(zlib.decompress(row[raw_at]).decode("utf-8"))
            text = json.dumps(anonymize(game, tokens), ensure_ascii=False)
            row[raw_at] = zlib.compress(text.encode("utf-8"))
        rows.append(row)
    _insert(out, "crawl_games", names, rows)
    return len(rows)


def _copy_crawl_histories(
    src: sqlite3.Connection,
    out: sqlite3.Connection,
    params: tuple[str],
    tokens: dict[str, dict[str, str]],
) -> int:
    """Copie les `crawl_histories` des parties choisies, `puuid` remplacé par son jeton."""
    cur = src.execute(
        "SELECT * FROM main.crawl_histories WHERE game_id IN (SELECT value FROM json_each(?))",
        params,
    )
    names = [d[0] for d in cur.description]
    puuid_at = names.index("puuid")
    rows = []
    for row in cur.fetchall():
        row = list(row)
        row[puuid_at] = _token(tokens, "p", row[puuid_at])
        rows.append(row)
    _insert(out, "crawl_histories", names, rows)
    return len(rows)


def extract(
    source: Path,
    dest_dir: Path,
    pools_path: Path,
    max_bytes: int = MAX_BYTES,
    crawl_source: Path | None = None,
) -> dict:
    """Écrit parity.db, pools.json, manifest.json (et crawl_parity.db si `crawl_source`).

    Renvoie le manifest.

    Raises:
        SystemExit: colonne ou table attendue absente, identifiant restant dans une sortie,
            pools introuvables, ou source modifiée pendant l'extraction.
    """
    pools = _load_pools(pools_path)
    dest_dir.mkdir(parents=True, exist_ok=True)
    dest_db = dest_dir / PARITY_DB_NAME
    source_sha_before = _sha256(source)
    tokens: dict[str, dict[str, str]] = {}

    uri = f"file:{source.resolve().as_posix()}?mode=ro"
    conn = sqlite3.connect(uri, uri=True, isolation_level=None)
    try:
        plan = _check_schema(conn)
        counts = _copy(conn, dest_db, plan, None, tokens)
        filtered = False
        if dest_db.stat().st_size > max_bytes:
            pool_names = sorted({name for pool in pools for name in pool})
            counts = _copy(conn, dest_db, plan, pool_names, tokens)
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
    _assert_no_puuid(dest_db)

    crawl_rows = None
    crawl_sha = None
    if crawl_source is not None:
        crawl_rows = extract_crawl(crawl_source, dest_dir, tokens)
        crawl_sha = _sha256(dest_dir / CRAWL_PARITY_DB_NAME)

    with open(dest_dir / POOLS_NAME, "w", encoding="utf-8") as f:
        json.dump(pools, f, indent=2, ensure_ascii=False)
        f.write("\n")

    manifest = {
        "patch": patch_row[0] if patch_row else None,
        "date_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "rows": counts,
        "parity_db_sha256": _sha256(dest_db),
        "filtered_by_pools": filtered,
        "personal_games": counts["game_records"],
        "crawl_rows": crawl_rows,
        "crawl_parity_db_sha256": crawl_sha,
        "crawl_seed": CRAWL_SEED,
    }
    with open(dest_dir / MANIFEST_NAME, "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2, ensure_ascii=False)
        f.write("\n")
    return manifest


def main(argv: list[str] | None = None) -> None:
    """Extrait `data/db.db` (et `data/crawl.db`) vers `tests/fixtures/parity/`."""
    parser = argparse.ArgumentParser(description="Extrait anonymisé pour les tests de parité.")
    parser.add_argument("--no-crawl", action="store_true", help="n'écrit pas crawl_parity.db")
    args = parser.parse_args(argv)

    if not SOURCE_DB.exists():
        raise SystemExit(f"[ERREUR] base source introuvable : {SOURCE_DB}")
    crawl_source = None
    if not args.no_crawl:
        if CRAWL_DB.exists():
            crawl_source = CRAWL_DB
        else:
            print(f"[ALERTE] base crawl introuvable, crawl_parity.db non écrit : {CRAWL_DB}")
    pools_path = Path(get_user_data_path(POOLS_FILENAME))
    manifest = extract(SOURCE_DB, DEST_DIR, pools_path, crawl_source=crawl_source)
    print(
        f"[OK] {DEST_DIR / PARITY_DB_NAME} : patch {manifest['patch']}, "
        f"filtré par pools : {manifest['filtered_by_pools']}"
    )
    for table, count in manifest["rows"].items():
        print(f"[DATA] {table} : {count} lignes")
    if manifest["crawl_rows"] is not None:
        print(f"[OK] {DEST_DIR / CRAWL_PARITY_DB_NAME}")
        for table, count in manifest["crawl_rows"].items():
            print(f"[DATA] crawl {table} : {count} lignes")


if __name__ == "__main__":
    main()
