"""SPEC-15 §3.2 et §3.5 (critères 1, 2, 3, 8, 9) : déclenchement de l'import.

Une draft rejouée tick par tick : pages OneTricks enregistrées (Jinx bot,
générale et contre Draven) derrière un ``requests.get`` simulé, et le faux
client LCU de ``test_loadout_lcu``. Aucun appel réseau réel.
"""

import json
from pathlib import Path
from unittest.mock import Mock, patch

import pytest
import requests

from src.config_constants import draft_config
from src.draft import loadout
from src.draft.loadout_import import LoadoutImporter, locked_champion
from src.draft.state import DraftState
from tests.test_loadout_lcu import FakeLCU

FIXTURES = Path(__file__).parent / "fixtures"
JINX, DRAVEN, THRESH, KAISA = 222, 119, 412, 145
NAMES = {JINX: "Jinx", DRAVEN: "Draven", THRESH: "Thresh", KAISA: "Kai'Sa"}


def page(name):
    data = json.loads((FIXTURES / name).read_text(encoding="utf-8"))
    html = f'<script id="__NEXT_DATA__">{json.dumps({"props": {"pageProps": data}})}</script>'
    return Mock(text=html, raise_for_status=Mock())


def onetricks(url, params=None, **kwargs):
    """Sert la page du duel quand ?matchup= est présent, la générale sinon."""
    if "matchup" in (params or {}):
        return page("onetricks_jinx_bot_vs_draven.json")
    return page("onetricks_jinx_bot.json")


def session(champion=JINX, completed=True):
    """Session de champ select : le joueur local (cellule 2) sur ``champion``."""
    return {
        "localPlayerCellId": 2,
        "myTeam": [{"cellId": 2, "championId": champion}],
        "actions": [
            [{"type": "pick", "actorCellId": 2, "championId": JINX, "completed": completed}]
        ],
    }


def state(enemies=(), lanes=None):
    return DraftState(
        ally_picks=[JINX],
        enemy_picks=list(enemies),
        inferred_roles={JINX: "bottom", **(lanes or {})},
    )


@pytest.fixture(autouse=True)
def enabled(monkeypatch):
    monkeypatch.setattr(draft_config, "AUTO_IMPORT_LOADOUT", True)
    loadout._pages.clear()
    yield
    loadout._pages.clear()


@pytest.fixture
def lcu():
    return FakeLCU()


@pytest.fixture
def importer(lcu):
    monitor = Mock()
    monitor.lcu = lcu
    monitor._get_display_name = lambda champ_id: NAMES[champ_id]
    monitor.hover._resolve_player_lane.return_value = "bottom"
    return LoadoutImporter(monitor)


@pytest.fixture
def http():
    with patch("src.draft.loadout.requests.get", side_effect=onetricks) as get:
        yield get


def writes(lcu):
    return [(method, endpoint) for method, endpoint, _ in lcu.calls if method != "GET"]


class TestLockIn:
    def test_hover_imports_nothing(self, importer, lcu, http):
        """§3.5.1 : ``completed: False`` = simple survol."""
        importer.on_tick(session(completed=False), state())
        assert http.call_count == 0 and writes(lcu) == []

    def test_lock_in_imports_once(self, importer, lcu, http, capsys):
        importer.on_tick(session(), state())
        importer.on_tick(session(), state())

        assert http.call_count == 1
        assert ("POST", "/lol-perks/v1/pages") in writes(lcu)
        assert writes(lcu).count(("POST", "/lol-perks/v1/pages")) == 1
        assert (
            "[OK] Build importée : Jinx bottom (500 parties one-tricks)" in capsys.readouterr().out
        )

    def test_locked_champion_follows_a_trade(self):
        """Après un trade, l'action garde l'ancien champion ; myTeam a le nouveau."""
        assert locked_champion(session(champion=KAISA)) == KAISA
        assert locked_champion(session(completed=False)) is None


def onetricks_sans_chemin(url, params=None, **kwargs):
    """Page générale de Jinx bot sans ``popPath`` : le chemin du core est introuvable."""
    data = json.loads((FIXTURES / "onetricks_jinx_bot.json").read_text(encoding="utf-8"))
    data["firstItemStats"]["all"]["all"].pop("popPath", None)
    html = f'<script id="__NEXT_DATA__">{json.dumps({"props": {"pageProps": data}})}</script>'
    return Mock(text=html, raise_for_status=Mock())


