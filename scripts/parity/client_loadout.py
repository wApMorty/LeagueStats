"""Sonde `client_loadout` : la colonne loadout de la draft du client (SPEC-67 §4.3, tâche 363).

Quatre familles de cas, discriminées par `input.op` :

- `runes` : `runes_payload` (`src/client/draft_loadout.py`) sur les arbres du LCU relevé
  (`tests/fixtures/lcu_forms/styles.json`, remis au format de Data Dragon), puis sans arbres ;
- `normalize` et `validate` : `normalize_page` (page valide ou refusée) et `validate_page` (le message de
  refus) ;
- `loadout` : `plan` et `pages` sur des instantanés de la sonde `snapshot` (référencés, pas recopiés) et
  des pages OneTricks de `tests/fixtures/onetricks_*.json` (`get_page` remplacé : général, puis duel) ;
- `sheet` : `resolve` (`src/repositories/game_plans.py`) et `plan_view` (`src/client/game_plans.py`) sur
  des fiches écrites dans une base en mémoire, des indices, des noms et un duel OneTricks.

Les données sont anonymes ; aucune lecture de `data/`. `plan_view` rend les valeurs entières des parts
comme Python (`55 %`) : les flottants se comparent à la tolérance du dump.
"""

import json
import sqlite3
from dataclasses import asdict
from pathlib import Path
from typing import Any, Iterable, Optional
from unittest import mock

from scripts.parity.client_draft import SNAPSHOTS, _snapshot
from src.client import draft_loadout
from src.client.draft_actions import Refusal
from src.client.game_plans import plan_view
from src.draft import loadout as onetricks
from src.draft.duel_summary import read
from src.repositories.game_plans import FIELDS, GamePlan, resolve
from tests.support_game_plans import make_plans_table

FIXTURES = Path(__file__).resolve().parents[2] / "tests" / "fixtures"
PAIRS = (
    ("onetricks_jinx_bot", "onetricks_jinx_bot_vs_draven"),
    ("onetricks_malphite_top", "onetricks_malphite_top_vs_nasus"),
    ("onetricks_tabs_malphite_top", "onetricks_tabs_malphite_top_vs_nasus"),
    ("onetricks_tabs_teemo_top", "onetricks_tabs_teemo_top_vs_darius"),
    ("onetricks_teemo_top_vs_darius", "onetricks_tabs_teemo_top_vs_darius"),
    ("onetricks_ambessa_top", "onetricks_malphite_top_vs_nasus"),
    ("onetricks_jinx_bot", "onetricks_jinx_bot"),
)
SINGLES = ("onetricks_ambessa_top", "onetricks_skills_yorick_top", "onetricks_tabs_teemo_top")
# Instantanés de la sonde `snapshot` : (numéro, ce qu'il apporte) ; le champion 12 est celui de `loadout`.
SNAPSHOT_INDEXES = (1, 3, 5, 6, 10, 13, 19)
JINX = {
    "primary": 8000,
    "sub": 8300,
    "perks": [8008, 8009, 8017, 8313, 8321, 9103],
    "shards": [5005, 5008, 5011],
}


# La build que le Live Coach a écrite pour le champion 12 : la sonde `snapshot` n'en garde que l'identifiant.
APPLIED = {
    "champion_id": 12,
    "label": "Alistar top",
    "primary_style": 8000,
    "sub_style": 8300,
    "perks": [8008, 8009, 8017, 8313, 8321, 9103],
    "shards": [5005, 5008, 5011],
    "spells": [4, 3],
    "item_blocks": [
        {"title": "Départ (40 %)", "items": [1055, 2003]},
        {"title": "Core (3 objets)", "items": [3153, 3006, 3047]},
        {"title": "Core", "items": [1]},
        {"title": "Bottes", "items": [3006]},
        {"title": "Situationnels", "items": [3026, 3065]},
        {"title": "Départ", "items": []},
    ],
    "games": 1234,
}


def tree_from_lcu() -> list[dict[str, Any]]:
    """Les arbres du LCU relevé, au format de `runesReforged.json` de Data Dragon."""
    lcu_styles = json.loads((FIXTURES / "lcu_forms" / "styles.json").read_text(encoding="utf-8"))
    return [
        {
            "id": style["id"],
            "key": style["idName"],
            "name": style["name"],
            "icon": f"perk-images/Styles/{style['id']}_{style['idName']}.png",
            "slots": [
                {
                    "runes": [
                        {
                            "id": rid,
                            "name": f"Rune {rid}",
                            "icon": f"perk-images/Styles/{style['idName']}/{rid}.png",
                        }
                        for rid in slot["perks"]
                    ]
                }
                for slot in style["slots"][:4]
            ],
        }
        for style in lcu_styles
    ]


