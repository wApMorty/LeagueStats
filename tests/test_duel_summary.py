"""SPEC-59 §4.1 : résumé du duel OneTricks lu dans la page en cache.

Hermétique : la page Teemo top contre Darius, enregistrée le 2026-11-25 et passée par ``_trim``.
"""

import copy
import json
from pathlib import Path

import pytest

from src.config_constants import game_plan_config
from src.draft.duel_summary import read

PAGE = json.loads(
    (Path(__file__).parent / "fixtures" / "onetricks_teemo_top_vs_darius.json").read_text(
        encoding="utf-8"
    )
)


def page():
    return copy.deepcopy(PAGE)


def gap(summary, minute, metric):
    return next(g for g in summary.gaps if g[0] == minute and g[1] == metric)


def test_le_resume_recoupe_les_chiffres_du_site():
    summary = read(page())
    assert summary.opponent == "Darius" and summary.games == 93
    assert abs(gap(summary, 15, "gold")[2] - summary.gold_diff_15) < 1
    assert gap(summary, 5, "cs")[2] == pytest.approx(5.8, abs=0.05)
    assert gap(summary, 5, "gold")[3] == pytest.approx(71, abs=1)
    assert (summary.solo_kills, summary.solo_deaths) == (39, 39)
    assert sum(games for _, _, games in summary.by_duration) == summary.games
    assert summary.by_duration[1] == ("15-20", 5, 7)


def test_une_minute_sans_partie_n_a_pas_d_ecart():
    data = page()
    data["matchupSummary"]["frame"]["tF"][15] = 0
    assert {g[0] for g in read(data).gaps} == {5, 10}


def test_low_sample_masque_le_duel():
    data = page()
    data["matchupSummary"]["selected"]["lowSample"] = True
    assert read(data) is None


@pytest.mark.parametrize(
    "mutate",
    [
        lambda d: d.pop("matchupSummary"),
        lambda d: d["matchupSummary"].update(selected=None),
        lambda d: d["matchupSummary"].update(frame=None),
        lambda d: d["matchupSummary"]["frame"].pop("tF"),
        lambda d: d["matchupSummary"]["frame"].update(wF=[1, 2]),
    ],
    ids=["sans resume", "page generale", "sans courbes", "sans tF", "tranches tronquees"],
)
def test_structure_inattendue_donne_none(mutate):
    data = page()
    mutate(data)
    assert read(data) is None


def test_page_absente_donne_none():
    assert read(None) is None


def test_cinq_libelles_fusionnent_les_deux_dernieres_tranches(monkeypatch):
    labels = ("< 15", "15-20", "20-25", "25-30", "30+")
    monkeypatch.setattr(game_plan_config, "DUEL_DURATION_LABELS", labels)
    assert read(page()).by_duration[-1] == ("30+", 23, 41)
