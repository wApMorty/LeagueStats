"""Tests de l'extrait de parité (SPEC-61 tâche 308, SPEC-64 tâche 330).

Bases de production simulées dans tmp_path (schéma réel de `champions`, `game_records` avec des
identifiants de compte dans `raw_*`, crawl compressé en zlib). Aucun accès à data/db.db ni data/crawl.db.
"""

import hashlib
import json
import sqlite3
import zlib
from pathlib import Path

import pytest

import scripts.parity.extract_fixture as extract_fixture
from scripts.parity.extract_fixture import (
    CRAWL_PARITY_DB_NAME,
    PARITY_DB_NAME,
    PERSONAL_COLUMNS,
    WHITELIST,
    _assert_no_puuid,
    anonymize,
    extract,
    extract_crawl,
)

PUUID = "ec9454b2-941c-59b8-b2df-962329c1c3bc"
PUUID_LONG = "Q" * 39 + "-" + "z" * 38
GAME_NAME = "PseudoSecret"
TAG_LINE = "TagSecret"
SUMMONER = "InvocateurSecret"
CHAT_ID = "7998263451-eog"
NAME_PLAYER = "NomJoueurSecret"
TAG_PLAYER = "TagJoueurSecret"
NOTE = "NOTE-PERSO-HORS-LISTE"
SECRETS = (
    PUUID,
    PUUID_LONG,
    GAME_NAME,
    TAG_LINE,
    SUMMONER,
    CHAT_ID,
    NAME_PLAYER,
    TAG_PLAYER,
)


def _sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _raw_game(game_id: int) -> str:
    return json.dumps(
        {
            "gameId": game_id,
            "participantIdentities": [
                {
                    "participantId": 1,
                    "player": {
                        "puuid": PUUID,
                        "gameName": GAME_NAME,
                        "tagLine": TAG_LINE,
                        "summonerName": SUMMONER,
                        "summonerId": 123456,
                        "accountId": 654321,
                        "currentAccountId": 654321,
                        "name": NAME_PLAYER,
                        "tag": TAG_PLAYER,
                    },
                }
            ],
            "participants": [{"participantId": 1, "puuid": PUUID_LONG, "championId": 1}],
        }
    )


def _raw_eog() -> str:
    return json.dumps(
        {
            "riotIdGameName": GAME_NAME,
            "riotIdTagLine": TAG_LINE,
            "riotIdTagline": TAG_LINE,
            "multiUserChatId": CHAT_ID,
            "championId": 1,
        }
    )


def _make_prod_db(path: Path) -> None:
    """Base au schéma de production (champions, game_records réels) avec données sensibles."""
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
        CREATE TABLE game_records (
            game_id INTEGER PRIMARY KEY,
            queue_id INTEGER NOT NULL,
            game_creation_utc TEXT NOT NULL,
            duration_s INTEGER,
            player_participant_id INTEGER,
            raw_game TEXT NOT NULL,
            raw_timeline TEXT,
            raw_eog TEXT,
            captured_utc TEXT NOT NULL,
            puuid TEXT);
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
        " '2026-12-01T00:00:00', ?, 'EUW1_42')",
        (PUUID,),
    )
    for game_id, day in ((1001, "01"), (1002, "02")):
        conn.execute(
            "INSERT INTO game_records (game_id, queue_id, game_creation_utc, duration_s,"
            " player_participant_id, raw_game, raw_timeline, raw_eog, captured_utc, puuid)"
            " VALUES (?, 420, ?, 1800, 1, ?, '{\"frames\": []}', ?, '2026-12-03', ?)",
            (game_id, f"2026-12-{day}T10:00:00", _raw_game(game_id), _raw_eog(), PUUID),
        )
    conn.commit()
    conn.close()


