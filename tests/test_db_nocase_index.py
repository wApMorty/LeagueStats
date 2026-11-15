"""Tests de l'index insensible à la casse sur champions.name (SPEC-06 C4).

`get_matchup_delta2` filtre sur `c1.name = ? COLLATE NOCASE` : sans index
NOCASE, SQLite ne peut pas utiliser `idx_champions_name` et attaque la
requête par la table `matchups` (6,68 ms/appel sur la base de production,
contre 0,11 ms avec l'index).
"""

import sqlite3

import pytest

from src.db import Database

MATCHUP_QUERY = """
    SELECT m.delta2, m.games
    FROM matchups m
    JOIN champions c1 ON m.champion = c1.id
    JOIN champions c2 ON m.enemy = c2.id
    WHERE c1.name = ? COLLATE NOCASE
    AND c2.name = ? COLLATE NOCASE
    AND m.pickrate >= 0.5
    AND m.games >= 200
"""


@pytest.fixture
def db_with_matchup(tmp_path):
    """Base minimale : Jinx vs Caitlyn, avec les index applicatifs créés."""
    db_path = tmp_path / "test_nocase.db"
    conn = sqlite3.connect(str(db_path))
    conn.execute("CREATE TABLE champions (id INTEGER PRIMARY KEY, name TEXT UNIQUE NOT NULL)")
    conn.execute("""
        CREATE TABLE matchups (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            champion INTEGER NOT NULL,
            enemy INTEGER NOT NULL,
            winrate REAL NOT NULL,
            delta1 REAL NOT NULL,
            delta2 REAL NOT NULL,
            pickrate REAL NOT NULL,
            games INTEGER NOT NULL
        )
        """)
    conn.execute("INSERT INTO champions (id, name) VALUES (1, 'Jinx'), (2, 'Caitlyn')")
    conn.execute(
        "INSERT INTO matchups (champion, enemy, winrate, delta1, delta2, pickrate, games) "
        "VALUES (1, 2, 52.0, 100.0, 150.0, 5.0, 1000)"
    )
    conn.commit()
    conn.close()

    db = Database(str(db_path))
    db.connect()
    db.create_database_indexes()
    yield db
    db.close()


def test_nocase_index_is_created(db_with_matchup):
    """L'index NOCASE est créé sur les bases existantes au premier connect."""
    indexes = {
        row[0]
        for row in db_with_matchup.connection.execute(
            "SELECT name FROM sqlite_master WHERE type='index' AND tbl_name='champions'"
        )
    }

    assert "idx_champions_name_nocase" in indexes


def test_matchup_query_uses_the_nocase_index(db_with_matchup):
    """Le plan de requête part de champions par index, plus de la table matchups."""
    plan = " | ".join(
        row[3]
        for row in db_with_matchup.connection.execute(
            "EXPLAIN QUERY PLAN " + MATCHUP_QUERY, ("Jinx", "Caitlyn")
        )
    )

    assert "idx_champions_name_nocase" in plan
    assert "SCAN matchups" not in plan


@pytest.mark.parametrize("name", ["Jinx", "jinx", "JINX", "jInX"])
def test_lookup_stays_case_insensitive(db_with_matchup, name):
    """L'insensibilité à la casse est conservée après ajout de l'index."""
    assert db_with_matchup.get_matchup_delta2(name, "caitlyn") == pytest.approx(150.0)


def test_migration_is_chained_on_head():
    """La migration ab14babf365b reste chaînée depuis b7e41c9a3f02.

    Elle n'est plus la tête : SPEC-03 B8 a empilé ea9a2b4722f1 par-dessus
    (contrainte d'unicité par lane, 2026-09-01), puis SPEC-04 B4 a empilé
    9ed81a3f7fc2 (table champion_lanes, 2026-09-01), puis SPEC-05 B7 a empilé
    2551bbcc9eb8 (table predictions, 2026-09-01), puis 3e87f22f2ec1 (colonne
    lane sur champion_scores, 2026-09-04), puis SPEC-08 a empilé 13cbeb46785a
    (colonne game_id sur predictions, 2026-09-05), puis SPEC-19 a empilé
    5c19a7e2d4b1 (game_records et rank_snapshots, 2026-09-29), puis
    a4d2e9c7b813 (tables d'analyse du coach de gameplay, 2026-09-29), puis
    SPEC-20 a empilé c8f3a1d95e26 (table game_impact, 2026-10-02), puis
    SPEC-29 a empilé e5b7d2a14c93 (colonne reference sur coaching_goals, 2026-10-11),
    puis SPEC-46 a empilé a3f6c1d8b7e2 (colonne strategy sur predictions, 2026-10-30), puis
    SPEC-52 a empilé b52d1e7c9a40 (colonne puuid sur rank_snapshots, 2026-11-07), puis
    SPEC-57 a empilé f3a8c2d61e57 (compte et adhérence, 2026-11-10), puis
    SPEC-58 a empilé c4e9a1f7b2d3 (table game_plans, 2026-11-15) --
    recalculé : nouvelle tête de la chaîne.
    """
    from alembic.config import Config
    from alembic.script import ScriptDirectory

    script = ScriptDirectory.from_config(Config("alembic.ini"))

    assert script.get_revision("ab14babf365b").down_revision == "b7e41c9a3f02"
    assert script.get_revision("ea9a2b4722f1").down_revision == "ab14babf365b"
    assert script.get_revision("9ed81a3f7fc2").down_revision == "ea9a2b4722f1"
    assert script.get_revision("2551bbcc9eb8").down_revision == "9ed81a3f7fc2"
    assert script.get_revision("3e87f22f2ec1").down_revision == "2551bbcc9eb8"
    assert script.get_revision("13cbeb46785a").down_revision == "3e87f22f2ec1"
    assert script.get_revision("5c19a7e2d4b1").down_revision == "13cbeb46785a"
    assert script.get_revision("a4d2e9c7b813").down_revision == "5c19a7e2d4b1"
    heads = list(script.get_heads())
    assert len(heads) == 1
    assert script.get_revision("c8f3a1d95e26").down_revision == "a4d2e9c7b813"
    assert script.get_revision("e5b7d2a14c93").down_revision == "c8f3a1d95e26"
    assert script.get_revision("a3f6c1d8b7e2").down_revision == "e5b7d2a14c93"
    assert script.get_revision("b52d1e7c9a40").down_revision == "a3f6c1d8b7e2"
    assert script.get_revision("f3a8c2d61e57").down_revision == "b52d1e7c9a40"
    assert script.get_revision("c4e9a1f7b2d3").down_revision == "f3a8c2d61e57"
    assert heads[0] == "c4e9a1f7b2d3"
