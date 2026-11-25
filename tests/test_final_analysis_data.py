"""SPEC-24 tâche 106 : l'analyse de fin de draft devient une donnée, publiée sur le bus.

Hermétique : évaluateur factice de ``test_final_analysis_face_off``, pages OneTricks enregistrées
de ``test_loadout_import``, aucun accès à data/db.db ni au vrai client.
"""

import contextlib
import io
import json
from pathlib import Path
from unittest.mock import Mock, patch

import pytest

from src.client.bus import EventBus
from src.draft.final_analysis import (
    TOPIC,
    FinalDraftAnalyzer,
    build_final_analysis,
    evaluation_of,
)
from src.draft.lifecycle import MonitorLifecycle
from src.draft.state import DraftState
from tests import test_final_analysis_face_off as fo
from tests import test_loadout_import as li
from tests.test_loadout_import import enabled, http, importer, lcu  # noqa: F401  (fixtures)

GOLDEN = Path(__file__).parent / "fixtures" / "final_analysis_console.txt"
TEEMO_PAGE = Path(__file__).parent / "fixtures" / "onetricks_teemo_top_vs_darius.json"


@pytest.fixture(autouse=True)
def no_onetricks(monkeypatch):
    """Hermétisme : `_plan_of` ne lit aucune page OneTricks sur le réseau (SPEC-59)."""
    monkeypatch.setattr("src.draft.final_analysis.get_page", lambda *args, **kwargs: None)


def console(probability, lanes=fo.LANES_BY_ID, thin=()):
    monitor = fo.make_monitor(thin=thin)
    monitor.evaluator.win_probability = lambda allies, enemies: probability
    buffer = io.StringIO()
    with (
        patch("src.draft.final_analysis.clear_console"),
        patch("src.draft.final_analysis.draft_reminder", return_value=["[INFO] axe test"]),
        contextlib.redirect_stdout(buffer),
    ):
        FinalDraftAnalyzer(monitor).analyze(fo.ALLY_IDS, fo.ENEMY_IDS, ally_lanes=lanes)
    return f"##### prob={probability} thin={thin}\n" + buffer.getvalue()


def test_la_sortie_console_est_identique_a_celle_d_avant_la_refonte():
    """Le fichier a été relevé sur le code d'avant la tâche 106 (5 jeux : toutes les évaluations)."""
    played = "".join(
        [
            console(0.55),
            console(0.53, thin=("Garen",)),
            console(0.50, lanes={}),
            console(0.46),
            console(0.40, lanes={**fo.LANES_BY_ID, 2: "middle"}),
        ]
    )
    assert played == GOLDEN.read_text(encoding="utf-8")


def test_une_ligne_par_lane_dans_l_ordre_du_face_a_face():
    analysis = build_final_analysis(fo.make_monitor(), fo.ALLY_IDS, fo.ENEMY_IDS, fo.LANES_BY_ID)
    pairs = [(line.ally.name, line.enemy.name) for line in analysis.lines]
    assert pairs == [
        ("Garen", "Darius"),
        ("Vi", "Lee Sin"),
        ("Ahri", "Syndra"),
        ("Jinx", "Draven"),
        ("Rell", "Nautilus"),
    ]
    assert [line.duel for line in analysis.lines][:2] == pytest.approx([3.4, -1.3])
    assert analysis.lines[4].duel is None  # Rell / Nautilus : aucune donnée


def test_probabilite_ecart_et_evaluation():
    analysis = build_final_analysis(fo.make_monitor(), fo.ALLY_IDS, fo.ENEMY_IDS, fo.LANES_BY_ID)
    assert analysis.win_probability == 0.55
    assert analysis.draft_diff == pytest.approx(10.0)
    assert analysis.evaluation == "Avantage de draft majeur"


@pytest.mark.parametrize(
    "diff, label",
    [
        (5.0, "Avantage de draft majeur"),
        (2.5, "Bon avantage de draft"),
        (0.0, "Draft équilibré"),
        (-2.5, "Draft équilibré"),
        (-2.51, "Désavantage de draft"),
        (-5.0, "Désavantage de draft"),
        (-5.01, "Désavantage de draft majeur"),
    ],
)
def test_paliers_d_evaluation(diff, label):
    assert evaluation_of(diff)[0] == label