def _make_crawl_db(path: Path) -> None:
    """Crawl au schéma réel : parties (raw zlib, NULL, vide), historiques, frontière."""
    conn = sqlite3.connect(path)
    conn.executescript("""
        CREATE TABLE crawl_games (
            game_id INTEGER PRIMARY KEY,
            queue_id INTEGER,
            game_version TEXT,
            game_creation_utc TEXT NOT NULL,
            duration_s INTEGER,
            blue_win INTEGER,
            depth INTEGER NOT NULL,
            raw BLOB,
            read_utc TEXT);
        CREATE TABLE crawl_histories (
            puuid TEXT NOT NULL,
            game_id INTEGER NOT NULL,
            creation_utc TEXT NOT NULL,
            queue_id INTEGER,
            champion_id INTEGER,
            win INTEGER,
            kills INTEGER,
            deaths INTEGER,
            assists INTEGER,
            cs INTEGER,
            duration_s INTEGER,
            PRIMARY KEY (puuid, game_id));
        CREATE TABLE crawl_frontier (puuid TEXT PRIMARY KEY, depth INTEGER);
        """)
    games = [
        (1, zlib.compress(_raw_game(1).encode("utf-8"))),
        (2, zlib.compress(_raw_game(2).encode("utf-8"))),
        (3, None),
        (4, b""),
        (5, zlib.compress(_raw_game(5).encode("utf-8"))),
    ]
    for game_id, raw in games:
        conn.execute(
            "INSERT INTO crawl_games (game_id, queue_id, game_creation_utc, depth, raw)"
            " VALUES (?, 420, '2026-12-01', 0, ?)",
            (game_id, raw),
        )
    conn.executemany(
        "INSERT INTO crawl_histories (puuid, game_id, creation_utc, champion_id)"
        " VALUES (?, ?, '2026-12-01', 1)",
        [(PUUID, 1), (PUUID_LONG, 2), (PUUID, 4)],
    )
    conn.execute("INSERT INTO crawl_frontier VALUES (?, 0)", (PUUID_LONG,))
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


@pytest.fixture
def crawl(tmp_path):
    """Crawl simulé dans tmp_path."""
    source = tmp_path / "prod" / "crawl.db"
    source.parent.mkdir(exist_ok=True)
    _make_crawl_db(source)
    return source


