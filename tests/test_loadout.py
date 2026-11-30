"""SPEC-15 §3.1 et §3.2.1 : page OneTricks, build générale et affinage au duel.

Hermétique : ``requests.get`` est simulé et les pages viennent de fixtures
enregistrées le 2026-09-24 (Jinx bot, générale et contre Draven), réduites à
l'agrégat utilisé.
"""

import copy
import json
import threading
import time
from dataclasses import replace
from pathlib import Path
from unittest.mock import Mock, patch

import pytest
import requests

from src.config_constants import draft_config
from src.draft import loadout
from src.draft.loadout import (
    Build,
    adapt_to_matchup,
    binomial_tail,
    fetch_page,
    get_build,
    get_page,
    option_name,
    pick_build,
    rune_pages,
    RunePage,
)
from src.draft.loadout import _boots_rank, _core_path, _option, _skill_options
from src.draft.loadout_import import LoadoutImporter

FIXTURES = Path(__file__).parent / "fixtures"


def load(name):
    return json.loads((FIXTURES / name).read_text(encoding="utf-8"))


def html_for(page_props):
    """Page OneTricks minimale : le JSON Next.js dans sa balise script."""
    data = json.dumps({"props": {"pageProps": page_props}, "page": "/champions/builds/[id]"})
    return f'<html><script id="__NEXT_DATA__" type="application/json">{data}</script></html>'


def ok_response(page_props):
    return Mock(text=html_for(page_props), raise_for_status=Mock())


@pytest.fixture(autouse=True)
def empty_cache():
    loadout._pages.clear()
    yield
    loadout._pages.clear()


class TestPickBuild:
    def test_general_build_from_the_recorded_page(self):
        build = pick_build(load("onetricks_jinx_bot.json"))
        assert [s.first_item for s in build.item_sets] == [2523]
        assert build == replace(
            Build(
                primary_style=8000,
                sub_style=8300,
                perks=(8008, 8009, 8017, 8313, 8321, 9103),
                shards=(5005, 5008, 5011),
                item_blocks=(
                    ("Départ (94%)", (1086, 2003, 2003, 3340)),
                    ("Core (57%, bottes 78%)", (2523, 3085, 3006)),  # sans séquence : après le core
                    ("Situationnels", (3031, 3036, 3033, 3026, 3072, 3032, 3046, 6672)),
                ),
                spells=(21, 4),
                games=500,
                path_games=283,
                boots=(3006, 3008, 3047),
            ),
            item_sets=build.item_sets,
        )

    def test_matchup_page_has_the_same_shape(self):
        build = pick_build(load("onetricks_jinx_bot_vs_draven.json"))
        assert build.games == 40
        assert build.spells == (21, 4)

    @pytest.mark.parametrize(
        "breakage",
        [
            lambda page: page.pop("firstItemStats"),
            lambda page: page["firstItemStats"]["all"]["all"].update(popKeystone=[]),
            lambda page: page["firstItemStats"]["all"]["all"].update(popRunes={}),
            lambda page: page["firstItemStats"]["all"]["all"].update(sSpells=[[["21"], 1.0]]),
            lambda page: page.update(patchStats=None),
        ],
    )
    def test_unexpected_structure_gives_none(self, breakage):
        page = load("onetricks_jinx_bot.json")
        breakage(page)
        assert pick_build(page) is None


GENERAL = "onetricks_jinx_bot.json"
DUEL = "onetricks_jinx_bot_vs_draven.json"
AMBESSA = "onetricks_ambessa_top.json"
PAGES = (GENERAL, DUEL, AMBESSA)


def chosen_core(page):
    return _option(page["firstItemStats"]["all"]["all"]["popCore"][0][0])