def test_analyze_publie_sur_le_sujet_game_et_la_charge_utile_est_du_json():
    bus = EventBus()
    monitor = fo.make_monitor()
    monitor.bus = bus
    with patch("src.draft.final_analysis.clear_console"):
        FinalDraftAnalyzer(monitor).analyze(fo.ALLY_IDS, fo.ENEMY_IDS, ally_lanes=fo.LANES_BY_ID)
    payload = bus.latest(TOPIC)
    assert TOPIC == "game"
    assert payload["lines"][0]["ally"]["name"] == "Garen"
    assert payload["evaluation"] == "Avantage de draft majeur"
    json.dumps(payload)


def test_un_bus_en_panne_n_interrompt_pas_l_analyse(capsys):
    monitor = fo.make_monitor()
    monitor.bus.publish.side_effect = RuntimeError("bus cassé")
    with patch("src.draft.final_analysis.clear_console"):
        FinalDraftAnalyzer(monitor).analyze(fo.ALLY_IDS, fo.ENEMY_IDS, ally_lanes=fo.LANES_BY_ID)
    assert "COMPARAISON DU DRAFT" in capsys.readouterr().out


def test_le_reset_vide_le_sujet_game():
    bus = EventBus()
    bus.publish(TOPIC, {"lines": []})
    monitor = Mock()
    monitor.bus = bus
    MonitorLifecycle(monitor).reset_for_next_game()
    assert bus.latest(TOPIC) is None
    assert isinstance(monitor.last_draft_state, DraftState)


class TestLoadoutAvecSubstitutions:
    def test_le_duel_ajoute_les_substitutions_et_les_noms_d_objets(self, importer, http):
        importer.on_tick(li.session(), li.state([li.DRAVEN], {li.DRAVEN: "bottom"}))
        detail = importer.state(with_duel=True)
        assert {sub["category"] for sub in detail["substitutions"]} == {"Sorts", "Rune 3"}
        sorts = next(sub for sub in detail["substitutions"] if sub["category"] == "Sorts")
        assert (sorts["old"], sorts["new"]) == ("Barrier+Flash", "Exhaust+Flash")
        assert "parties" in sorts["reason"] and "%" in sorts["reason"]
        blocks = {item for block in detail["item_blocks"] for item in block["items"]}
        assert all(str(item) in detail["item_names"] for item in blocks)

    def test_la_charge_utile_du_bus_embarque_les_substitutions(self, importer, http):
        li_state = li.state([li.DRAVEN], {li.DRAVEN: "bottom"})
        importer.on_tick(li.session(), li_state)
        monitor = fo.make_monitor()
        monitor.loadout = importer
        bus = EventBus()
        monitor.bus = bus
        with patch("src.draft.final_analysis.clear_console"):
            FinalDraftAnalyzer(monitor).analyze(
                fo.ALLY_IDS, fo.ENEMY_IDS, ally_lanes=fo.LANES_BY_ID
            )
        loadout = bus.latest(TOPIC)["loadout"]
        assert {s["category"] for s in loadout["substitutions"]} == {"Sorts", "Rune 3"}
        assert loadout["item_names"]

    def test_state_sans_with_duel_reste_celui_de_la_draft(self, importer, http):
        importer.on_tick(li.session(), li.state([li.DRAVEN], {li.DRAVEN: "bottom"}))
        assert "substitutions" not in importer.state()

    def test_build_generale_seule_sans_substitution(self, importer, http):
        importer.on_tick(li.session(), li.state())
        assert importer.state(with_duel=True)["substitutions"] == []

    def test_reset_efface_les_substitutions(self, importer, http):
        importer.on_tick(li.session(), li.state([li.DRAVEN], {li.DRAVEN: "bottom"}))
        importer.reset()
        assert importer.state(with_duel=True) is None


