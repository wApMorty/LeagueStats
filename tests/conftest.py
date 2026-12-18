"""Pytest configuration and shared fixtures for LeagueStats Coach tests."""

from pathlib import Path

import pytest
import sqlite3

from src import pipeline as pipeline_module
from src.config import config
from src.config_constants import draft_config
from src.db import Database
from src.analysis.scoring import ChampionScorer
from src.models import Matchup

PROJECT_ROOT = Path(__file__).resolve().parent.parent


def _snapshot_production_files() -> dict:
    """mtime of every file the suite must never write to (SPEC-07 E6)."""
    paths = [PROJECT_ROOT / "data" / "db.db"]
    logs_dir = PROJECT_ROOT / "logs"
    if logs_dir.exists():
        paths += sorted(logs_dir.glob("*.log"))
    return {p: p.stat().st_mtime_ns for p in paths if p.exists()}


@pytest.fixture(scope="session", autouse=True)
def _guard_production_untouched():
    """Fail the run if any test wrote to the real db or log files.

    Belt-and-suspenders: ``_isolate_logs`` and ``_isolate_database_path``
    below should already prevent this, but this catches anything that
    bypasses them (e.g. a future call site that forgets to inject a path).
    """
    before = _snapshot_production_files()
    yield
    after = _snapshot_production_files()
    assert before == after, (
        "La suite de tests a touché data/db.db ou logs/*.log — voir SPEC-07 E6.\n"
        f"Avant: {before}\nAprès: {after}"
    )


@pytest.fixture(autouse=True)
def _isolate_logs(monkeypatch, tmp_path):
    """Redirect src.pipeline's log directory and update lock so no test writes
    to logs/update_all.log or data/update.lock (SPEC-37 §2)."""
    monkeypatch.setattr(pipeline_module, "DEFAULT_LOG_DIR", tmp_path / "logs")
    monkeypatch.setattr(pipeline_module, "LOCK_FILE", tmp_path / "update.lock")


@pytest.fixture(autouse=True)
def _no_loadout_import(monkeypatch):
    """SPEC-15 : l'import de build télécharge des pages OneTricks. Coupé par
    défaut pour qu'aucun test de la boucle de draft ne sorte sur le réseau ;
    les tests de l'import le réactivent explicitement."""
    monkeypatch.setattr(draft_config, "AUTO_IMPORT_LOADOUT", False)


@pytest.fixture(autouse=True)
def _no_firefox_binary(monkeypatch):
    """Les tests du Parser remplacent `webdriver.Firefox` par un mock : le binaire n'est jamais lancé.
    Firefox n'est plus installé sur le poste de @pj35, donc le contrôle de son chemin est coupé."""
    monkeypatch.setattr(type(config), "get_firefox_path", classmethod(lambda cls: "firefox.exe"))


@pytest.fixture(autouse=True)
def _isolate_database_path(monkeypatch, tmp_path):
    """Point config.DATABASE_PATH at a non-existent file so PoolManager (and
    anything else reading it) never opens the real data/db.db under pytest."""
    monkeypatch.setattr(config, "DATABASE_PATH", str(tmp_path / "isolated.db"))


@pytest.fixture(autouse=True)
def _isolate_user_data(monkeypatch, tmp_path):
    """Pools et préférences sous tmp_path : la boucle de draft relit `user_prefs.json` et
    `champion_pools.json` à chaque draft (SPEC-44), jamais ceux de @pj35 sous pytest."""
    from src import pool_manager, user_prefs

    monkeypatch.setattr(pool_manager, "get_user_data_path", lambda f: str(tmp_path / f))
    monkeypatch.setattr(user_prefs, "get_user_data_path", lambda f: str(tmp_path / f))


@pytest.fixture(autouse=True)
def _reset_lcu_scan_cache(monkeypatch):
    """Un parcours des processus vide est mémorisé pour tout le processus : un test ne doit pas
    hériter de celui d'un autre."""
    from src import lcu_client

    monkeypatch.setattr(lcu_client, "_process_scan_absent_until", 0.0)