class TestSituationalsFollowTheCore:
    """SPEC-31 : « Situationnels » commence par les suites du core choisi (popPath)."""

    @pytest.mark.parametrize("name", PAGES)
    def test_situationals_start_with_the_core_path(self, name):
        page = load(name)
        build = pick_build(page)
        path = _core_path(page["firstItemStats"]["all"]["all"], build.games, chosen_core(page))
        blocks = dict(build.item_blocks)
        suites = [item for item, _, _ in path][: draft_config.LOADOUT_SITUATIONAL_ITEMS]
        assert blocks["Situationnels"][: len(suites)] == tuple(suites)
        assert build.path_games > 0
        listed = [
            item
            for title, items in build.item_blocks
            for item in items
            if not title.startswith("Départ")
        ]
        assert len(listed) == len(set(listed))  # pas de doublon hors départ

    def test_path_shares_are_part_of_the_core_games(self):
        page = load(AMBESSA)
        path = _core_path(page["firstItemStats"]["all"]["all"], 500, chosen_core(page))
        assert [(item, games) for item, _, games in path] == [(6333, 77), (3156, 20), (3033, 16)]
        assert path[0][1] == pytest.approx(0.522, abs=0.001)

    def test_thresholds_are_read_from_the_config(self, monkeypatch):
        page = load(AMBESSA)
        stats_ = page["firstItemStats"]["all"]["all"]
        core = chosen_core(page)
        monkeypatch.setattr(draft_config, "LOADOUT_PATH_MIN_SHARE", 0.12)
        assert [item for item, _, _ in _core_path(stats_, 500, core)] == [6333, 3156]
        monkeypatch.setattr(draft_config, "LOADOUT_PATH_MIN_SHARE", 0.0)
        monkeypatch.setattr(draft_config, "LOADOUT_PATH_MIN_GAMES", 17)
        assert [item for item, _, _ in _core_path(stats_, 500, core)] == [6333, 3156]
        monkeypatch.setattr(draft_config, "LOADOUT_PATH_MIN_GAMES", 0)
        assert len(_core_path(stats_, 500, core)) == 5
        assert len(_core_path(stats_, 500, core, filtered=False)) == 5

    def test_unfiltered_path_keeps_the_noise(self):
        page = load(AMBESSA)
        path = _core_path(page["firstItemStats"]["all"]["all"], 500, chosen_core(page), False)
        assert [item for item, _, _ in path][-2:] == [3026, 2517]

    @pytest.mark.parametrize(
        "breakage",
        [
            lambda stats_: stats_.pop("popPath"),
            lambda stats_: stats_.update(popPath=[]),
            lambda stats_: stats_.update(popPath=[None]),
            lambda stats_: stats_.update(popPath=[[[["x", "y"]]]]),
            lambda stats_: stats_.update(popCore=[[[6692, 3071], 0.0]]),  # part nulle
        ],
    )
    def test_missing_or_malformed_path_falls_back_to_the_popular_items(self, breakage):
        page = load(AMBESSA)
        stats_ = page["firstItemStats"]["all"]["all"]
        popular = [int(item) for item, _ in stats_["popularItems"]]
        breakage(stats_)
        build = pick_build(page)
        blocks = dict(build.item_blocks)
        assert build.path_games == 0
        listed = {
            item for title, items in build.item_blocks if title != "Situationnels" for item in items
        }
        assert blocks["Situationnels"] == tuple(
            [item for item in dict.fromkeys(popular) if item not in listed][
                : draft_config.LOADOUT_SITUATIONAL_ITEMS
            ]
        )

    def test_the_core_missing_from_popcore_gives_no_path(self):
        page = load(AMBESSA)
        assert _core_path(page["firstItemStats"]["all"]["all"], 500, (1, 2)) is None


class TestFetchPage:
    def test_request_uses_onetricks_names_role_and_browser_agent(self):
        page = load("onetricks_jinx_bot.json")
        with patch("src.draft.loadout.requests.get", return_value=ok_response(page)) as get:
            assert fetch_page("Lee Sin", "middle", opponent="Kai'Sa") == page

        url = get.call_args.args[0]
        kwargs = get.call_args.kwargs
        assert url == "https://www.onetricks.gg/champions/builds/LeeSin"
        assert kwargs["params"] == {"role": "mid", "matchup": "Kaisa"}
        assert kwargs["headers"]["User-Agent"] == draft_config.LOADOUT_USER_AGENT
        assert kwargs["timeout"] == draft_config.LOADOUT_TIMEOUT_SECONDS

    def test_unknown_lane_sends_no_role(self):
        with patch("src.draft.loadout.requests.get", return_value=ok_response({})) as get:
            fetch_page("Jinx", None)
        assert get.call_args.kwargs["params"] == {}

    @pytest.mark.parametrize(
        "response",
        [
            Mock(raise_for_status=Mock(side_effect=requests.HTTPError("429 checkpoint"))),
            Mock(text="<html>Vercel Security Checkpoint</html>", raise_for_status=Mock()),
            Mock(text='<script id="__NEXT_DATA__">{pas du json</script>', raise_for_status=Mock()),
            Mock(
                text=html_for(None).replace('"pageProps": null', '"x": 1'), raise_for_status=Mock()
            ),
        ],
        ids=["429", "no-next-data", "bad-json", "no-page-props"],
    )
    def test_failures_give_none(self, response):
        with patch("src.draft.loadout.requests.get", return_value=response):
            assert fetch_page("Jinx", "bottom") is None

    def test_network_error_gives_none(self):
        with patch("src.draft.loadout.requests.get", side_effect=requests.Timeout()):
            assert fetch_page("Jinx", "bottom") is None


