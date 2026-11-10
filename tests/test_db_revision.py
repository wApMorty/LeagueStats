"""Révision Alembic attendue par le code (SPEC-57 §4.4) : `EXPECTED_DB_REVISION` égale la tête."""

import sqlite3
from types import SimpleNamespace

from alembic.config import Config
from alembic.script import ScriptDirectory

from src.repositories.meta import EXPECTED_DB_REVISION, db_revision, revision_alert


def _handle(connection: sqlite3.Connection) -> SimpleNamespace:
    return SimpleNamespace(connection=connection)


def test_expected_db_revision_egale_la_tete_alembic():
    script = ScriptDirectory.from_config(Config("alembic.ini"))
    assert list(script.get_heads()) == [EXPECTED_DB_REVISION]


def test_db_revision_sans_table_alembic_vaut_none():
    connection = sqlite3.connect(":memory:")
    assert db_revision(_handle(connection)) is None


def test_db_revision_lit_la_revision_stampee():
    connection = sqlite3.connect(":memory:")
    connection.execute("CREATE TABLE alembic_version (version_num TEXT NOT NULL)")
    connection.execute("INSERT INTO alembic_version VALUES ('b52d1e7c9a40')")
    assert db_revision(_handle(connection)) == "b52d1e7c9a40"


def test_revision_alert_none_si_a_jour_et_texte_sinon():
    assert revision_alert(EXPECTED_DB_REVISION) is None
    assert revision_alert(None) is None  # base sans table alembic_version : rien à comparer
    alert = revision_alert("b52d1e7c9a40")
    assert alert.startswith("[ALERTE] Base en retard sur le code")
    assert "révision b52d1e7c9a40" in alert and f"attendue {EXPECTED_DB_REVISION}" in alert
    assert alert.endswith("python -m alembic upgrade head")