@pytest.fixture
def temp_db(tmp_path):
    """
    Create a temporary test database with minimal schema.

    Args:
        tmp_path: pytest temporary directory fixture

    Returns:
        Path to temporary database file
    """
    db_path = tmp_path / "test_leaguestats.db"

    # Create minimal database schema
    conn = sqlite3.connect(str(db_path))
    cursor = conn.cursor()

    # Champions table
    cursor.execute("""
        CREATE TABLE IF NOT EXISTS champions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT UNIQUE NOT NULL,
            role TEXT
        )
    """)

    # Matchups table - using production schema column names
    cursor.execute("""
        CREATE TABLE IF NOT EXISTS matchups (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            champion INTEGER NOT NULL,
            enemy INTEGER NOT NULL,
            winrate REAL NOT NULL,
            delta1 REAL NOT NULL,
            delta2 REAL NOT NULL,
            pickrate REAL NOT NULL,
            games INTEGER NOT NULL,
            patch TEXT,
            lane TEXT,
            FOREIGN KEY (champion) REFERENCES champions(id),
            FOREIGN KEY (enemy) REFERENCES champions(id)
        )
    """)

    # db_meta table (data freshness monitoring — migration b7e41c9a3f02)
    cursor.execute("""
        CREATE TABLE IF NOT EXISTS db_meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL,
            updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
        )
    """)

    # Pool ban recommendations table
    cursor.execute("""
        CREATE TABLE IF NOT EXISTS pool_ban_recommendations (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            pool_name TEXT NOT NULL,
            enemy_champion TEXT NOT NULL,
            threat_score REAL NOT NULL,
            best_response_delta2 REAL NOT NULL,
            best_response_champion TEXT NOT NULL,
            matchups_count INTEGER NOT NULL,
            updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(pool_name, enemy_champion)
        )
    """)

    # Predictions table (SPEC-05 B7 — migration 2551bbcc9eb8; game_id added
    # by SPEC-08 — migration 13cbeb46785a; strategy by SPEC-46 — migration a3f6c1d8b7e2;
    # account and adherence by SPEC-57 — migration f3a8c2d61e57)
    cursor.execute("""
        CREATE TABLE IF NOT EXISTS predictions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            created_utc TEXT NOT NULL,
            ally_champions TEXT NOT NULL,
            enemy_champions TEXT NOT NULL,
            ally_lanes TEXT,
            predicted_probability REAL NOT NULL,
            model_version TEXT NOT NULL,
            outcome INTEGER,
            game_id INTEGER,
            strategy TEXT,
            puuid TEXT,
            recommended_champion_id INTEGER,
            picked_champion_id INTEGER,
            adherence_gap_pts REAL
        )
    """)
    cursor.execute(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_predictions_game_id "
        "ON predictions(game_id) WHERE game_id IS NOT NULL"
    )
    # SPEC-57 — migration f3a8c2d61e57 (compte et adhérence)
    cursor.execute("CREATE INDEX IF NOT EXISTS idx_predictions_puuid ON predictions(puuid)")

    # SPEC-19 phase 1 — migration 5c19a7e2d4b1
    cursor.execute("""
        CREATE TABLE IF NOT EXISTS game_records (
            game_id INTEGER PRIMARY KEY,
            queue_id INTEGER NOT NULL,
            game_creation_utc TEXT NOT NULL,
            duration_s INTEGER,
            player_participant_id INTEGER,
            raw_game TEXT NOT NULL,
            raw_timeline TEXT,
            raw_eog TEXT,
            captured_utc TEXT NOT NULL,
            puuid TEXT
        )
    """)
    cursor.execute(
        "CREATE INDEX IF NOT EXISTS idx_game_records_puuid "
        "ON game_records(puuid, game_creation_utc)"
    )
    cursor.execute("""
        CREATE TABLE IF NOT EXISTS rank_snapshots (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            captured_utc TEXT NOT NULL,
            queue TEXT NOT NULL,
            tier TEXT NOT NULL,
            division TEXT,
            lp INTEGER NOT NULL,
            wins INTEGER,
            losses INTEGER,
            lp_delta INTEGER,
            game_id INTEGER,
            puuid TEXT
        )
    """)
    cursor.execute(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_rank_snapshots_game_id "
        "ON rank_snapshots(game_id) WHERE game_id IS NOT NULL"
    )
    # SPEC-52 — migration b52d1e7c9a40
    cursor.execute(
        "CREATE INDEX IF NOT EXISTS idx_rank_snapshots_puuid ON rank_snapshots(puuid, id)"
    )

    # SPEC-19 phases 2 à 4 — migration a4d2e9c7b813
    cursor.execute("""
        CREATE TABLE IF NOT EXISTS game_metrics (
            game_id INTEGER NOT NULL,
            participant_id INTEGER NOT NULL,
            metric TEXT NOT NULL,
            is_player INTEGER NOT NULL DEFAULT 0,
            role TEXT,
            champion_id INTEGER,
            value REAL NOT NULL,
            norm_mean REAL,
            norm_sd REAL,
            norm_n INTEGER,
            z_norm REAL,
            objective_value REAL,
            objective_sd REAL,
            objective_source TEXT,
            z_objective REAL,
            grid_version INTEGER,
            PRIMARY KEY (game_id, participant_id, metric)
        )
    """)
    cursor.execute("""
        CREATE TABLE IF NOT EXISTS game_findings (
            game_id INTEGER NOT NULL,
            metric TEXT NOT NULL,
            polarity TEXT NOT NULL,
            z REAL NOT NULL,
            reference TEXT NOT NULL,
            rank INTEGER NOT NULL,
            PRIMARY KEY (game_id, metric)
        )
    """)
    cursor.execute("""
        CREATE TABLE IF NOT EXISTS coaching_goals (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            metric TEXT NOT NULL,
            role TEXT NOT NULL,
            target REAL NOT NULL,
            origin TEXT NOT NULL,
            status TEXT NOT NULL,
            started_utc TEXT NOT NULL,
            acquired_utc TEXT,
            reference TEXT NOT NULL DEFAULT 'norm'
        )
    """)
    cursor.execute("""
        CREATE TABLE IF NOT EXISTS goal_verdicts (
            goal_id INTEGER NOT NULL,
            game_id INTEGER NOT NULL,
            value REAL NOT NULL,
            held INTEGER NOT NULL,
            PRIMARY KEY (goal_id, game_id)
        )
    """)
    cursor.execute("""
        CREATE TABLE IF NOT EXISTS game_impact (
            game_id INTEGER NOT NULL,
            participant_id INTEGER NOT NULL,
            event_time_ms INTEGER NOT NULL,
            event_type TEXT NOT NULL,
            delta_p REAL NOT NULL,
            model_version TEXT NOT NULL
        )
    """)

    conn.commit()
    conn.close()

    return db_path