class TestGetBuild:
    def test_one_http_call_per_key(self):
        """§3.5.9 : deux lock-ins sur la même clé, une seule requête."""
        page = load("onetricks_jinx_bot.json")
        with patch("src.draft.loadout.requests.get", return_value=ok_response(page)) as get:
            first = get_build("Jinx", "bottom")
            second = get_build("Jinx", "bottom")
        assert first == second is not None
        assert get.call_count == 1

    def test_failures_are_not_cached(self):
        with patch("src.draft.loadout.requests.get", side_effect=requests.Timeout()) as get:
            assert get_build("Jinx", "bottom") is None
            assert get_build("Jinx", "bottom") is None
        assert get.call_count == 2


class TestGetPage:
    def test_page_is_trimmed_to_the_item_tabs_and_names(self):
        page = load("onetricks_tabs_malphite_top.json")
        page["firstItemStats"]["all"]["top"] = {"playrate": 0.1}
        # Fixture déjà réduite (noms en chaînes) : la page brute a les noms sous "name".
        page["itemData"], page["summonerSpells"] = {}, {}
        page["matchHistory"] = [{"lourd": True}]
        with patch("src.draft.loadout.requests.get", return_value=ok_response(page)):
            trimmed = get_page("Malphite", "top")
        assert set(trimmed) == {
            "firstItemStats",
            "patchStats",
            "itemData",
            "summonerSpells",
            "runes",
        }
        tabs = trimmed["firstItemStats"]["all"]
        assert "all" in tabs and "3068" in tabs and "top" not in tabs

    def test_general_and_duel_pages_are_distinct_keys(self):
        page = load("onetricks_jinx_bot.json")
        with patch("src.draft.loadout.requests.get", return_value=ok_response(page)) as get:
            get_page("Jinx", "bottom")
            get_page("Jinx", "bottom", "Draven")
            get_page("Jinx", "bottom", "Draven")
        assert get.call_count == 2

    def test_duel_summary_is_kept_with_its_curves(self):
        page = load("onetricks_jinx_bot.json")
        frame = {"tF": [40]}
        page["matchupSummary"] = {
            "selected": {"id": "Draven", "games": 40},
            "hardest": [{"id": "Caitlyn"}],
            "charts": {"frames": {"Draven": frame, "Caitlyn": {}}},
        }
        with patch("src.draft.loadout.requests.get", return_value=ok_response(page)):
            trimmed = get_page("Jinx", "bottom", "Draven")
        assert trimmed["matchupSummary"] == {
            "selected": {"id": "Draven", "games": 40},
            "frame": frame,
        }

    def test_malformed_duel_summary_keeps_the_build(self):
        page = load("onetricks_jinx_bot.json")
        page["matchupSummary"] = {"selected": {"id": "Draven"}, "charts": None}
        with patch("src.draft.loadout.requests.get", return_value=ok_response(page)):
            trimmed = get_page("Jinx", "bottom", "Draven")
        assert trimmed["matchupSummary"]["frame"] is None
        assert pick_build(trimmed) == pick_build(load("onetricks_jinx_bot.json"))

    def test_general_page_has_no_duel_summary(self):
        page = load("onetricks_jinx_bot.json")
        page["matchupSummary"] = {"selected": None, "charts": {"frames": {}}}
        with patch("src.draft.loadout.requests.get", return_value=ok_response(page)):
            assert "matchupSummary" not in get_page("Jinx", "bottom")

    def test_concurrent_calls_on_one_key_make_one_request(self):
        page = load("onetricks_jinx_bot.json")

        def slow_get(*_args, **_kwargs):
            time.sleep(0.2)
            return ok_response(page)

        with patch("src.draft.loadout.requests.get", side_effect=slow_get) as get:
            threads = [
                threading.Thread(target=get_page, args=("Jinx", "bottom", "Draven"))
                for _ in range(2)
            ]
            for thread in threads:
                thread.start()
            for thread in threads:
                thread.join()
        assert get.call_count == 1