def _page(name: Optional[str]) -> Optional[dict[str, Any]]:
    """La page `get_page` d'une fixture : réduite par `_trim` quand elle est brute, telle quelle sinon."""
    if name is None:
        return None
    page = json.loads((FIXTURES / f"{name}.json").read_text(encoding="utf-8"))
    try:
        return onetricks._trim(page)  # pylint: disable=protected-access
    except (KeyError, TypeError, AttributeError):
        return page


def _refusal(call: Any, *args: Any) -> dict[str, Any]:
    """Le message du refus levé, ou `ok`."""
    try:
        call(*args)
    except Refusal as refusal:
        return {"refusal": str(refusal)}
    return {"ok": True}


def _normalize_cases() -> Iterable[tuple[Any, ...]]:
    styles = tree_from_lcu()
    attempts = {
        "jinx": JINX,
        "ordre_quelconque": {**JINX, "perks": [9103, 8321, 8008, 8313, 8017, 8009]},
        "cinq_runes": {**JINX, "perks": [8008, 8009, 8017, 8313, 8321]},
        "sept_runes": {**JINX, "perks": [8008, 8009, 9103, 8313, 8321, 8304, 8017]},
        "rune_etrangere": {**JINX, "perks": [9101, 8009, 9103, 8017, 8313, 8321]},
        "deux_fragments": {**JINX, "shards": [5005, 5008]},
        "arbre_inconnu": {**JINX, "primary": 1},
        "memes_arbres": {**JINX, "sub": 8000},
    }
    for name, args in attempts.items():
        page = draft_loadout.normalize_page(
            styles, args["primary"], args["sub"], args["perks"], args["shards"]
        )
        yield {"op": "normalize", "name": name, **args}, page
    good = draft_loadout.normalize_page(styles, **JINX)
    changes = {
        "valide": {},
        "rune_majeure": {"keystone": 9101},
        "rangee_principale": {"rows": [8009, 8009, 8017]},
        "secondaire_meme_rangee": {"subs": [8321, 8306]},
        "arbres_identiques": {"sub": 8000},
        "arbre_inconnu": {"primary": 1},
        "fragment": {"shards": [5005, 5008, 9999]},
        "fragment_hors_rangee": {"shards": [5001, 5008, 5011]},
    }
    for name, change in changes.items():
        page = {**good, **change}
        yield {"op": "validate", "name": name, "page": page}, _refusal(
            draft_loadout.validate_page, styles, page
        )


def _loadout_cases() -> Iterable[tuple[Any, ...]]:
    styles = tree_from_lcu()
    files = sorted(SNAPSHOTS.glob("*.json"))
    snapshots = [(files[index].stem, _snapshot(files[index])) for index in SNAPSHOT_INDEXES]
    pairs = [*PAIRS, *((name, None) for name in SINGLES), (None, None)]
    for stem, snapshot in snapshots:
        if snapshot.get("loadout"):
            snapshot["loadout"] = dict(APPLIED)
        other = next(c["champion_id"] for c in snapshot["champions"] if c["champion_id"] != 12)
        for champion_id in (12, other, 999_999):
            for general, duel in pairs:
                pages = {None: _page(general)}
                versus = snapshot.get("versus")
                if versus:
                    pages[versus] = _page(duel)

                def fake_get(_champion: str, _lane: Any, opponent: Any = None) -> Any:
                    return pages.get(opponent)

                with mock.patch.object(onetricks, "get_page", fake_get):
                    plan = draft_loadout.plan(snapshot, champion_id, styles)
                    pages_view = draft_loadout.pages(snapshot, champion_id, styles)
                yield {
                    "op": "loadout",
                    "name": f"{stem}_{champion_id}_{general}_{duel}",
                    "snapshot": stem,
                    "champion_id": champion_id,
                    "general": general,
                    "duel": duel,
                    "loadout": snapshot.get("loadout"),
                }, {"plan": plan, "pages": pages_view}


def _plan_dict(plan: Optional[GamePlan]) -> Optional[dict[str, Any]]:
    if plan is None:
        return None
    return {**asdict(plan), "inherited": sorted(plan.inherited)}