class TestConsoleSituationnels:
    """SPEC-31 §4.6 : une ligne de console dit d'où viennent les situationnels."""

    def test_line_gives_the_games_behind_the_core_path(self, importer, lcu, http, capsys):
        importer.on_tick(session(), state())
        assert "[INFO] Situationnels : suites du core (283 parties)" in capsys.readouterr().out

    def test_line_says_the_path_is_missing(self, importer, lcu, capsys):
        with patch("src.draft.loadout.requests.get", side_effect=onetricks_sans_chemin):
            importer.on_tick(session(), state())
        out = capsys.readouterr().out
        assert "[INFO] Situationnels : chemin du core introuvable, items les plus joués" in out
        assert "suites du core" not in out


class TestRefinement:
    def test_direct_opponent_lock_refines_once(self, importer, lcu, http, capsys):
        """§3.5.2 : Draven locké bot -> une comparaison, Fatigue remplace Barrière."""
        importer.on_tick(session(), state())
        importer.on_tick(session(), state([DRAVEN], {DRAVEN: "bottom"}))
        importer.on_tick(session(), state([DRAVEN], {DRAVEN: "bottom"}))

        assert http.call_count == 2  # §3.5.9 : au plus deux pages par draft
        spells = [data for method, _, data in lcu.calls if method == "PATCH"]
        assert len(spells) == 2
        assert 3 in spells[-1].values()  # Exhaust
        out = capsys.readouterr().out
        assert "[OK] Build affinée vs Draven (40 parties) :" in out
        assert "Barrier+Flash -> Exhaust+Flash" in out
        assert "Cut Down -> Coup de Grace" in out

    def test_enemy_of_another_lane_triggers_nothing(self, importer, lcu, http):
        importer.on_tick(session(), state())
        importer.on_tick(session(), state([THRESH], {THRESH: "support"}))
        assert http.call_count == 1

    def test_no_significant_gap_writes_nothing(self, importer, lcu, http, capsys, monkeypatch):
        """Sans substitution, la build générale déjà écrite n'est pas réécrite."""
        monkeypatch.setattr(draft_config, "LOADOUT_MATCHUP_ALPHA", 1e-9)
        importer.on_tick(session(), state())
        before = len(writes(lcu))
        importer.on_tick(session(), state([DRAVEN], {DRAVEN: "bottom"}))

        assert len(writes(lcu)) == before
        assert "aucun écart significatif sur les runes et les sorts" in capsys.readouterr().out

    def test_opponent_known_at_lock_in_goes_straight_to_the_refined_build(
        self, importer, lcu, http
    ):
        importer.on_tick(session(), state([DRAVEN], {DRAVEN: "bottom"}))
        assert writes(lcu).count(("POST", "/lol-perks/v1/pages")) == 1
        spells = [data for method, _, data in lcu.calls if method == "PATCH"]
        assert 3 in spells[-1].values()


class TestTradeAndReset:
    def test_trade_relaunches_the_import(self, importer, lcu, http):
        """§3.5.3."""
        importer.on_tick(session(), state())
        importer.on_tick(session(champion=KAISA), state())
        assert http.call_count == 2
        # La page « LS » de Jinx est remplacée par celle de Kai'Sa, pas empilée.
        assert [p["name"] for p in lcu.pages] == [draft_config.LOADOUT_PREFIX + "Kai'Sa bottom"]

    def test_reset_arms_the_next_draft(self, importer, lcu, http):
        importer.on_tick(session(), state())
        importer.reset()
        importer.on_tick(session(), state())
        assert writes(lcu).count(("POST", "/lol-perks/v1/pages")) == 2
        assert http.call_count == 1  # la page reste en cache pour la session