def stats(page):
    return page["firstItemStats"]["all"]["all"]


class TestBinomialTail:
    def test_known_values(self):
        assert binomial_tail(40, 0.5, 0) == pytest.approx(1.0)
        assert binomial_tail(1, 0.3, 1) == pytest.approx(0.3)
        # Fatigue contre Draven, SPEC-15 §3.2.1.
        assert binomial_tail(40, 0.037, 5) == pytest.approx(0.015, abs=0.002)


class TestAdaptToMatchup:
    def test_jinx_vs_draven_swaps_a_rune_and_the_spells(self):
        """§3.5.11 : Cut Down -> Coup de Grâce, Barrière+Flash -> Fatigue+Flash."""
        build, subs = adapt_to_matchup(load(GENERAL), load(DUEL))
        assert [(sub.category, sub.old, sub.new) for sub in subs] == [
            ("Rune 3", (8017,), (8014,)),
            ("Sorts", (21, 4), (3, 4)),
        ]
        spells = subs[1]
        assert spells.duel_games == 40
        assert not spells.general_listed
        assert spells.general_share == pytest.approx(1 - 0.963, abs=0.001)  # masse restante
        assert build == replace(
            pick_build(load(GENERAL)),
            perks=(8008, 8009, 8014, 8313, 8321, 9103),
            spells=(3, 4),
        )

    def test_most_played_significant_option_wins(self):
        general, duel = load(GENERAL), load(DUEL)
        stats(duel)["sSpells"] = [[["21", "4"], 0.5], [["3", "4"], 0.3], [["14", "4"], 0.2]]
        _, subs = adapt_to_matchup(general, duel)
        assert next(sub for sub in subs if sub.category == "Sorts").new == (3, 4)

    def test_keystone_swap_brings_the_duel_rune_page(self):
        general, duel = load(GENERAL), load(DUEL)
        page = [[8021, 8009, 8014, 8233, 8236, 9103], 0.9, [8000, 8200, 8021]]
        stats(duel)["popKeystone"] = [["8008", 0.6], ["8021", 0.4]]
        stats(duel)["popRunes"]["8021"] = [page]
        build, subs = adapt_to_matchup(general, duel)
        assert ("Keystone", (8008,), (8021,)) in [(s.category, s.old, s.new) for s in subs]
        assert build.perks == tuple(page[0])
        assert (build.primary_style, build.sub_style) == (8000, 8200)
        assert not [s for s in subs if s.category.startswith("Rune")]  # page du duel telle quelle

    def test_one_duel_game_never_flips_a_full_category(self):
        """Somme publiée = 100 % : le majorant tombe à la résolution de
        l'échantillon général (1/500), pas à 0."""
        general, duel = load(GENERAL), load(DUEL)
        stats(general)["boots"] = [["3006", 1.0]]
        stats(duel)["boots"] = [["3006", 39 / 40], ["3047", 1 / 40]]
        _, subs = adapt_to_matchup(general, duel)
        assert "Bottes" not in [sub.category for sub in subs]

    def test_empty_duel_page_changes_nothing(self):
        duel = load(DUEL)
        duel["patchStats"]["all"] = 0
        build, subs = adapt_to_matchup(load(GENERAL), duel)
        assert subs == [] and build == pick_build(load(GENERAL))

    def test_no_substitution_keeps_the_general_build(self):
        general = load(GENERAL)
        build, subs = adapt_to_matchup(general, copy.deepcopy(general))
        assert subs == []
        assert build == pick_build(general)

    @pytest.mark.parametrize(
        "breakage",
        [
            lambda duel: duel.pop("patchStats"),
            lambda duel: stats(duel).pop("sSpells"),
            lambda duel: duel["patchStats"].update(all="n/a"),
        ],
    )
    def test_malformed_duel_page_gives_none(self, breakage):
        duel = load(DUEL)
        breakage(duel)
        assert adapt_to_matchup(load(GENERAL), duel) is None