def _sheet_rows() -> list[dict[str, Any]]:
    """Fiches du champion 5 au poste top : la fiche champion, deux matchups (complet, partiel)."""
    base = {
        "identity": "Combattant",
        "power_spikes": "6 et 11",
        "prio_1": "moi",
        "prio_2": "egal",
        "prio_note": "Prio de base",
        "wave_plan": "freeze",
        "threats": "Gank jungle",
        "mid_game": "Split",
        "source": "perso",
    }
    full = {
        **{name: f"Matchup {name}" for name in FIELDS if not name.startswith(("prio", "wave"))},
        "prio_1": "lui",
        "prio_2": "moi",
        "prio_3": "egal",
        "wave_plan": "crash_3",
    }
    partial = {"identity": "Ignoré", "prio_3": "lui", "threats": "Slow push"}
    return [
        {"champion": 5, "role": "top", "opponent": 0, **base},
        {"champion": 5, "role": "top", "opponent": 7, **full},
        {"champion": 5, "role": "top", "opponent": 8, **partial},
        {"champion": 6, "role": "top", "opponent": 9, "prio_1": "moi", "wave_plan": "slow_push"},
        {"champion": 5, "role": "jungle", "opponent": 0, "identity": "Autre poste"},
    ]


def insert_plans(conn: sqlite3.Connection, rows: list[dict[str, Any]]) -> None:
    """Écrit des fiches dans `game_plans` (table créée par `make_plans_table`)."""
    for row in rows:
        values = {name: row.get(name) for name in FIELDS}
        conn.execute(
            "INSERT INTO game_plans (champion, role, opponent, identity, power_spikes, prio_1, "
            "prio_2, prio_3, prio_note, wave_plan, wave_note, threats, mid_game, source, "
            "updated_utc) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            (row["champion"], row["role"], row["opponent"], *values.values(), "2026-01-01"),
        )
    conn.commit()


def _table(rows: list[dict[str, Any]]) -> sqlite3.Connection:
    conn = sqlite3.connect(":memory:")
    make_plans_table(conn)
    insert_plans(conn, rows)
    return conn


INDICES = [
    {"metric": "cs_5", "label": "CS à 5 min", "value": 4.2, "n_me": 12345, "n_them": 987},
    {
        "metric": "kills_6",
        "label": "Kills en lane avant 6 min",
        "value": -0.037,
        "n_me": 50,
        "n_them": 1000000,
    },
    {"metric": "xp_3", "label": "XP à 3 min", "value": 0.0, "n_me": 3, "n_them": 4},
]
NAMES = {5: "Cho'Gath", 7: "Darius", 8: "Fiora", 6: "Urgot", 9: "Garen"}


def _sheet_cases() -> Iterable[tuple[Any, ...]]:
    rows = _sheet_rows()
    conn = _table(rows)
    duels = (None, "onetricks_teemo_top_vs_darius", "onetricks_tabs_teemo_top_vs_darius")
    scenarios = (
        ("matchup_complet", 5, "top", 7),
        ("matchup_partiel", 5, "top", 8),
        ("fiche_champion_seule", 5, "top", None),
        ("matchup_sans_fiche_champion", 6, "top", 9),
        ("matchup_inconnu", 5, "top", 99),
        ("poste_sans_fiche", 5, "middle", 7),
        ("aucune_fiche", 77, "top", 7),
    )
    for name, champion, role, opponent in scenarios:
        plan = resolve(conn, champion, role, opponent)
        yield {
            "op": "resolve",
            "name": name,
            "rows": rows,
            "champion": champion,
            "role": role,
            "opponent": opponent,
        }, _plan_dict(plan)
        for duel_name in duels:
            for indices in ([], INDICES):
                page = _page(duel_name)
                summary = read(page) if page else None
                yield {
                    "op": "sheet",
                    "name": f"{name}_{duel_name}_{len(indices)}",
                    "rows": rows,
                    "champion": champion,
                    "role": role,
                    "opponent": opponent,
                    "indices": indices,
                    "names": {str(key): value for key, value in NAMES.items()},
                    "duel": duel_name,
                }, plan_view(
                    plan,
                    indices,
                    NAMES,
                    champion=champion,
                    opponent=opponent,
                    duel=asdict(summary) if summary else None,
                )


def cases(_conn: object) -> Iterable[tuple[Any, ...]]:
    """Sonde `client_loadout` : voir l'en-tête du fichier."""
    styles = tree_from_lcu()
    yield {"op": "runes", "name": "arbres"}, draft_loadout.runes_payload(styles)
    yield {"op": "runes", "name": "sans_arbres"}, draft_loadout.runes_payload([])
    yield from _normalize_cases()
    yield from _loadout_cases()
    yield from _sheet_cases()
