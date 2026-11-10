"""Régression — la maîtrise personnelle mélangeait les parties de tous les comptes (SPEC-57 §1).

Symptôme : la maîtrise d'Olaf lue pour le compte principal comptait aussi les parties du smurf
(impact calculé sur 229 parties du principal, 34 d'un deuxième compte et 25 du smurf).
Cause racine : `CoachingRepository.player_champion_impacts` lisait tout `game_records`, qui ne
portait pas le compte ; `MasteryTerm.read` n'avait aucun moyen de le restreindre.
Correctif : `game_records.puuid` (migration f3a8c2d61e57), `CoachingRepository(db, account=…)`
filtre `(? IS NULL OR g.puuid = ?)`, `MasteryTerm.read(db, account=…)`.
Prévention : ce test, deux comptes en base, la maîtrise du principal ignore le smurf.
"""

import pytest

from src.analysis.mastery import MasteryTerm, masteries
from src.config_constants import analysis_config

OLAF = "Olaf"


def _capture(db, game_id: int, puuid: str, delta_p: float) -> None:
    """Une partie d'Olaf (participant 1) du compte `puuid`, avec son impact ΔP."""
    cursor = db.connection.cursor()
    cursor.execute("INSERT OR IGNORE INTO champions (name, role) VALUES (?, 'top')", (OLAF,))
    champion_id = cursor.execute("SELECT id FROM champions WHERE name = ?", (OLAF,)).fetchone()[0]
    cursor.execute(
        "INSERT INTO game_records (game_id, queue_id, game_creation_utc, player_participant_id, "
        "raw_game, captured_utc, puuid) VALUES (?, 420, ?, 1, '{}', '2026-11-10', ?)",
        (game_id, f"2026-11-10 10:{game_id:02d}:00", puuid),
    )
    cursor.execute(
        "INSERT INTO game_metrics (game_id, participant_id, metric, is_player, champion_id, value) "
        "VALUES (?, 1, 'cs_14', 1, ?, 0)",
        (game_id, champion_id),
    )
    cursor.execute("INSERT INTO game_impact VALUES (?, 1, 0, 'kill', ?, 'v')", (game_id, delta_p))
    db.connection.commit()


def test_la_maitrise_du_principal_ignore_les_parties_du_smurf(db):
    for game_id in range(1, 4):
        _capture(db, game_id, "main", 0.01)  # ΔP modeste
    for game_id in range(4, 10):
        _capture(db, game_id, "smurf", 0.30)  # ΔP élevé

    term = MasteryTerm.read(db, account="main")

    expected = masteries([(OLAF, 1.0)] * 3, analysis_config.MASTERY_K)[OLAF].points
    assert term.games(OLAF) == 3
    assert term.logit(OLAF) == pytest.approx(analysis_config.MASTERY_LOGIT_PER_POINT * expected)
