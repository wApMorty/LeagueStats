"""SPEC-57 tâche 285 : les lectures du coaching ne rendent que le compte du dépôt."""

import sqlite3
from types import SimpleNamespace

import pytest

from src.analysis.calibration import fetch_labeled_predictions
from src.analysis.mastery import MasteryTerm
from src.coaching import ranked
from src.repositories.coaching import CoachingRepository

MAIN, SMURF = "main", "smurf"


def _game(db, game_id: int, puuid: str, minute: int, role: str = "top") -> None:
    """Une partie analysée du compte `puuid` : métrique du joueur et d'un adversaire, impact, verdict."""
    cursor = db.connection.cursor()
    cursor.execute(
        "INSERT INTO game_records (game_id, queue_id, game_creation_utc, player_participant_id, "
        "raw_game, captured_utc, puuid) VALUES (?, 420, ?, 1, '{}', ?, ?)",
        (game_id, f"2026-11-10 10:{minute:02d}:00", f"2026-11-10 11:{minute:02d}:00", puuid),
    )
    cursor.executemany(
        "INSERT INTO game_metrics (game_id, participant_id, metric, is_player, role, champion_id, "
        "value) VALUES (?, ?, 'cs_14', ?, ?, 2, ?)",
        [(game_id, 1, 1, role, 100.0), (game_id, 6, 0, role, float(game_id))],
    )
    cursor.execute("INSERT INTO game_impact VALUES (?, 1, 0, 'kill', 0.1, 'v')", (game_id,))
    cursor.execute("INSERT INTO goal_verdicts VALUES (1, ?, 1.0, 1)", (game_id,))
    db.connection.commit()


@pytest.fixture
def two_accounts(db):
    _game(db, 1, MAIN, 1)
    _game(db, 2, SMURF, 2, role="jungle")
    _game(db, 3, MAIN, 3)
    return db


def _ids(rows, key="game_id"):
    return sorted({row[key] for row in rows})


def test_chaque_lecture_ne_rend_que_le_compte_du_depot(two_accounts):
    main = CoachingRepository(two_accounts, account=MAIN)
    assert _ids(main.player_history()) == [1, 3]
    assert main.player_roles() == {"top": 2}
    assert len(main.player_champion_impacts((420,))) == 2
    assert _ids(main.player_impact(10)) == [1, 3]
    assert _ids(main.recent_games(10)) == [1, 3]
    assert main.latest_game_id() == 3
    assert main.captured_game_ids() == {1, 3}
    assert main.capture_stats()[0] == 2
    assert main.verdicts(1, 10) == [True, True]

    smurf = CoachingRepository(two_accounts, account=SMURF)
    assert smurf.player_roles() == {"jungle": 1}
    assert smurf.latest_game_id() == 2


def test_sans_compte_le_depot_lit_tout(two_accounts):
    repo = CoachingRepository(two_accounts)
    assert _ids(repo.player_history()) == [1, 2, 3]
    assert repo.captured_game_ids() == {1, 2, 3}
    assert len(repo.verdicts(1, 10)) == 3


def test_la_norme_d_une_partie_ne_lit_que_les_lobbys_de_son_compte(two_accounts):
    repo = CoachingRepository(two_accounts)
    before = "2026-11-10 10:59:00"
    assert sorted(repo.norm_values("top", "cs_14", before, 50, MAIN)) == [1.0, 3.0]
    assert repo.norm_values("top", "cs_14", before, 50, SMURF) == []  # son lobby est jungle
    assert sorted(repo.norm_values("top", "cs_14", before, 50)) == [1.0, 3.0]
    assert repo.norm_values("jungle", "cs_14", before, 50, SMURF) == [2.0]


def test_les_parties_a_analyser_portent_leur_compte(two_accounts):
    two_accounts.connection.execute("DELETE FROM game_metrics")
    rows = CoachingRepository(two_accounts).unanalyzed_games()
    assert [(r["game_id"], r["puuid"]) for r in rows] == [(1, MAIN), (2, SMURF), (3, MAIN)]


def test_dernier_compte_vu_partie_puis_photo_de_rang(db):
    repo = CoachingRepository(db)
    assert repo.last_account() is None
    db.connection.execute(
        "INSERT INTO rank_snapshots (captured_utc, queue, tier, lp, puuid) "
        "VALUES ('2026-11-10', 'RANKED_SOLO_5x5', 'GOLD', 1, 'photo')"
    )
    assert repo.last_account() == "photo"
    _game(db, 1, SMURF, 5)
    _game(db, 2, MAIN, 1)
    assert repo.last_account() == SMURF  # la partie la plus récente, pas la dernière insérée


def test_la_maitrise_d_un_compte_neuf_part_vide(two_accounts):
    two_accounts.connection.execute(
        "INSERT INTO champions (id, name, role) VALUES (2, 'Olaf', 'top')"
    )
    assert MasteryTerm.read(two_accounts, account=MAIN).games("Olaf") == 2
    assert MasteryTerm.read(two_accounts, account="nouveau").games("Olaf") == 0
    assert MasteryTerm.read(two_accounts).games("Olaf") == 3


def test_calibration_et_versions_par_compte(db):
    for probability, puuid in ((0.6, MAIN), (0.4, MAIN), (0.7, SMURF)):
        prediction_id = db.insert_prediction([1], [2], None, probability, "v1", puuid=puuid)
        db.update_prediction_outcome(prediction_id, 1)
    assert sorted(p for p, _ in fetch_labeled_predictions(db, "v1", MAIN)) == [0.4, 0.6]
    assert len(fetch_labeled_predictions(db, "v1")) == 3
    assert len(fetch_labeled_predictions(db, None, SMURF)) == 1
    assert CoachingRepository(db, account=SMURF).labelled_versions() == [("v1", 1)]


def test_compte_joue_connecte_puis_dernier_vu_sans_jamais_lever(two_accounts):
    lcu = SimpleNamespace(_make_request=lambda uri: {"puuid": "connecte"})
    assert ranked.played_account(lcu, two_accounts) == "connecte"
    silent = SimpleNamespace(_make_request=lambda uri: None)
    assert ranked.played_account(silent, two_accounts) == MAIN

    def broken(uri):
        raise RuntimeError("LCU fermé")

    closed_db = SimpleNamespace(connection=sqlite3.connect(":memory:"))
    assert ranked.played_account(SimpleNamespace(_make_request=broken), closed_db) is None


def test_depot_du_compte_joue(two_accounts):
    assert CoachingRepository.played(two_accounts, "connecte").account == "connecte"
    assert CoachingRepository.played(two_accounts).account == MAIN  # partie 3, la plus récente
