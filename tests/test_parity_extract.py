"""Tests de l'extrait de parité (SPEC-61, tâche 308).

Base de production simulée dans tmp_path (schéma réel de `champions`, colonnes `puuid` et
`game_id` dans predictions et une table `game_records` hors liste). Aucun accès à data/db.db.
"""

import hashlib
import json
import sqlite3
from pathlib import Path

import pytest

from scripts.parity.extract_fixture import (
    PARITY_DB_NAME,
    WHITELIST,
    extract,
)

PUUID = "PUUID-SECRET-0001"
GAME_ID = "EUW1_SECRET_42"
NOTE = "NOTE-PERSO-HORS-LISTE"


def _sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _make_prod_db(path: Path) -> None:
    """Base au schéma de production (champions réel) avec données sensibles."""
    conn = sqlite3.connect(path)
    conn.executescript("""
        CREATE TABLE champions (id INTEGER PRIMARY KEY, key TEXT, name TEXT, title TEXT,
            created_at TEXT, updated_at TEXT);
        CREATE TABLE champion_lanes (champion INTEGER, lane TEXT, share REAL,
            note_perso TEXT);
        CREATE TABLE matchups (id INTEGER PRIMARY KEY, champion INTEGER NOT NULL,
            enemy INTEGER NOT NULL, winrate REAL NOT NULL, delta1 REAL NOT NULL,
            delta2 REAL NOT NULL, pickrate REAL NOT NULL, games INTEGER NOT NULL, lane TEXT);
        CREATE TABLE synergies (id INTEGER PRIMARY KEY, champion INTEGER NOT NULL,
            ally INTEGER NOT NULL, winrate REAL NOT NULL, delta1 REAL NOT NULL,
            delta2 REAL NOT NULL, pickrate REAL NOT NULL, games INTEGER NOT NULL, lane TEXT);
        CREATE TABLE champion_scores (id INTEGER, lane TEXT, avg_delta2 REAL, variance REAL,
            coverage REAL, peak_impact REAL, volatility REAL, target_ratio REAL);
        CREATE TABLE db_meta (key TEXT PRIMARY KEY, value TEXT, updated_at TEXT);
        CREATE TABLE predictions (id INTEGER PRIMARY KEY, ally_champions TEXT,
            ally_lanes TEXT, enemy_champions TEXT, strategy TEXT, model_version TEXT,
            predicted_probability REAL, outcome INTEGER, recommended_champion_id INTEGER,
            picked_champion_id INTEGER, adherence_gap_pts REAL, created_utc TEXT,
            puuid TEXT, game_id TEXT);
        CREATE TABLE game_records (puuid TEXT, game_id TEXT, champion TEXT);
        """)
    conn.executemany(
        "INSERT INTO champions VALUES (?, ?, ?, ?, ?, ?)",
        [
            (1, "1", "Malphite", "the Shard", "2026", "2026"),
            (2, "2", "Nasus", "the Curator", "2026", "2026"),
            (3, "3", "Darius", "Hand of Noxus", "2026", "2026"),
            (4, "4", "Teemo", "the Swift Scout", "2026", "2026"),
        ],
    )
    conn.executemany(
        "INSERT INTO matchups (champion, enemy, winrate, delta1, delta2, pickrate, games, lane)"
        " VALUES (?, ?, 0.5, 0.0, 0.0, 0.1, 100, 'TOP')",
        [(c, e) for c in (1, 2, 3, 4) for e in (1, 2, 3, 4) if c != e],
    )
    conn.executemany(
        "INSERT INTO synergies (champion, ally, winrate, delta1, delta2, pickrate, games, lane)"
        " VALUES (?, ?, 0.5, 0.0, 0.0, 0.1, 100, 'TOP')",
        [(c, a) for c in (1, 2, 3, 4) for a in (1, 2, 3, 4) if c != a],
    )
    conn.execute("INSERT INTO champion_lanes VALUES (1, 'TOP', 0.2, ?)", (NOTE,))
    conn.execute("INSERT INTO champion_scores VALUES (1, 'TOP', 0.7, 0, 0, 0, 0, 0)")
    conn.executemany(
        "INSERT INTO db_meta (key, value) VALUES (?, ?)",
        [("last_update_patch", "14"), ("champion_count", "4")],
    )
    conn.execute(
        "INSERT INTO predictions (ally_champions, ally_lanes, enemy_champions, strategy,"
        " model_version, predicted_probability, outcome, recommended_champion_id,"
        " picked_champion_id, adherence_gap_pts, created_utc, puuid, game_id)"
        " VALUES ('[1]', '[\"TOP\"]', '[2]', 'trio', 'wp-1', 0.55, 1, 1, 1, 3.0,"
        " '2026-12-01T00:00:00', ?, ?)",
        (PUUID, GAME_ID),
    )
    conn.execute("INSERT INTO game_records VALUES (?, ?, 'Malphite')", (PUUID, GAME_ID))
    conn.commit()
    conn.close()