class TestSwitchAndFailures:
    def test_flag_off_does_nothing(self, importer, lcu, http, monkeypatch):
        """§3.5.8."""
        monkeypatch.setattr(draft_config, "AUTO_IMPORT_LOADOUT", False)
        importer.on_tick(session(), state([DRAVEN], {DRAVEN: "bottom"}))
        assert http.call_count == 0 and lcu.calls == []

    def test_onetricks_down_is_reported_once(self, importer, lcu, capsys):
        with patch(
            "src.draft.loadout.requests.get", side_effect=requests.ConnectionError("réseau")
        ) as get:
            importer.on_tick(session(), state())
            importer.on_tick(session(), state())
        assert get.call_count == 1  # pas de nouvelle tentative à chaque tick
        assert writes(lcu) == []
        assert "page OneTricks indisponible pour Jinx bottom" in capsys.readouterr().out

    def test_unexpected_error_never_escapes(self, importer, capsys):
        importer.m.hover._resolve_player_lane.side_effect = RuntimeError("boom")
        importer.on_tick(session(), DraftState())  # lane inconnue -> _resolve_player_lane
        assert "erreur inattendue (RuntimeError)" in capsys.readouterr().out


class TestRetarget:
    """SPEC-27 tâche 125 : recalcul en partie, sans écriture dans le client LoL."""

    def test_retarget_never_writes_to_the_client(self, importer, lcu, http):
        importer.retarget(JINX, "bottom", "Draven")
        assert lcu.calls == []

    def test_retarget_updates_state_with_the_duel(self, importer, lcu, http):
        importer.on_tick(session(), state())
        general = importer.state(with_duel=True)
        assert general["substitutions"] == []

        refined = importer.retarget(JINX, "bottom", "Draven")

        assert refined == importer.state(with_duel=True)
        assert refined["champion_id"] == JINX and refined["label"] == "Jinx bottom"
        assert refined["substitutions"] and 3 in refined["spells"]  # Fatigue remplace Barrière
        assert writes(lcu).count(("POST", "/lol-perks/v1/pages")) == 1  # seul le lock-in a écrit

    def test_retarget_unavailable_page_keeps_the_previous_state(self, importer, lcu, capsys):
        with patch("src.draft.loadout.requests.get", side_effect=requests.ConnectionError):
            assert importer.retarget(JINX, "bottom", None) is None
        assert importer.state() is None
        assert "[INFO] Build non importée" in capsys.readouterr().out


MALPHITE, NASUS = 54, 75


def tabs_page(name):
    return json.loads((FIXTURES / f"onetricks_tabs_{name}.json").read_text(encoding="utf-8"))


@pytest.fixture
def malphite(lcu):
    """Importer sur Malphite top, pages déjà en cache (fixtures réduites par ``_trim``)."""
    general = tabs_page("malphite_top")
    del general["itemData"]["3075"]  # Thornmail : son nom ne vient que de la page du duel
    loadout._pages[("Malphite", "top", None)] = general
    loadout._pages[("Malphite", "top", "Nasus")] = tabs_page("malphite_top_vs_nasus")
    monitor = Mock()
    monitor.lcu = lcu
    monitor._get_display_name = {MALPHITE: "Malphite", NASUS: "Nasus"}.get
    return LoadoutImporter(monitor)


def malphite_session():
    return {
        "localPlayerCellId": 2,
        "myTeam": [{"cellId": 2, "championId": MALPHITE}],
        "actions": [
            [{"type": "pick", "actorCellId": 2, "championId": MALPHITE, "completed": True}]
        ],
    }


def malphite_state(enemies=()):
    roles = {MALPHITE: "top", **{enemy: "top" for enemy in enemies}}
    return DraftState(ally_picks=[MALPHITE], enemy_picks=list(enemies), inferred_roles=roles)


class TestItemSetsReport:
    """SPEC-60 §4.3 : une ligne de console pour les trois sets écrits."""

    def test_without_duel_the_sets_give_their_share(self, malphite, lcu, capsys):
        malphite.on_tick(malphite_session(), malphite_state())
        out = capsys.readouterr().out
        assert "[OK] Sets d'objets : 1 Sunfire Aegis (28 %) · 2 Malignance (14 %) · 3 " in out

    def test_duel_sets_give_their_ratio_and_duel_games(self, malphite, lcu, capsys):
        malphite.on_tick(malphite_session(), malphite_state())
        malphite.on_tick(malphite_session(), malphite_state([NASUS]))
        out = capsys.readouterr().out
        assert (
            "[OK] Sets d'objets : 1 Thornmail (x3,4, 10 parties au duel) · "
            "2 Iceborn Gauntlet (x1,6, 4) · 3 Frozen Heart (x1,4, 4)"
        ) in out
        titles = [s["title"] for s in lcu.item_sets["itemSets"]]
        assert titles[0] == draft_config.LOADOUT_PREFIX + "Malphite top 1 Thornmail"
