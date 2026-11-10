"""Migration f3a8c2d61e57 (SPEC-57 tâche 283) : compte des parties et des prédictions, adhérence."""

import json
import sqlite3

import pytest
from alembic import command
from alembic.config import Config

NEW_PREDICTION_COLUMNS = {
    "puuid",
    "recommended_champion_id",
    "picked_champion_id",
    "adherence_gap_pts",
}


@pytest.fixture(autouse=True)
def _no_alembic_logging_reconfig(monkeypatch):
    """Voir tests/test_migration_unique_lane.py : fileConfig() d'alembic/env.py
    désactiverait les loggers déjà créés dans le processus pytest."""
    monkeypatch.setattr("logging.config.fileConfig", lambda *a, **k: None)


def _game(game_id, puuid, participant_id=3, created="2026-11-07 10:00:00"):
    identities = [{"participantId": 1, "player": {"puuid": "someone-else"}}]
    if puuid is not None:
        identities.append({"participantId": participant_id, "player": {"puuid": puuid}})
    raw = {"participantIdentities": identities}
    return (game_id, 420, created, participant_id, json.dumps(raw), "2026-11-07")


def _migrate(tmp_path, games, prediction_game_ids):
    """Base à la révision b52d1e7c9a40 avec `games` et une prédiction par game_id de
    `prediction_game_ids` (None : orpheline), puis montée à f3a8c2d61e57."""
    db_path = tmp_path / "mig.db"
    sqlite3.connect(str(db_path)).close()
    cfg = Config("alembic.ini")
    cfg.set_main_option("sqlalchemy.url", f"sqlite:///{db_path}")
    command.stamp(cfg, "13cbeb46785a")
    command.upgrade(cfg, "5c19a7e2d4b1")  # crée game_records et rank_snapshots
    command.stamp(cfg, "b52d1e7c9a40")
    conn = sqlite3.connect(str(db_path))
    # predictions telle qu'à b52d1e7c9a40 (créée avant 13cbeb46785a, absente de ce chemin)
    conn.execute("""
        CREATE TABLE predictions (
            id INTEGER PRIMARY KEY AUTOINCREMENT, created_utc TEXT NOT NULL,
            ally_champions TEXT NOT NULL, enemy_champions TEXT NOT NULL, ally_lanes TEXT,
            predicted_probability REAL NOT NULL, model_version TEXT NOT NULL, outcome INTEGER,
            game_id INTEGER, strategy TEXT)
        """)
    conn.execute(
        "CREATE UNIQUE INDEX idx_predictions_game_id ON predictions(game_id) "
        "WHERE game_id IS NOT NULL"
    )
    conn.executemany(
        "INSERT INTO game_records (game_id, queue_id, game_creation_utc, player_participant_id, "
        "raw_game, captured_utc) VALUES (?, ?, ?, ?, ?, ?)",
        games,
    )
    conn.executemany(
        "INSERT INTO predictions (created_utc, ally_champions, enemy_champions, "
        "predicted_probability, model_version, game_id) VALUES ('2026-11-07', '1', '2', 0.5, 'v', ?)",
        [(game_id,) for game_id in prediction_game_ids],
    )
    conn.commit()
    conn.close()
    command.upgrade(cfg, "f3a8c2d61e57")
    return cfg, db_path


def _column(db_path, table, column="puuid"):
    conn = sqlite3.connect(str(db_path))
    order = "game_id" if table == "game_records" else "id"
    rows = [row[0] for row in conn.execute(f"SELECT {column} FROM {table} ORDER BY {order}")]
    conn.close()
    return rows


def _schema(db_path):
    conn = sqlite3.connect(str(db_path))
    columns = {
        table: {row[1] for row in conn.execute(f"PRAGMA table_info({table})")}
        for table in ("game_records", "predictions")
    }
    indexes = {row[0] for row in conn.execute("SELECT name FROM sqlite_master WHERE type='index'")}
    conn.close()
    return columns, indexes


def test_upgrade_then_downgrade_keeps_the_partial_unique_index(tmp_path):
    cfg, db_path = _migrate(tmp_path, [], [])
    columns, indexes = _schema(db_path)
    assert "puuid" in columns["game_records"]
    assert NEW_PREDICTION_COLUMNS <= columns["predictions"]
    assert {"idx_game_records_puuid", "idx_predictions_puuid", "idx_predictions_game_id"} <= indexes

    command.downgrade(cfg, "b52d1e7c9a40")
    columns, indexes = _schema(db_path)
    assert "puuid" not in columns["game_records"]
    assert not NEW_PREDICTION_COLUMNS & columns["predictions"]
    assert "idx_game_records_puuid" not in indexes and "idx_predictions_puuid" not in indexes
    assert "idx_predictions_game_id" in indexes


def test_game_takes_the_puuid_of_its_participant(tmp_path):
    _, db_path = _migrate(tmp_path, [_game(1, "main"), _game(2, "smurf", participant_id=7)], [])
    assert _column(db_path, "game_records") == ["main", "smurf"]


def test_game_without_its_participant_stays_null(tmp_path):
    _, db_path = _migrate(tmp_path, [_game(1, None), _game(2, "main")], [])
    assert _column(db_path, "game_records") == [None, "main"]


def test_linked_prediction_takes_the_account_of_its_game_and_orphans_the_main(tmp_path):
    games = [_game(1, "main"), _game(2, "main"), _game(3, "smurf")]
    _, db_path = _migrate(tmp_path, games, [3, None, 99, 1])
    # 3 -> smurf ; NULL et inconnue (99) -> principal, le plus fréquent ; 1 -> main
    assert _column(db_path, "predictions") == ["smurf", "main", "main", "main"]
    for column in ("recommended_champion_id", "picked_champion_id", "adherence_gap_pts"):
        assert _column(db_path, "predictions", column) == [None] * 4


def test_without_any_attributed_game_predictions_stay_null(tmp_path):
    _, db_path = _migrate(tmp_path, [], [None, 5])
    assert _column(db_path, "predictions") == [None, None]


def test_upgrade_prints_the_counts(tmp_path, capsys):
    _migrate(tmp_path, [_game(1, "main"), _game(2, None)], [1, None])
    assert (
        "[DATA] game_records : 1 rattachées, 1 sans compte ; predictions : 1 par partie, "
        "1 au principal" in capsys.readouterr().out
    )