@pytest.fixture
def db(temp_db):
    """
    Create and return a connected Database instance with temporary database.

    Args:
        temp_db: Temporary database path fixture

    Returns:
        Connected Database instance
    """
    database = Database(str(temp_db))
    database.connect()
    yield database
    database.close()


@pytest.fixture
def scorer(db):
    """
    Create ChampionScorer instance with test database.

    Args:
        db: Database fixture

    Returns:
        ChampionScorer instance
    """
    return ChampionScorer(db, verbose=False)


@pytest.fixture
def sample_matchups():
    """
    Return sample matchup data for testing.

    Format: Matchup objects (enemy_name, winrate, delta1, delta2, pickrate, games)
    """
    return [
        Matchup("Darius", 48.5, -150, -200, 8.5, 1500),
        Matchup("Garen", 52.0, 100, 150, 12.3, 2000),
        Matchup("Teemo", 45.0, -300, -400, 5.2, 800),
        Matchup("Malphite", 55.5, 250, 300, 10.1, 1800),
        Matchup("Sett", 50.0, 0, 50, 7.8, 1200),
    ]


@pytest.fixture
def sample_champions(db):
    """
    Insert sample champions into test database.

    Args:
        db: Database fixture

    Returns:
        List of inserted champion names
    """
    champions = ["Aatrox", "Darius", "Garen", "Teemo", "Malphite", "Sett"]

    cursor = db.connection.cursor()
    for champ in champions:
        cursor.execute("INSERT OR IGNORE INTO champions (name, role) VALUES (?, ?)", (champ, "top"))
    db.connection.commit()

    return champions


@pytest.fixture
def insert_matchup(db):
    """
    Helper function to insert matchup data using champion names.

    Args:
        db: Database fixture

    Returns:
        Function that accepts (champion, enemy, winrate, delta1, delta2, pickrate, games)
    """

    def _insert(champion, enemy, winrate, delta1, delta2, pickrate, games, lane=None):
        """Insert matchup using champion names, creating champions if needed."""
        cursor = db.connection.cursor()

        # Ensure both champions exist in champions table
        for champ_name in [champion, enemy]:
            cursor.execute("INSERT OR IGNORE INTO champions (name) VALUES (?)", (champ_name,))

        # Get champion IDs
        cursor.execute("SELECT id FROM champions WHERE name = ?", (champion,))
        champion_id = cursor.fetchone()[0]

        cursor.execute("SELECT id FROM champions WHERE name = ?", (enemy,))
        enemy_id = cursor.fetchone()[0]

        # Insert matchup - using production schema column names (champion, enemy)
        cursor.execute(
            """
            INSERT INTO matchups (champion, enemy, winrate, delta1, delta2, pickrate, games, lane)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?)
        """,
            (champion_id, enemy_id, winrate, delta1, delta2, pickrate, games, lane),
        )

        db.connection.commit()

    return _insert


@pytest.fixture
def insert_duel(insert_matchup):
    """``insert_matchup`` dans les deux sens (SPEC-18 §4).

    Les adversaires d'une lane sont les champions qui y ont leurs propres
    lignes : un ennemi présent seulement côté ``enemy`` n'y joue pas (LoLalytics
    range les 5 adversaires de la partie dans les matchups d'un champion).
    """

    def _insert(champion, enemy, winrate, delta1, delta2, pickrate, games, lane=None):
        insert_matchup(champion, enemy, winrate, delta1, delta2, pickrate, games, lane=lane)
        insert_matchup(enemy, champion, 100.0 - winrate, -delta1, -delta2, pickrate, games, lane)

    return _insert