class TestRuneSlots:
    """§3.2.2 : la règle des items, emplacement par emplacement de la page."""

    def test_rune_shares_are_renormalised_by_the_published_pages(self):
        _, subs = adapt_to_matchup(load(GENERAL), load(DUEL))
        rune = subs[0]
        # Coup de Grâce : 6,1 % des parties, sur 70,5 % publiés en général.
        assert rune.general_share == pytest.approx(0.0606 / 0.7051, abs=0.001)
        assert rune.duel_share == pytest.approx(0.1512 / 0.6614, abs=0.001)
        assert rune.general_listed

    def test_unlisted_rune_is_bounded_by_the_least_played_page(self, monkeypatch):
        monkeypatch.setattr(draft_config, "LOADOUT_MATCHUP_ALPHA", 0.3)
        _, subs = adapt_to_matchup(load(GENERAL), load(DUEL))
        legend = next(sub for sub in subs if sub.category == "Rune 2")
        assert legend.new == (9104,)  # Legend: Alacrity, absente des pages générales
        assert not legend.general_listed
        assert legend.general_share == pytest.approx(0.0606 / 0.7051, abs=0.001)

    def test_secondary_tree_swaps_as_a_unit(self):
        general, duel = load(GENERAL), load(DUEL)
        sorcery = [[8008, 8009, 8017, 8233, 8236, 9103], 0.6, [8000, 8200, 8008]]
        stats(duel)["popRunes"]["8008"] = [sorcery, stats(duel)["popRunes"]["8008"][0]]
        build, subs = adapt_to_matchup(general, duel)
        secondary = next(sub for sub in subs if sub.category == "Secondaire")
        assert (secondary.old, secondary.new) == ((8313, 8321), (8233, 8236))
        assert build.sub_style == 8200
        assert build.perks == (8008, 8009, 8017, 8233, 8236, 9103)

    def test_sample_is_the_duel_games_with_this_keystone(self):
        duel = load(DUEL)
        stats(duel)["popKeystone"] = [["8008", 0.5]]
        _, subs = adapt_to_matchup(load(GENERAL), duel)
        assert next(sub for sub in subs if sub.category == "Rune 3").duel_games == 20

    def test_page_without_rune_tree_keeps_the_general_runes(self):
        general, duel = load(GENERAL), load(DUEL)
        general.pop("runes")
        build, subs = adapt_to_matchup(general, duel)
        assert [sub.category for sub in subs] == ["Sorts"]
        assert build.perks == pick_build(general).perks

    def test_trimmed_pages_give_the_same_substitutions(self):
        """La boucle de draft compare des pages réduites par ``_trim``."""
        raw = adapt_to_matchup(load(GENERAL), load(DUEL))
        assert adapt_to_matchup(loadout._trim(load(GENERAL)), loadout._trim(load(DUEL))) == raw


MALPHITE = "onetricks_malphite_top.json"
MALPHITE_NASUS = "onetricks_malphite_top_vs_nasus.json"


class TestSkillOrder:
    """SPEC-56 §4.1 : l'ordre des compétences fait partie de la build et suit le duel."""

    def test_general_build_takes_the_most_played_order_and_its_own_levels(self):
        build = pick_build(load(MALPHITE))
        order, share, levels = build.skills
        assert order == (0, 2, 1) and share == pytest.approx(0.555, abs=0.001)
        assert levels[:6] == ("Q", "W", "E", "Q", "Q", "R")

    def test_levels_are_read_in_the_retained_order(self):
        stats_ = stats(load(MALPHITE_NASUS))
        stats_["skillPaths"] = [
            [[[{"skillSlot": "1"}]], 1.0]
        ]  # la page dit Q, l'ordre W > E > Q dit W
        assert _skill_options(stats_)[(1, 2, 0)][1][0] == "W"
        stats_["maxSkillOrders"][0].pop("skillPaths")
        assert _skill_options(stats_)[(1, 2, 0)][1] == ("Q",)  # repli sur la page

    def test_unlisted_duel_order_is_bounded_by_the_remaining_mass(self):
        """W > E > Q : 32 % de 40 parties, absent en général (reste 13,8 %), p ~ 0,002."""
        build, subs = adapt_to_matchup(load(MALPHITE), load(MALPHITE_NASUS))
        sub = next(sub for sub in subs if sub.category == "Compétences")
        assert (sub.old, sub.new) == ((0, 2, 1), (1, 2, 0))
        assert not sub.general_listed
        assert sub.general_share == pytest.approx(1 - 0.555 - 0.307, abs=0.001)
        assert build.skills[0] == (1, 2, 0) and build.skills[2][0] == "W"

    def test_listed_order_without_significance_keeps_the_general_one(self):
        general, duel = load(MALPHITE), load(MALPHITE_NASUS)
        stats(duel)["maxSkillOrders"] = [
            {**entry, "order": [0, 1, 2]} if entry["order"] == [1, 2, 0] else entry
            for entry in stats(duel)["maxSkillOrders"][:1]
        ]  # Q > W > E à 32 % du duel contre 30,7 % en général
        build, subs = adapt_to_matchup(general, duel)
        assert "Compétences" not in [sub.category for sub in subs]
        assert build.skills == pick_build(general).skills

    @pytest.mark.parametrize(
        "breakage",
        [
            lambda stats_: stats_.pop("maxSkillOrders"),
            lambda stats_: stats_.update(maxSkillOrders=[{"order": [0, 1, 2]}]),
            lambda stats_: stats_.update(maxSkillOrders=[{"order": [0], "playrate": 1.0}])
            or stats_.update(skillPaths=[]),
        ],
    )
    def test_missing_or_malformed_order_gives_no_skills_but_a_build(self, breakage):
        page = load(MALPHITE)
        breakage(stats(page))
        build = pick_build(page)
        assert build is not None and build.skills is None
        _, subs = adapt_to_matchup(page, load(MALPHITE_NASUS))
        assert "Compétences" not in [sub.category for sub in subs]


