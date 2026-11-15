"""SPEC-58 tâche 291 : migration `game_plans` et dépôt des plans de jeu."""

import sqlite3

import pytest
from alembic import command
from alembic.config import Config

from src.repositories.game_plans import (
    GamePlan,
    champion_id,
    delete_plan,
    get_plan,
    list_plans,
    resolve,
    save_plan,
)
from tests.support_game_plans import make_plans_table

OLAF, SION, CAMILLE = 2, 14, 164


@pytest.fixture(autouse=True)
def _no_alembic_logging_reconfig(monkeypatch):
    """Voir tests/test_migration_unique_lane.py : fileConfig() d'alembic/env.py
    désactiverait les loggers déjà créés dans le processus pytest."""
    monkeypatch.setattr("logging.config.fileConfig", lambda *a, **k: None)


@pytest.fixture
def conn():
    connection = sqlite3.connect(":memory:")
    make_plans_table(connection)
    connection.execute("CREATE TABLE champions (id INTEGER PRIMARY KEY, key TEXT, name TEXT)")
    connection.executemany(
        "INSERT INTO champions VALUES (?, ?, ?)",
        [(OLAF, "Olaf", "Olaf"), (31, "Chogath", "Chogath"), (62, "MonkeyKing", "MonkeyKing")],
    )
    yield connection
    connection.close()


def _tables(db_path):
    connection = sqlite3.connect(str(db_path))
    names = {row[0] for row in connection.execute("SELECT name FROM sqlite_master")}
    columns = {row[1] for row in connection.execute("PRAGMA table_info(game_plans)")}
    connection.close()
    return names, columns


def test_migration_cree_puis_retire_la_table(tmp_path):
    db_path = tmp_path / "mig.db"
    sqlite3.connect(str(db_path)).close()
    cfg = Config("alembic.ini")
    cfg.set_main_option("sqlalchemy.url", f"sqlite:///{db_path}")
    command.stamp(cfg, "f3a8c2d61e57")
    command.upgrade(cfg, "head")
    names, columns = _tables(db_path)
    assert "game_plans" in names
    assert {
        "champion",
        "role",
        "opponent",
        "prio_1",
        "wave_plan",
        "mid_game",
        "updated_utc",
    } <= columns

    command.downgrade(cfg, "f3a8c2d61e57")
    names, _ = _tables(db_path)
    assert "game_plans" not in names


def test_save_puis_get_relit_la_fiche(conn):
    save_plan(conn, GamePlan(OLAF, "top", SION, prio_1="moi", wave_plan="crash_3", threats="  "))
    plan = get_plan(conn, OLAF, "top", SION)
    assert plan.prio_1 == "moi" and plan.wave_plan == "crash_3"
    assert plan.threats is None  # chaîne vide -> NULL


def test_save_deux_fois_remplace_sans_doublon(conn):
    save_plan(conn, GamePlan(OLAF, "top", mid_game="split"))
    save_plan(conn, GamePlan(OLAF, "top", mid_game="groupe"))
    assert conn.execute("SELECT COUNT(*) FROM game_plans").fetchone()[0] == 1
    assert get_plan(conn, OLAF, "top").mid_game == "groupe"


@pytest.mark.parametrize(
    "plan",
    [
        GamePlan(OLAF, "top", prio_2="souvent"),
        GamePlan(OLAF, "top", wave_plan="crash_4"),
        GamePlan(OLAF, "mid"),
    ],
)
def test_valeur_hors_liste_leve_value_error(conn, plan):
    with pytest.raises(ValueError):
        save_plan(conn, plan)
    assert conn.execute("SELECT COUNT(*) FROM game_plans").fetchone()[0] == 0


def test_resolve_complete_le_matchup_par_la_fiche_champion(conn):
    save_plan(conn, GamePlan(OLAF, "top", identity="juggernaut", mid_game="split", prio_1="egal"))
    save_plan(conn, GamePlan(OLAF, "top", SION, prio_1="moi", identity="ignorée"))
    plan = resolve(conn, OLAF, "top", SION)
    assert plan.prio_1 == "moi"  # la fiche matchup prime
    assert plan.mid_game == "split" and "mid_game" in plan.inherited
    assert plan.identity == "juggernaut" and "identity" in plan.inherited
    assert "prio_1" not in plan.inherited


def test_resolve_sans_adversaire_ou_sans_fiche_matchup_rend_la_fiche_champion(conn):
    save_plan(conn, GamePlan(OLAF, "top", mid_game="split"))
    assert resolve(conn, OLAF, "top", None).mid_game == "split"
    assert resolve(conn, OLAF, "top", CAMILLE).mid_game == "split"
    assert resolve(conn, OLAF, "top", CAMILLE).inherited == frozenset()


def test_resolve_matchup_seul_et_rien_du_tout(conn):
    assert resolve(conn, OLAF, "top", SION) is None
    save_plan(conn, GamePlan(OLAF, "top", SION, threats="Q de Sion"))
    plan = resolve(conn, OLAF, "top", SION)
    assert plan.threats == "Q de Sion" and plan.inherited == frozenset()
    assert resolve(conn, OLAF, "jungle", SION) is None


def test_list_et_delete(conn):
    save_plan(conn, GamePlan(OLAF, "top"))
    save_plan(conn, GamePlan(OLAF, "top", SION, prio_1="lui"))
    save_plan(conn, GamePlan(CAMILLE, "top"))
    assert [(p.champion, p.opponent) for p in list_plans(conn, "top", [OLAF])] == [
        (OLAF, 0),
        (OLAF, SION),
    ]
    delete_plan(conn, OLAF, "top", SION)
    assert get_plan(conn, OLAF, "top", SION) is None


def test_champion_id_par_nom_ou_cle_sans_casse(conn):
    assert champion_id(conn, "chogath") == 31
    assert champion_id(conn, "MonkeyKing") == 62
    assert champion_id(conn, "Inconnu") is None
    assert champion_id(conn, None) is None
