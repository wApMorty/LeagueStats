"""Crée la table `game_plans` dans une base de test, avec le DDL de la migration (une seule source)."""

import importlib.util
import sqlite3
from pathlib import Path

_MIGRATION = Path(__file__).parent.parent / "alembic" / "versions" / "c4e9a1f7b2d3_game_plans.py"


def _ddl() -> str:
    spec = importlib.util.spec_from_file_location("migration_game_plans", _MIGRATION)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.CREATE_GAME_PLANS


def make_plans_table(conn: sqlite3.Connection) -> None:
    """Crée `game_plans` telle que la migration c4e9a1f7b2d3 la crée."""
    conn.execute(_ddl())
    conn.commit()