def core_block(build):
    return next(items for title, items in build.item_blocks if title.startswith("Core"))


class TestBootsInTheCore:
    """SPEC-56 §4.3 : les bottes retenues prennent leur rang d'achat dans le bloc Core."""

    @pytest.mark.parametrize(
        "sequence, boots, rank",
        [
            ([1001, 3068, 3047], 3047, 1),  # Malphite : Boots, Sunfire, Steelcaps
            ([3047, 3068], 3047, 0),  # Malphite vs Nasus : Steelcaps en 1er
            ([1001, 3068, 3009], 3009, 1),  # Malphite vs Nasus : Swiftness après Sunfire
            ([6692, 1001, 6333, 3158], 3158, 2),  # Ambessa : Ionian après deux objets
            ([6692, 6333, 3071, 3158], 3158, 2),  # plafonné à la taille du core
            ([6692], 3158, 2),  # bottes absentes de la séquence : après le core
        ],
    )
    def test_rank_counts_the_items_bought_before_the_boots(self, sequence, boots, rank):
        assert _boots_rank(sequence, boots, 2) == rank

    def test_general_pages_put_the_boots_at_their_rank(self):
        assert core_block(pick_build(load(MALPHITE))) == (3068, 3047, 3075)
        assert core_block(pick_build(load(AMBESSA))) == (6692, 3047, 3071)

    def test_the_sequence_of_the_set_tab_places_the_boots(self):
        page = load(MALPHITE)
        stats(page)["bootsTimingSequences"]["3047"] = [3068, 3047]
        assert core_block(pick_build(page)) == (3068, 3047, 3075)
        stats(page)["bootsTimingSequences"]["3047"] = [3068, 3075, 3047]
        assert core_block(pick_build(page)) == (3068, 3075, 3047)

    def test_malformed_sequence_puts_the_boots_after_the_core(self):
        page = load(MALPHITE)
        stats(page)["bootsTimingSequences"] = {"3047": ["x"]}
        assert core_block(pick_build(page)) == (3068, 3075, 3047)

    def test_boots_are_the_retained_pair_then_the_alternatives(self):
        general, duel = load(MALPHITE), load(MALPHITE_NASUS)
        build, _ = adapt_to_matchup(general, duel)
        # Page générale sans onglets : le set n° 1 se lit sur l'onglet ALL, sans le duel.
        assert build.boots == (3047, 3111, 3158, 3020, 3008, 3009)
        # L'écran « En partie » les reçoit avec le détail du duel.
        assert LoadoutImporter._describe(build, [], general, duel)["boots"] == list(build.boots)


class TestOptionName:
    def test_names_come_from_the_page(self):
        page = loadout._trim(load(GENERAL))
        assert option_name(page, "Sorts", (3, 4)) == "Exhaust+Flash"
        assert option_name(page, "Core", (2523, 3031)) == "Hexoptics C44+Infinity Edge"
        assert option_name(page, "Keystone", (8008,)) == "Lethal Tempo"
        assert option_name(page, "Rune 3", (8014,)) == "Coup de Grace"
        assert option_name(page, "Secondaire", (8233, 8236)) == "Absolute Focus+Gathering Storm"
        assert option_name(page, "Compétences", (1, 2, 0)) == "W > E > Q"

    def test_unknown_id_falls_back_to_the_id(self):
        assert option_name(loadout._trim(load(GENERAL)), "Bottes", (999999,)) == "999999"


