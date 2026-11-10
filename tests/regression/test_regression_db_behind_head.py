"""Regression test — une base en retard sur la révision Alembic du code démarrait sans un mot.

Symptôme (2026-11-10) : une base migrée jusqu'à b52d1e7c9a40 (avant SPEC-57, sans les colonnes
puuid de game_records et predictions) lançait le Live Coach et le client sans avertissement ; le
premier écrit (une prédiction) échouait ensuite en silence, ou l'accueil tombait sur l'état vide.

Cause racine : aucun contrôle de la révision de `alembic_version` au démarrage. Le code attend
f3a8c2d61e57 et personne ne le disait à l'utilisateur.

Correctif : `check_database()` lit la révision en `mode=ro` (`meta.db_revision`) et imprime
`[ALERTE] Base en retard sur le code ... : python -m alembic upgrade head` quand elle diffère de
`EXPECTED_DB_REVISION`. Il ne bloque jamais : sa valeur de retour reste celle d'avant.

Prévention : `tests/test_db_revision.py` impose que `EXPECTED_DB_REVISION` égale la tête Alembic,
donc chaque nouvelle migration doit mettre la constante à jour, et ce test-ci vérifie l'alerte.
"""

import sqlite3

from src.config import config
from src.ui.checks import check_database


def _stamp(path, revision: str) -> None:
    """Crée une base dont la révision Alembic est `revision` (table alembic_version seule)."""
    with sqlite3.connect(path) as connection:
        connection.execute(
            "CREATE TABLE alembic_version (version_num VARCHAR(32) NOT NULL PRIMARY KEY)"
        )
        connection.execute("INSERT INTO alembic_version (version_num) VALUES (?)", (revision,))


def test_check_database_alerte_sur_base_en_retard(tmp_path, monkeypatch, capsys):
    path = tmp_path / "en_retard.db"
    _stamp(path, "b52d1e7c9a40")
    monkeypatch.setattr(config, "DATABASE_PATH", str(path))

    assert check_database() is True  # jamais bloquant

    out = capsys.readouterr().out
    assert "[ALERTE] Base en retard sur le code" in out
    assert "révision b52d1e7c9a40" in out
    assert "python -m alembic upgrade head" in out


def test_check_database_silencieux_sur_base_a_jour(tmp_path, monkeypatch, capsys):
    from src.repositories.meta import EXPECTED_DB_REVISION

    path = tmp_path / "a_jour.db"
    _stamp(path, EXPECTED_DB_REVISION)
    monkeypatch.setattr(config, "DATABASE_PATH", str(path))

    assert check_database() is True
    assert "[ALERTE]" not in capsys.readouterr().out


def test_l_alerte_survit_au_clear_du_live_coach(tmp_path, monkeypatch, capsys):
    """Le menu imprime l'alerte puis `run_draft_coach` efface la console : elle est réimprimée après."""
    from unittest.mock import patch

    from src.ui import draft_coach_ui

    path = tmp_path / "en_retard.db"
    _stamp(path, "b52d1e7c9a40")
    monkeypatch.setattr(config, "DATABASE_PATH", str(path))
    with (
        patch.object(draft_coach_ui, "clear_console", lambda: print("<CLEAR>")),
        patch.object(draft_coach_ui, "DraftMonitor", side_effect=KeyboardInterrupt),
    ):
        draft_coach_ui.run_draft_coach()

    after_clear = capsys.readouterr().out.split("<CLEAR>")[-1]
    assert "[ALERTE] Base en retard sur le code" in after_clear