def test_extract_keeps_whitelist_tables_and_personal_games(prod):
    source, pools, dest = prod
    extract(source, dest, pools)
    conn = sqlite3.connect(dest / PARITY_DB_NAME)
    tables = {r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type='table'")}
    game_cols = [r[1] for r in conn.execute('PRAGMA table_info("game_records")')]
    conn.close()
    assert tables == set(WHITELIST) | {"game_records"}
    assert game_cols == list(PERSONAL_COLUMNS)
    assert "captured_utc" not in game_cols


def test_extract_has_no_puuid_column_in_whitelist_tables(prod):
    source, pools, dest = prod
    extract(source, dest, pools)
    db = dest / PARITY_DB_NAME
    conn = sqlite3.connect(db)
    for table in WHITELIST:
        cols = [r[1] for r in conn.execute(f'PRAGMA table_info("{table}")')]
        assert "puuid" not in cols, table
    conn.close()
    raw = db.read_bytes()
    for secret in SECRETS:
        assert secret.encode() not in raw, secret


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
    assert manifest["personal_games"] == 2
    assert manifest["parity_db_sha256"] == _sha(dest / PARITY_DB_NAME)
    assert manifest["crawl_rows"] is None
    assert manifest["crawl_parity_db_sha256"] is None
    assert manifest["crawl_seed"] == extract_fixture.CRAWL_SEED
    assert manifest["date_utc"]


def test_personal_games_anonymized_with_stable_tokens(prod):
    """Même puuid = même jeton dans les deux parties et dans la colonne puuid ; JSON relisible."""
    source, pools, dest = prod
    extract(source, dest, pools)
    conn = sqlite3.connect(dest / PARITY_DB_NAME)
    rows = conn.execute("SELECT game_id, puuid, raw_game, raw_eog FROM game_records").fetchall()
    conn.close()
    assert len(rows) == 2
    long_tokens = set()
    for _game_id, puuid, raw_game, raw_eog in rows:
        assert puuid == "p0001"
        game = json.loads(raw_game)
        player = game["participantIdentities"][0]["player"]
        assert player["puuid"] == "p0001"
        # Même valeur, même jeton : gameName de raw_game et riotIdGameName de raw_eog.
        assert player["gameName"] == json.loads(raw_eog)["riotIdGameName"]
        assert player["gameName"].startswith("n")
        assert player["name"] != NAME_PLAYER
        assert player["tag"] != TAG_PLAYER
        long_tokens.add(game["participants"][0]["puuid"])
    assert long_tokens == {"p0002"}


def test_anonymize_name_and_tag_only_inside_player_object():
    tokens: dict[str, dict[str, str]] = {}
    value = {
        "name": "Malphite",
        "tag": "x",
        "player": {
            "puuid": PUUID,
            "name": NAME_PLAYER,
            "tag": TAG_PLAYER,
            "championId": 1,
        },
    }
    out = anonymize(value, tokens)
    assert out["name"] == "Malphite"
    assert out["tag"] == "x"
    assert out["player"]["puuid"] == "p0001"
    assert out["player"]["name"] != NAME_PLAYER
    assert out["player"]["tag"] != TAG_PLAYER
    assert out["player"]["championId"] == 1


def test_crawl_extract_keeps_selected_games_and_drops_frontier(prod, crawl, tmp_path):
    source, pools, dest = prod
    manifest = extract(source, dest, pools, crawl_source=crawl)
    db = dest / CRAWL_PARITY_DB_NAME
    conn = sqlite3.connect(db)
    tables = {r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type='table'")}
    games = conn.execute("SELECT game_id, raw FROM crawl_games ORDER BY game_id").fetchall()
    histories = conn.execute(
        "SELECT puuid, game_id FROM crawl_histories ORDER BY game_id"
    ).fetchall()
    conn.close()
    assert tables == {"crawl_games", "crawl_histories"}
    assert [g for g, _ in games] == [1, 2, 5]
    assert manifest["crawl_rows"] == {"crawl_games": 3, "crawl_histories": 2}
    assert manifest["crawl_parity_db_sha256"] == _sha(db)
    assert manifest["crawl_seed"] == extract_fixture.CRAWL_SEED
    for _game_id, raw in games:
        text = zlib.decompress(raw).decode("utf-8")
        assert PUUID not in text
        assert PUUID_LONG not in text
        json.loads(text)
    assert PUUID.encode() not in db.read_bytes()
    assert all(p.startswith("p") for p, _ in histories)


def test_crawl_tokens_shared_with_personal_games(prod, crawl):
    """Le jeton de PUUID est le même dans parity.db (personnel) et crawl_parity.db (historiques)."""
    source, pools, dest = prod
    extract(source, dest, pools, crawl_source=crawl)
    conn = sqlite3.connect(dest / PARITY_DB_NAME)
    personal = conn.execute("SELECT puuid FROM game_records LIMIT 1").fetchone()[0]
    conn.close()
    conn = sqlite3.connect(dest / CRAWL_PARITY_DB_NAME)
    crawl_tokens = {r[0] for r in conn.execute("SELECT puuid FROM crawl_histories")}
    conn.close()
    assert personal in crawl_tokens


def test_crawl_sample_size_capped(prod, crawl, monkeypatch):
    source, pools, dest = prod
    monkeypatch.setattr(extract_fixture, "CRAWL_GAMES", 2)
    counts = extract_crawl(crawl, dest, {})
    assert counts["crawl_games"] == 2
    conn = sqlite3.connect(dest / CRAWL_PARITY_DB_NAME)
    assert conn.execute("SELECT COUNT(*) FROM crawl_games").fetchone()[0] == 2
    conn.close()


def test_source_crawl_is_untouched(prod, crawl):
    source, pools, dest = prod
    before = _sha(crawl)
    extract(source, dest, pools, crawl_source=crawl)
    assert _sha(crawl) == before


def _db_with_text(path: Path, value: object) -> Path:
    conn = sqlite3.connect(path)
    conn.execute("CREATE TABLE t (v)")
    conn.execute("INSERT INTO t VALUES (?)", (value,))
    conn.commit()
    conn.close()
    return path


def test_assert_no_puuid_rejects_78_chars(tmp_path):
    """Une chaîne de 78 caractères [A-Za-z0-9_-] dans une colonne texte est refusée."""
    db = _db_with_text(tmp_path / "leak78.db", "a1_" * 26)
    with pytest.raises(SystemExit, match="78 caract"):
        _assert_no_puuid(db)


def test_assert_no_puuid_rejects_uuid(tmp_path):
    """Un puuid au format UUID (36 caractères, casse quelconque) est refusé."""
    db = _db_with_text(tmp_path / "leak_uuid.db", PUUID.upper())
    with pytest.raises(SystemExit, match="UUID"):
        _assert_no_puuid(db)


def test_assert_no_puuid_rejects_78_chars_in_zlib_blob(tmp_path):
    """Un blob zlib qui contient un identifiant de 78 caractères est refusé."""
    db = _db_with_text(tmp_path / "leak_blob.db", zlib.compress(("a1_" * 26).encode()))
    with pytest.raises(SystemExit, match="78 caract"):
        _assert_no_puuid(db)


def test_assert_no_puuid_accepts_clean_database(tmp_path):
    db = _db_with_text(tmp_path / "clean.db", "Malphite")
    _assert_no_puuid(db)