class TestRunePages:
    """SPEC-38 §4.1 : la page de l'import, puis les pages publiées les plus jouées."""

    def test_ambessa_top_gives_the_three_most_played_pages(self):
        page = load(AMBESSA)
        pages = rune_pages(page, pick_build(page))
        assert [(p.primary_style, p.sub_style) for p in pages] == [
            (8400, 8300),
            (8200, 8100),
            (8400, 8300),
        ]
        assert [8437 in p.perks for p in pages] == [True, False, True]
        assert 8230 in pages[1].perks
        assert [p.share for p in pages] == pytest.approx([0.0817, 0.0761, 0.0687], abs=1e-3)
        assert all(p.duel_share is None for p in pages)

    def test_duel_shares_on_jinx_against_draven(self):
        general, duel = load(GENERAL), load(DUEL)
        pages = rune_pages(general, pick_build(general), duel)
        assert pages[0].duel_share == pytest.approx(0.225, abs=1e-3)
        assert pages[1].duel_share == pytest.approx(0.189, abs=1e-3)
        assert pages[2].duel_share is None
        assert pages[2].share == pytest.approx(0.134, abs=1e-3)

    def test_adapted_first_page_absent_from_general_goes_first(self):
        general = load(GENERAL)
        first = replace(pick_build(general), perks=(8008, 8009, 8014, 8017, 8313, 8321))
        pages = rune_pages(general, first)
        assert pages[0].perks == (8008, 8009, 8014, 8017, 8313, 8321)
        assert pages[0].share is None
        assert [p.share for p in pages[1:]] == pytest.approx([0.299, 0.212], abs=1e-3)

    def test_first_equal_to_second_general_page_has_no_duplicate(self):
        general = load(GENERAL)
        first = replace(
            pick_build(general), sub_style=8200, perks=(8008, 8009, 8017, 8233, 8236, 9103)
        )
        pages = rune_pages(general, first)
        assert [(p.sub_style, p.share is not None) for p in pages] == [
            (8200, True),
            (8300, True),
            (8300, True),
        ]
        assert len({(p.primary_style, p.sub_style, p.perks) for p in pages}) == 3
        assert [p.share for p in pages] == pytest.approx([0.212, 0.299, 0.134], abs=1e-3)

    def test_single_published_page_gives_one_page(self):
        general = copy.deepcopy(load(GENERAL))
        first_entry = general["firstItemStats"]["all"]["all"]["popRunes"]["8008"][0]
        general["firstItemStats"]["all"]["all"]["popRunes"] = {"8008": [first_entry]}
        assert len(rune_pages(general, pick_build(general))) == 1

    def test_missing_rune_pages_gives_empty_list(self):
        general = copy.deepcopy(load(GENERAL))
        general["firstItemStats"]["all"]["all"].pop("popRunes")
        assert rune_pages(general, pick_build(load(GENERAL))) == []

    def test_count_bounds_the_list(self):
        general = load(GENERAL)
        pages = rune_pages(general, pick_build(general), count=1)
        assert len(pages) == 1
        assert isinstance(pages[0], RunePage)


TABS_MALPHITE = "onetricks_tabs_malphite_top.json"
TABS_MALPHITE_NASUS = "onetricks_tabs_malphite_top_vs_nasus.json"
TABS_TEEMO = "onetricks_tabs_teemo_top.json"
TABS_TEEMO_DARIUS = "onetricks_tabs_teemo_top_vs_darius.json"