importer = li.importer
li_http = li.http


def test_l_ordre_des_competences_va_de_la_page_onetricks_a_la_charge_utile(importer):
    """Bout en bout : page OneTricks publiée -> `Build.skills` -> `state(with_duel=True)` ; absente -> None."""
    skills = json.loads((li.FIXTURES / "onetricks_skills_yorick_top.json").read_text("utf-8"))

    def served(url, params=None, **kwargs):
        data = json.loads((li.FIXTURES / "onetricks_jinx_bot.json").read_text("utf-8"))
        data["firstItemStats"]["all"]["all"].update(
            {k: skills[k] for k in ("skillPaths", "maxSkillOrders")}
        )
        html = f'<script id="__NEXT_DATA__">{json.dumps({"props": {"pageProps": data}})}</script>'
        return Mock(text=html, raise_for_status=Mock())

    with patch("src.draft.loadout.requests.get", side_effect=served):
        importer.on_tick(li.session(), li.state())
    detail = importer.state(with_duel=True)["skills"]
    assert detail["max_order"] == ["Q", "E", "W"] and detail["levels"][:3] == ["Q", "E", "W"]


def test_page_sans_ordre_des_competences_donne_none_dans_la_charge_utile(importer, http):
    importer.on_tick(li.session(), li.state())
    assert importer.state(with_duel=True)["skills"] is None


def _prediction_kwargs(monitor):
    with patch("src.draft.final_analysis.clear_console"):
        FinalDraftAnalyzer(monitor).analyze(fo.ALLY_IDS, fo.ENEMY_IDS, ally_lanes=fo.LANES_BY_ID)
    return monitor.assistant.db.insert_prediction.call_args.kwargs


def test_la_prediction_porte_le_compte_connecte():
    """SPEC-57 tâche 284 : le puuid de `current-summoner` est écrit avec la prédiction."""
    monitor = fo.make_monitor()
    monitor.lcu._make_request.return_value = {"puuid": "main-puuid"}
    assert _prediction_kwargs(monitor)["puuid"] == "main-puuid"


@pytest.mark.parametrize("answer", [None, RuntimeError("LCU fermé")])
def test_un_lcu_muet_ou_en_panne_ecrit_la_prediction_sans_compte(answer):
    monitor = fo.make_monitor()
    if isinstance(answer, Exception):
        monitor.lcu._make_request.side_effect = answer
    else:
        monitor.lcu._make_request.return_value = answer
    kwargs = _prediction_kwargs(monitor)
    assert kwargs["puuid"] is None
    assert monitor._last_prediction_id == 42


