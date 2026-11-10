"""SPEC-57 tâche 287 : journal d'adhérence, le n° 1 avant mon lock, mon pick et l'écart."""

from unittest.mock import patch

import pytest

from src.draft.final_analysis import FinalDraftAnalyzer, adherence_fields
from src.draft.lifecycle import MonitorLifecycle
from src.draft.search import SearchResult
from src.draft.state import Cell
from src.draft_monitor import DraftState
from tests import test_final_analysis_face_off as fo
from tests.test_draft_monitor_recommendations import OUR_TURN, monitor  # noqa: F401  (fixture)

AATROX, DARIUS, GAREN = 266, 122, 86
NONE = {"recommended_champion_id": None, "picked_champion_id": None, "adherence_gap_pts": None}


def _tick(monitor, ranked, my_pick_pending=True):  # noqa: F811
    state = DraftState(
        phase="BAN_PICK",
        enemy_picks=[64],
        remaining_picks=[OUR_TURN] if my_pick_pending else [],
    )
    with patch.object(monitor.search, "rank", return_value=ranked):
        monitor._provide_recommendations(state)


def test_le_n1_retenu_est_le_dernier_classement_avant_mon_lock(monitor):  # noqa: F811
    _tick(monitor, [SearchResult("Garen", "top", 0.50)])
    _tick(monitor, [SearchResult("Aatrox", "top", 0.57), SearchResult("Darius", "top", 0.52)])
    _tick(monitor, [SearchResult("Garen", "top", 0.61)], my_pick_pending=False)  # après le lock
    assert monitor.adherence == [(AATROX, 0.57), (DARIUS, 0.52)]


def test_sans_classement_rien_n_est_retenu(monitor):  # noqa: F811
    _tick(monitor, [])
    assert monitor.adherence is None


def test_le_reset_oublie_le_classement(monitor):  # noqa: F811
    _tick(monitor, [SearchResult("Aatrox", "top", 0.57)])
    MonitorLifecycle(monitor).reset_for_next_game()
    assert monitor.adherence is None


def _monitor_after_draft(ranking, picked_id):
    monitor = fo.make_monitor()
    monitor.adherence = ranking
    monitor.last_draft_state = DraftState(
        local_player_cell_id=2, ally_cells=[Cell(1, champion_id=7), Cell(2, champion_id=picked_id)]
    )
    return monitor


@pytest.mark.parametrize(
    "picked_id, expected",
    [
        (AATROX, {"recommended_champion_id": AATROX, "picked_champion_id": AATROX, "gap": 0.0}),
        (DARIUS, {"recommended_champion_id": AATROX, "picked_champion_id": DARIUS, "gap": 5.0}),
        (GAREN, {"recommended_champion_id": AATROX, "picked_champion_id": GAREN, "gap": None}),
    ],
)
def test_conseil_pick_et_ecart(picked_id, expected):
    fields = adherence_fields(_monitor_after_draft([(AATROX, 0.57), (DARIUS, 0.52)], picked_id))
    gap = fields.pop("adherence_gap_pts")
    assert fields == {k: v for k, v in expected.items() if k != "gap"}
    assert gap == (None if expected["gap"] is None else pytest.approx(expected["gap"]))


@pytest.mark.parametrize("ranking", [None, [], "illisible", [("pas un id",)]])
def test_sans_classement_lisible_les_trois_colonnes_restent_nulles(ranking):
    assert adherence_fields(_monitor_after_draft(ranking, AATROX)) == NONE


def test_la_prediction_porte_l_adherence():
    monitor = _monitor_after_draft([(AATROX, 0.57), (DARIUS, 0.52)], DARIUS)
    with patch("src.draft.final_analysis.clear_console"):
        FinalDraftAnalyzer(monitor).analyze(fo.ALLY_IDS, fo.ENEMY_IDS, ally_lanes=fo.LANES_BY_ID)
    kwargs = monitor.assistant.db.insert_prediction.call_args.kwargs
    assert kwargs["recommended_champion_id"] == AATROX
    assert kwargs["picked_champion_id"] == DARIUS
    assert kwargs["adherence_gap_pts"] == pytest.approx(5.0)


def test_un_classement_illisible_n_empeche_pas_la_prediction():
    monitor = _monitor_after_draft([("pas un id",)], AATROX)
    monitor.last_draft_state = None  # état de draft illisible aussi
    with patch("src.draft.final_analysis.clear_console"):
        FinalDraftAnalyzer(monitor).analyze(fo.ALLY_IDS, fo.ENEMY_IDS, ally_lanes=fo.LANES_BY_ID)
    kwargs = monitor.assistant.db.insert_prediction.call_args.kwargs
    assert {k: kwargs[k] for k in NONE} == NONE
    assert monitor._last_prediction_id == 42