@pytest.fixture
def prod(tmp_path):
    """Base source simulée et fichier de pools, dans tmp_path."""
    source = tmp_path / "prod" / "db.db"
    source.parent.mkdir()
    _make_prod_db(source)
    pools = tmp_path / "prod" / "champion_pools.json"
    pools.write_text(
        json.dumps(
            {
                "custom_pools": [
                    {
                        "name": "Mon pool secret",
                        "champions": ["Malphite", "Nasus"],
                        "description": "pool de test",
                        "role": "TOP",
                        "created_by": "user",
                        "tags": [],
                    }
                ]
            }
        ),
        encoding="utf-8",
    )
    return source, pools, tmp_path / "out"


def test_extract_keeps_only_whitelist_tables(prod):
    source, pools, dest = prod
    extract(source, dest, pools)
    conn = sqlite3.connect(dest / PARITY_DB_NAME)
    tables = {r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type='table'")}
    conn.close()
    assert tables == set(WHITELIST)
    assert "game_records" not in tables


def test_extract_has_no_puuid_or_game_id(prod):
    source, pools, dest = prod
    extract(source, dest, pools)
    db = dest / PARITY_DB_NAME
    conn = sqlite3.connect(db)
    for table in WHITELIST:
        cols = [r[1] for r in conn.execute(f'PRAGMA table_info("{table}")')]
        assert "puuid" not in cols, table
        assert "game_id" not in cols, table
    conn.close()
    raw = db.read_bytes()
    assert PUUID.encode() not in raw
    assert GAME_ID.encode() not in raw


def test_every_table_keeps_whitelist_columns_only(prod):
    """Une colonne de la source absente de la liste blanche (note_perso) n'est jamais copiée."""
    source, pools, dest = prod
    extract(source, dest, pools)
    db = dest / PARITY_DB_NAME
    conn = sqlite3.connect(db)
    for table, expected in WHITELIST.items():
        cols = [r[1] for r in conn.execute(f'PRAGMA table_info("{table}")')]
        assert cols == expected, table
    conn.close()
    assert NOTE.encode() not in db.read_bytes()


def test_source_is_untouched(prod):
    source, pools, dest = prod
    before = _sha(source)
    extract(source, dest, pools)
    assert _sha(source) == before


def test_missing_expected_column_fails(prod):
    source, pools, dest = prod
    conn = sqlite3.connect(source)
    conn.execute("ALTER TABLE predictions DROP COLUMN outcome")
    conn.commit()
    conn.close()
    with pytest.raises(SystemExit, match="outcome"):
        extract(source, dest, pools)


def test_fallback_filters_matchups_on_pool_champions(prod):
    source, pools, dest = prod
    manifest = extract(source, dest, pools, max_bytes=1)
    assert manifest["filtered_by_pools"] is True
    conn = sqlite3.connect(dest / PARITY_DB_NAME)
    champions_in_matchups = {r[0] for r in conn.execute("SELECT DISTINCT champion FROM matchups")}
    champions_in_synergies = {r[0] for r in conn.execute("SELECT DISTINCT champion FROM synergies")}
    full_count = conn.execute("SELECT COUNT(*) FROM champions").fetchone()[0]
    conn.close()
    assert champions_in_matchups == {1, 2}
    assert champions_in_synergies == {1, 2}
    assert full_count == 4


def test_pools_json_has_champion_lists_only(prod):
    source, pools, dest = prod
    extract(source, dest, pools)
    data = json.loads((dest / "pools.json").read_text(encoding="utf-8"))
    assert data == [["Malphite", "Nasus"]]
    assert "Mon pool secret" not in (dest / "pools.json").read_text(encoding="utf-8")


def test_manifest_describes_extract(prod):
    source, pools, dest = prod
    manifest = extract(source, dest, pools)
    on_disk = json.loads((dest / "manifest.json").read_text(encoding="utf-8"))
    assert on_disk == manifest
    assert manifest["patch"] == "14"
    assert manifest["filtered_by_pools"] is False
    assert manifest["rows"]["champions"] == 4
    assert manifest["rows"]["matchups"] == 12
    assert manifest["parity_db_sha256"] == _sha(dest / PARITY_DB_NAME)
    assert manifest["date_utc"]