class TestPlanDeJeu:
    """SPEC-58 §4.7 : `_plan_of` lit la fiche de mon champion contre mon vis-à-vis, sans jamais lever."""

    @staticmethod
    def _monitor(conn, enemies=(14,)):
        from types import SimpleNamespace

        monitor = fo.make_monitor()
        monitor.assistant.db.connection = conn
        monitor._get_display_name = {2: "Olaf", 14: "Sion", 98: "Shen"}.get
        monitor.last_draft_state = SimpleNamespace(
            ally_cells=[SimpleNamespace(cell_id=3, champion_id=2)],
            local_player_cell_id=3,
            enemy_picks=list(enemies),
            inferred_roles={2: "top", 14: "top", 98: "top"},
        )
        return monitor

    @staticmethod
    def _conn():
        import sqlite3

        from src.repositories.game_plans import GamePlan, save_plan
        from tests.support_game_plans import make_plans_table

        conn = sqlite3.connect(":memory:")
        make_plans_table(conn)
        conn.execute("CREATE TABLE db_meta (key TEXT PRIMARY KEY, value TEXT, updated_at TEXT)")
        save_plan(conn, GamePlan(2, "top", mid_game="split"))
        save_plan(conn, GamePlan(2, "top", 14, prio_1="lui", wave_plan="freeze"))
        return conn

    def test_fiche_du_matchup_dans_la_charge_utile(self):
        from src.draft.final_analysis import _plan_of

        plan = _plan_of(self._monitor(self._conn()), [14], {})
        assert plan["champion"] == 2 and plan["opponent"] == 14 and plan["role"] == "top"
        assert plan["names"] == {"2": "Olaf", "14": "Sion"}
        assert plan["plan"]["prio_1"] == "lui" and plan["plan"]["mid_game"] == "split"
        assert plan["plan"]["inherited"] == ["mid_game"]
        json.dumps(plan)

    def test_deux_ennemis_sur_la_lane_donnent_la_fiche_champion(self):
        from src.draft.final_analysis import _plan_of

        plan = _plan_of(self._monitor(self._conn(), enemies=(14, 98)), [14, 98], {})
        assert plan["opponent"] is None and plan["plan"]["prio_1"] is None
        assert plan["plan"]["mid_game"] == "split"

    def test_base_sans_table_ou_monitor_simule_donne_none(self):
        import sqlite3

        from src.draft.final_analysis import _plan_of

        assert _plan_of(self._monitor(sqlite3.connect(":memory:")), [14], {}) is None
        assert _plan_of(fo.make_monitor(), [], {}) is None  # connexion simulée (Mock)

    def test_le_duel_onetricks_entre_dans_la_charge(self, monkeypatch):
        from src.draft.final_analysis import _plan_of

        page = json.loads(TEEMO_PAGE.read_text(encoding="utf-8"))
        asked = []
        monkeypatch.setattr(
            "src.draft.final_analysis.get_page", lambda *key: asked.append(key) or page
        )
        plan = _plan_of(self._monitor(self._conn()), [14], {})
        assert asked == [("Olaf", "top", "Sion")]  # mêmes noms que l'import du lock-in
        assert plan["duel"]["games"] == 93 and plan["plan"]["prio_1"] == "lui"
        json.dumps(plan)

    def test_un_duel_seul_suffit_a_rendre_la_charge(self, monkeypatch):
        import sqlite3

        from src.draft.final_analysis import _plan_of
        from tests.support_game_plans import make_plans_table

        conn = sqlite3.connect(":memory:")
        make_plans_table(conn)
        conn.execute("CREATE TABLE db_meta (key TEXT PRIMARY KEY, value TEXT, updated_at TEXT)")
        assert _plan_of(self._monitor(conn), [14], {}) is None
        page = json.loads(TEEMO_PAGE.read_text(encoding="utf-8"))
        monkeypatch.setattr("src.draft.final_analysis.get_page", lambda *key: page)
        plan = _plan_of(self._monitor(conn), [14], {})
        assert plan["plan"] is None and plan["indices"] == [] and plan["duel"]["games"] == 93

    def test_onetricks_en_panne_garde_la_fiche(self, monkeypatch):
        from src.draft.final_analysis import _plan_of

        monkeypatch.setattr("src.draft.final_analysis.get_page", lambda *key: 1 / 0)
        plan = _plan_of(self._monitor(self._conn()), [14], {})
        assert plan["duel"] is None and plan["plan"]["prio_1"] == "lui"

    def test_sans_vis_a_vis_unique_pas_de_page_demandee(self, monkeypatch):
        from src.draft.final_analysis import _plan_of

        asked = []
        monkeypatch.setattr("src.draft.final_analysis.get_page", lambda *key: asked.append(key))
        plan = _plan_of(self._monitor(self._conn(), enemies=(14, 98)), [14, 98], {})
        assert asked == [] and plan["duel"] is None

    def test_l_analyse_porte_le_plan_et_reste_du_json(self):
        monitor = self._monitor(self._conn())
        analysis = build_final_analysis(monitor, fo.ALLY_IDS, fo.ENEMY_IDS, fo.LANES_BY_ID)
        # Les postes de build_final_analysis placent Darius (7) en face de Garen (2) : pas de fiche
        # matchup contre lui, la fiche champion s'affiche.
        assert analysis.plan["opponent"] == 7 and analysis.plan["plan"]["mid_game"] == "split"
        json.dumps(analysis.to_payload())
