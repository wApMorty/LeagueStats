"""Régression — le plan En partie ignorait la correction des postes (SPEC-58, 2026-11-15).

Symptôme : quand la lecture en partie corrige un poste mal inféré (SPEC-27), la build et le face-à-face
passent au bon duel, mais le bloc « Plan de jeu » reste sur l'ancien vis-à-vis.
Cause racine : `_plan_of` relisait `monitor.last_draft_state.inferred_roles` au lieu des postes passés à
`build_final_analysis` (`ally_lanes`, corrigés par `reality_check._correct`).
Correctif : `_plan_of` reçoit les picks ennemis et les postes de `build_final_analysis`.
Prévention : ce test passe par `build_final_analysis` avec des postes corrigés.
"""

import sqlite3
from types import SimpleNamespace

from src.draft.final_analysis import build_final_analysis
from src.repositories.game_plans import GamePlan, save_plan
from tests import test_final_analysis_face_off as fo
from tests.support_game_plans import make_plans_table

GAREN, DARIUS, LEE_SIN = 2, 7, 9


def test_le_plan_suit_les_postes_corriges(monkeypatch):
    # Hermétisme : `_plan_of` lit aussi le duel OneTricks (SPEC-59), sans réseau ici.
    monkeypatch.setattr("src.draft.final_analysis.get_page", lambda *args, **kwargs: None)
    conn = sqlite3.connect(":memory:")
    make_plans_table(conn)
    conn.execute("CREATE TABLE db_meta (key TEXT PRIMARY KEY, value TEXT, updated_at TEXT)")
    save_plan(conn, GamePlan(GAREN, "top", DARIUS, prio_1="lui"))
    save_plan(conn, GamePlan(GAREN, "top", LEE_SIN, prio_1="moi"))
    monitor = fo.make_monitor()
    monitor.assistant.db.connection = conn
    monitor.last_draft_state = SimpleNamespace(
        ally_cells=[SimpleNamespace(cell_id=1, champion_id=GAREN)],
        local_player_cell_id=1,
        enemy_picks=list(fo.ENEMY_IDS),
        inferred_roles=dict(fo.LANES_BY_ID),  # Darius top, Lee Sin jungle : l'inférence de la draft
    )
    corrected = {**fo.LANES_BY_ID, DARIUS: "jungle", LEE_SIN: "top"}  # lu en partie

    analysis = build_final_analysis(monitor, fo.ALLY_IDS, fo.ENEMY_IDS, corrected)

    assert analysis.plan["opponent"] == LEE_SIN
    assert analysis.plan["plan"]["prio_1"] == "moi"