class TestRankBuilds:
    """SPEC-60 §4.1 : les builds les plus jouées, classées au ratio du duel."""

    def test_malphite_against_nasus_ranks_the_duel_builds_first(self):
        ranked = loadout.rank_builds(load(TABS_MALPHITE), load(TABS_MALPHITE_NASUS))
        assert [s.first_item for s in ranked] == [3075, 6662, 3110]

    def test_without_duel_the_general_builds_by_playrate(self):
        ranked = loadout.rank_builds(load(TABS_MALPHITE))
        assert [s.first_item for s in ranked] == [3068, 3118, 6664]

    def test_teemo_third_set_is_a_general_complement_without_ratio(self):
        ranked = loadout.rank_builds(load(TABS_TEEMO), load(TABS_TEEMO_DARIUS))
        assert [s.first_item for s in ranked] == [2510, 3087, 6653]
        assert ranked[0].ratio is not None and ranked[0].duel_games == 6  # Dusk and Dawn
        assert ranked[2].ratio is None and ranked[2].duel_games is None

    def test_item_absent_in_general_reads_the_duel_tab(self):
        general, duel = load(TABS_MALPHITE), load(TABS_MALPHITE_NASUS)
        thornmail = loadout.rank_builds(general, duel)[0]
        tab = duel["firstItemStats"]["all"]["3075"]
        shares = [t["playrate"] for k, t in general["firstItemStats"]["all"].items() if k.isdigit()]
        ceiling = max(min(min(shares), 1 - sum(shares)), 1 / int(general["patchStats"]["all"]))
        assert thornmail.share == pytest.approx(tab["playrate"])
        assert thornmail.ratio == pytest.approx(tab["playrate"] / ceiling)
        assert thornmail.duel_games == 10  # round(playrate x 40 parties du duel)
        assert thornmail.blocks == loadout._set_blocks(tab, int(duel["patchStats"]["all"]))[0]

    def test_item_present_in_general_reads_the_general_tab(self):
        general = load(TABS_MALPHITE)
        frozen = loadout.rank_builds(general, load(TABS_MALPHITE_NASUS))[2]
        tab = general["firstItemStats"]["all"]["3110"]
        assert frozen.share == pytest.approx(tab["playrate"])
        assert frozen.blocks == loadout._set_blocks(tab, 500)[0]

    def test_duel_tab_below_the_floor_stays_out(self, monkeypatch):
        """Liandry : 2 parties au duel, sous le plancher ; Dead Man's Plate (1 partie) entre à 1."""
        general, duel = load(TABS_TEEMO), load(TABS_TEEMO_DARIUS)
        monkeypatch.setattr(draft_config, "LOADOUT_BUILD_MIN_DUEL_GAMES", 1)
        ranked = loadout.rank_builds(general, duel, count=10)
        assert 3742 in [s.first_item for s in ranked]
        assert next(s for s in ranked if s.first_item == 6653).ratio is not None

    def test_a_set_has_exactly_start_core_and_situationals(self):
        for item_set in loadout.rank_builds(load(TABS_MALPHITE), load(TABS_MALPHITE_NASUS)):
            titles = [title.split(" (")[0] for title, _ in item_set.blocks]
            assert titles == ["Départ", "Core", "Situationnels"]

    def test_core_percentage_is_internal_to_the_tab(self):
        general = load(TABS_MALPHITE)
        tab = general["firstItemStats"]["all"]["3068"]
        share, rate = tab["popCore"][0][1], tab["playrate"]
        core_title = loadout.rank_builds(general)[0].blocks[1][0]
        assert core_title.startswith(f"Core ({share / rate:.0%}, bottes ")

    def test_no_item_repeats_outside_the_start(self):
        for item_set in loadout.rank_builds(load(TABS_MALPHITE), load(TABS_MALPHITE_NASUS)):
            listed = [
                item
                for title, items in item_set.blocks
                if not title.startswith("Départ")
                for item in items
            ]
            assert len(listed) == len(set(listed))

    def test_page_without_tabs_gives_one_set_on_the_all_tab(self):
        ranked = loadout.rank_builds(load(GENERAL))
        assert len(ranked) == 1
        assert ranked[0].first_item == 2523  # premier objet du core
        assert ranked[0].share == 1.0 and ranked[0].ratio is None

    def test_unreadable_tab_is_skipped_not_the_list(self):
        general = load(TABS_MALPHITE)
        del general["firstItemStats"]["all"]["3068"]["popCore"]
        assert [s.first_item for s in loadout.rank_builds(general)] == [3118, 6664, 3110]

    def test_count_bounds_the_list(self):
        assert len(loadout.rank_builds(load(TABS_MALPHITE), count=2)) == 2

    def test_pick_build_puts_the_first_set_in_the_build(self):
        build = pick_build(load(TABS_MALPHITE))
        assert build.item_blocks == build.item_sets[0].blocks
        assert [s.first_item for s in build.item_sets] == [3068, 3118, 6664]

    def test_adapt_keeps_the_duel_sets_and_substitutes_no_item(self):
        build, subs = adapt_to_matchup(load(TABS_MALPHITE), load(TABS_MALPHITE_NASUS))
        assert [s.first_item for s in build.item_sets] == [3075, 6662, 3110]
        assert build.item_blocks == build.item_sets[0].blocks
        allowed = {"Keystone", "Sorts", "Compétences", *loadout.RUNE_SLOTS, loadout.SECONDARY}
        assert {sub.category for sub in subs} <= allowed
