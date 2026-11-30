"""Régression : sets « LS » presque vides contre Nasus (recette SPEC-60, 2026-11-30).

- Symptôme : au lock de Nasus, le set Malphite n° 1 (Thornmail) et le n° 2 (Iceborn Gauntlet)
  n'avaient aucun « Situationnels », le n° 3 deux objets.
- Cause racine : le bloc ne gardait que les suites du core lues dans l'onglet de la build,
  filtrées à 3 parties et 5 %. L'onglet Thornmail, absent de la page générale, est lu sur le duel
  (40 parties) : son core pèse 3 parties, chaque suite 2, tout tombait. Le repli sur les items
  les plus joués ne jouait que si la page ne publiait aucun chemin.
- Correctif : suites du core d'abord, puis items les plus joués de l'onglet, puis ceux de la
  page générale, jusqu'à ``LOADOUT_SITUATIONAL_ITEMS``.
- Prévention : chaque set des pages Malphite enregistrées a un bloc plein, qui commence par ses
  suites ou par les items de son onglet.
"""

import json
from pathlib import Path

from src.config_constants import draft_config
from src.draft.loadout import rank_builds

FIXTURES = Path(__file__).parent.parent / "fixtures"


def load(name: str) -> dict:
    return json.loads((FIXTURES / f"onetricks_tabs_{name}.json").read_text(encoding="utf-8"))


def situationals(item_set) -> tuple:
    return dict((title.split(" ")[0], items) for title, items in item_set.blocks)["Situationnels"]


def test_every_set_fills_its_situational_block():
    sets = rank_builds(load("malphite_top"), load("malphite_top_vs_nasus"))
    assert [item_set.first_item for item_set in sets] == [3075, 6662, 3110]
    for item_set in sets:
        assert len(situationals(item_set)) == draft_config.LOADOUT_SITUATIONAL_ITEMS


def test_the_thornmail_set_starts_with_its_own_tab():
    thornmail = rank_builds(load("malphite_top"), load("malphite_top_vs_nasus"))[0]
    # Items les plus joués de l'onglet du duel, hors départ et core (Sunfire Aegis).
    assert situationals(thornmail)[:4] == (3110, 3143, 2504, 6665)


def test_core_suites_still_come_first():
    frozen_heart = rank_builds(load("malphite_top"), load("malphite_top_vs_nasus"))[2]
    # Kaenic Rookern et Thornmail : les deux suites du core qui passent le filtre.
    assert set(situationals(frozen_heart)[:2]) == {2504, 3075}
