"""Sonde `client_plans` : les écrans Stratégies et Plans de jeu du client (SPEC-68 §4, tâche 370).

Stratégies : `strategies_view` et `edit` de `src/client/strategies.py`, avec la logique de la route
`/strategies/{action}` de `app.py` (note du refus, stratégie ouverte, commande `strategy` du Live Coach), sur
des préférences écrites dans un dossier temporaire. Un cas donne `active` (la stratégie active, brute) et
`custom` (les stratégies perso), puis `selected` et `notice` (vue) ou `action`, `name` et `form` (édition) ;
la sortie est `{"view": strategies_view, "reload": le Live Coach recharge-t-il}`.

Plans de jeu : `page_view`, `_card`, `_shaped` de `src/client/game_plans.py` et `save_plan`, `delete_plan`
de `src/repositories/game_plans.py`, avec la logique des routes `/plans`, `POST /plans` et
`/plans/supprimer`, sur une base en mémoire et les pools et préférences de `client_pool`. Un cas donne les
champions, les matchups (`[champion, adversaire, poste, pickrate]`), les fiches, les indices, les pools
(`client_pool._state`) et le poste mémorisé de la page Méta ; la sortie est celle de `PlansView`
(`{"role", "lanes", "cards"}`), `{"card": PlanCard ou None, "plans"}` pour une saisie et
`{"refused", "plans"}` pour une suppression, `plans` étant les fiches restantes.

Écarts de Rust, hors de la sonde : les stratégies perso sont rangées par nom en base (le Python garde l'ordre
de création), les cas nomment leurs copies pour que les deux ordres coïncident ; un champion de pool ou un adversaire absent
de la base n'a pas d'identifiant en Rust (clé étrangère) et ne se sème pas ; ses cartes ne s'écrivent pas pour un poste
inconnu côté Python (la base en retard n'existe pas en Rust : pas de cas). `ls-app/tests/parity_plans.rs`
rejoue les cas.
"""

import contextlib
import json
import shutil
import sqlite3
import tempfile
from pathlib import Path
from typing import Any, Iterable, Iterator, Optional
from unittest import mock

from scripts.parity import client_loadout, client_pool
from src import user_prefs
from src.analysis.lane_indices import expected, load_indices
from src.client import game_plans, strategies
from src.client.draft_actions import Refusal
from src.client.pools import role_pool
from src.config_constants import scraping_config
from src.repositories.game_plans import FIELDS, GamePlan, delete_plan, get_plan, save_plan
from tests.support_game_plans import make_plans_table

ROOT = Path(__file__).resolve().parents[2]

# --- Stratégies ---


@contextlib.contextmanager
def _prefs(case: dict[str, Any]) -> Iterator[None]:
    """Les préférences du cas, dans un dossier temporaire : jamais `user_prefs.json` de la racine."""
    with tempfile.TemporaryDirectory(prefix="leaguestats-strategies-probe-") as tmp:
        path = Path(tmp) / user_prefs.PREFS_FILENAME
        path.write_text(
            json.dumps({"active_strategy": case["active"], "strategies": case["custom"]}),
            encoding="utf-8",
        )
        with mock.patch.object(
            user_prefs, "get_user_data_path", lambda name: str(Path(tmp) / name)
        ):
            yield


def strategies_of(case: dict[str, Any]) -> dict[str, Any]:
    """`{"view", "reload"}` d'un cas de vue ou d'édition de stratégies."""
    with _prefs(case):
        if case["op"] == "view":
            return {
                "view": strategies.strategies_view(case["selected"], case["notice"]),
                "reload": False,
            }
        action, name, form = case["action"], case["name"], case["form"]
        was_active = strategies.active_name()
        reload = False
        try:
            notice, selected = strategies.edit(action, name, form)
        except Refusal as refusal:
            notice, selected = str(refusal), name
        else:
            reload = action == "actif" or (
                action in ("modifier", "supprimer") and was_active.casefold() == name.casefold()
            )
        return {"view": strategies.strategies_view(selected, notice), "reload": reload}


def _custom(name: str, **changes: Any) -> dict[str, Any]:
    """Une stratégie perso."""
    return {
        "name": name,
        "force": 1.5,
        "duel": 2.0,
        "other": 0.5,
        "synergy": 0.0,
        "mastery": 1.0,
        "search": False,
        **changes,
    }


ALPHA = _custom("Alpha")
BETA = _custom("Beta", force=0.25, synergy=1.0, search=True)
GOOD = {"force": "1", "duel": "2.5", "other": "0", "synergy": "0.25", "mastery": "3"}


def _strategy_cases() -> Iterable[dict[str, Any]]:
    """Les cas de vue et d'édition des stratégies."""
    base = {"active": "Alpha", "custom": [ALPHA]}
    for label, state, selected, notice in (
        ("active", base, None, None),
        ("ouverte", base, "Complet", "Une note"),
        ("sans_casse", base, "simple", None),
        ("perso", base, "alpha", None),
        ("arbre", base, "Arbre", None),
        ("inconnue", base, "Absente", None),
        ("vide", base, "", None),
        ("sans_reglage", {"active": None, "custom": []}, None, None),
        ("active_inconnue", {"active": "Absente", "custom": [ALPHA]}, None, None),
        ("active_sans_casse", {"active": "complet", "custom": [ALPHA, BETA]}, "Beta", None),
        ("deux_perso", {"active": "Beta", "custom": [ALPHA, BETA]}, None, None),
    ):
        yield {
            "label": f"vue {label}",
            "op": "view",
            **state,
            "selected": selected,
            "notice": notice,
        }

    def edit(
        label: str, action: str, name: str, form: Optional[dict[str, str]] = None, **state: Any
    ):
        return {
            "label": f"{action} {name} {label}".strip(),
            "op": "edit",
            **{**base, **state},
            "action": action,
            "name": name,
            "form": form or {},
        }

    yield edit("", "actif", "Simple")
    yield edit("casse", "actif", "alpha")
    yield edit("", "actif", "Arbre", active=None)
    yield edit("", "actif", "Absente")
    yield edit("", "dupliquer", "Complet", {"nom": "  Gamma "})
    yield edit("", "dupliquer", "alpha", {"nom": "Zeta"})
    yield edit("arbre", "dupliquer", "Arbre", {"nom": "Gamma"})
    yield edit("absente", "dupliquer", "Absente", {"nom": "Gamma"})
    yield edit("sans nom", "dupliquer", "Simple")
    yield edit("vide", "dupliquer", "Simple", {"nom": "   "})
    yield edit("long", "dupliquer", "Simple", {"nom": "x" * 15})
    yield edit("quatorze", "dupliquer", "Simple", {"nom": "x" * 14})
    yield edit("systeme", "dupliquer", "Simple", {"nom": "COMPLET"})
    yield edit("pris", "dupliquer", "Simple", {"nom": "alpha"})
    yield edit("plein", "dupliquer", "Simple", {"nom": "Gamma"}, custom=[ALPHA, BETA])
    yield edit("", "modifier", "Alpha", GOOD)
    yield edit("anticipation", "modifier", "Alpha", {**GOOD, "search": "1"})
    yield edit("autre active", "modifier", "Alpha", GOOD, active="Beta", custom=[ALPHA, BETA])
    yield edit("casse", "modifier", "ALPHA", GOOD)
    yield edit("systeme", "modifier", "Simple", GOOD)
    yield edit("absente", "modifier", "Absente", GOOD)
    yield edit("sans poids", "modifier", "Alpha")
    yield edit("texte", "modifier", "Alpha", {**GOOD, "duel": "abc"})
    yield edit("vide", "modifier", "Alpha", {**GOOD, "force": ""})
    yield edit("espaces", "modifier", "Alpha", {**GOOD, "force": " 2 "})
    yield edit("trop haut", "modifier", "Alpha", {**GOOD, "mastery": "3.5"})
    yield edit("negatif", "modifier", "Alpha", {**GOOD, "other": "-0.25"})
    yield edit("nan", "modifier", "Alpha", {**GOOD, "synergy": "nan"})
    yield edit("infini apres", "modifier", "Alpha", {**GOOD, "duel": "inf", "mastery": "9"})
    yield edit("hors bornes avant", "modifier", "Alpha", {**GOOD, "force": "9", "duel": "inf"})
    yield edit("tout a zero", "modifier", "Alpha", dict.fromkeys(GOOD, "0"))
    yield edit("", "supprimer", "Alpha")
    yield edit("pas active", "supprimer", "Beta", custom=[ALPHA, BETA])
    yield edit("casse", "supprimer", "alpha", active="ALPHA")
    yield edit("autre active", "supprimer", "Alpha", active="Complet")
    yield edit("active inconnue", "supprimer", "Alpha", active="Absente")
    yield edit("systeme", "supprimer", "Counter")
    yield edit("absente", "supprimer", "Absente")
    yield edit("", "danse", "Alpha")
    yield edit("absente", "danse", "Absente")


# --- Plans de jeu ---

CHAMPIONS = [
    [1, "Ahri"],
    [2, "Annie"],
    [3, "Ashe"],
    [4, "Garen"],
    [5, "Jax"],
    [6, "Lux"],
    [7, "Nami"],
    [8, "Zed"],
]
MATCHUPS = [
    [1, 8, "middle", 9.0],
    [1, 2, "middle", 6.5],
    [1, 6, "middle", 4.0],
    [1, 5, "middle", 1.0],
    [8, 1, "middle", 9.0],
    [2, 1, "middle", 7.0],
    [6, 1, "middle", 5.0],
    [4, 5, "top", 5.0],
    [4, 8, "top", 2.0],
    [5, 4, "top", 3.0],
    [3, 7, "bottom", 6.0],
    [7, 3, "support", 6.0],
]
INDICES = {
    "games": {"middle": 120},
    "gain": {"middle": {"cs_5": 0.05, "kills_6": 0.005, "xp_3": 0.02}, "top": {"cs_5": 0.5}},
    "effects": {
        "middle": {
            "1": {"cs_5": [4.2, 12345], "kills_6": [0.5, 400], "xp_3": [-1.5, 9876]},
            "8": {"cs_5": [-0.3, 987], "kills_6": [0.1, 50], "xp_3": [2.25, 654]},
            "2": {"cs_5": [1.0, 20], "kills_6": [0.0, 20], "xp_3": [1.0, 20]},
        },
        "top": {"4": {"cs_5": [1.0, 5]}, "5": {"cs_5": [3.0, 7]}},
    },
}
PLANS = [
    {
        "champion": 1,
        "role": "middle",
        "opponent": 0,
        "identity": "Mage à burst",
        "power_spikes": "6 et 11",
        "prio_1": "moi",
        "prio_2": "egal",
        "prio_note": "Prio de base",
        "wave_plan": "freeze",
        "threats": "Gank jungle",
        "mid_game": "Split",
        "source": "perso",
    },
    {
        "champion": 1,
        "role": "middle",
        "opponent": 8,
        "identity": "Ignoré",
        "prio_1": "lui",
        "prio_3": "lui",
        "threats": "Zed all-in",
        "wave_plan": "crash_3",
    },
    {"champion": 1, "role": "middle", "opponent": 2, "prio_2": "moi"},
    {"champion": 8, "role": "middle", "opponent": 0, "identity": "Assassin"},
    {"champion": 4, "role": "top", "opponent": 0, "prio_1": "moi"},
    {"champion": 1, "role": "jungle", "opponent": 0, "identity": "Autre poste"},
]


def _pools(**changes: Any) -> dict[str, Any]:
    """Les pools du cas : « Mes mids » par défaut, « Mon top » au top, les pools système des matchups."""
    system: dict[str, list[str]] = {}
    names = dict((cid, name) for cid, name in CHAMPIONS)
    for champion, _enemy, lane, _pickrate in MATCHUPS:
        system.setdefault(lane, [])
        if names[champion] not in system[lane]:
            system[lane].append(names[champion])
    state = {
        "champions": [name for _, name in CHAMPIONS],
        "system": {lane: sorted(known) for lane, known in system.items()},
        "pools": [
            {"name": "Mes mids", "role": "mid", "champions": ["Zed", "Ahri"], "description": ""},
            {"name": "Mon top", "role": "custom", "champions": ["Jax", "Garen"], "description": ""},
        ],
        "active": "Mes mids",
        "by_role": {"top": "Mon top"},
    }
    return {**state, **changes}


def _state(**changes: Any) -> dict[str, Any]:
    """Un état de départ complet."""
    return {
        "champion_rows": CHAMPIONS,
        "matchups": MATCHUPS,
        "plans": PLANS,
        "indices": INDICES,
        "meta_lane": "middle",
        **_pools(),
        **changes,
    }


def _memory(case: dict[str, Any]) -> sqlite3.Connection:
    """La base du cas, en mémoire : champions, matchups, fiches, indices."""
    conn = sqlite3.connect(":memory:")
    conn.execute("CREATE TABLE champions (id INTEGER, key TEXT, name TEXT)")
    conn.execute(
        "CREATE TABLE matchups (champion INTEGER, enemy INTEGER, pickrate REAL, lane TEXT)"
    )
    conn.execute("CREATE TABLE db_meta (key TEXT, value TEXT)")
    conn.executemany(
        "INSERT INTO champions VALUES (?, ?, ?)",
        [(cid, name, name) for cid, name in case["champion_rows"]],
    )
    conn.executemany(
        "INSERT INTO matchups VALUES (?, ?, ?, ?)",
        [(champion, enemy, pickrate, lane) for champion, enemy, lane, pickrate in case["matchups"]],
    )
    conn.execute("INSERT INTO db_meta VALUES ('lane_indices', ?)", (json.dumps(case["indices"]),))
    make_plans_table(conn)
    client_loadout.insert_plans(conn, case["plans"])
    return conn


def _sheet(plan: GamePlan) -> dict[str, Any]:
    """Une fiche au format de `PlanSheet` (sans `inherited`)."""
    return {
        "champion": plan.champion,
        "role": plan.role,
        "opponent": plan.opponent,
        **{name: getattr(plan, name) for name in FIELDS},
    }


def _card(card: dict[str, Any], notice: Optional[str] = None) -> dict[str, Any]:
    """Une carte au format de `PlanCard` : la fiche saisie, la vue, le refus."""
    return {"own": _sheet(card["own"]), "v": card["v"], "notice": notice}


def _plans_left(conn: sqlite3.Connection) -> list[dict[str, Any]]:
    """Les fiches de la base, par champion, poste puis adversaire."""
    rows = conn.execute(
        "SELECT champion, role, opponent, " + ", ".join(FIELDS) + " FROM game_plans "
        "ORDER BY champion, role, opponent"
    ).fetchall()
    return [dict(zip(("champion", "role", "opponent", *FIELDS), row)) for row in rows]


def page_of(case: dict[str, Any]) -> dict[str, Any]:
    """`PlansView` d'un cas de page : le poste, le pool résolu, `page_view`."""
    conn = _memory(case)
    with client_pool.isolated({**case, "pools": case["pools"]}):
        user_prefs.save_meta_lane(case["meta_lane"])
        role = case["role"]
        lane = role if role in scraping_config.LANES else user_prefs.load_meta_lane()
        view = game_plans.page_view(conn, lane, role_pool(lane))
    return {
        "role": view["role"],
        "lanes": view["lanes"],
        "cards": [
            {
                "id": entry["id"],
                "name": entry["name"],
                "card": _card(entry["card"]),
                "matchups": [_card(card) for card in entry["matchups"]],
                "addable": entry["addable"],
            }
            for entry in view["cards"]
        ],
    }


def save_of(case: dict[str, Any]) -> dict[str, Any]:
    """`POST /plans` : la carte rendue (`None` : réajout d'un matchup déjà saisi) et les fiches restantes."""
    conn = _memory(case)
    sheet = case["sheet"]
    fields = {name: value for name, value in sheet.items() if value is not None}
    fields = {**fields, "champion": str(sheet["champion"]), "opponent": str(sheet["opponent"])}
    if case["add"]:
        fields["add"] = "1"
    plan = game_plans._plan_from_fields(fields)  # pylint: disable=protected-access
    indices = load_indices(conn)
    names = game_plans._names(conn)  # pylint: disable=protected-access
    if fields.get("add") and get_plan(conn, plan.champion, plan.role, plan.opponent):
        return {"card": None, "plans": _plans_left(conn)}
    try:
        save_plan(conn, plan)
    except ValueError as error:
        pair = expected(indices, plan.role, plan.champion, plan.opponent)
        card = game_plans._shaped(plan, plan, pair, names)  # pylint: disable=protected-access
        return {"card": _card(card, str(error)), "plans": _plans_left(conn)}
    card = game_plans._card(  # pylint: disable=protected-access
        conn, plan.champion, plan.role, plan.opponent, indices, names
    )
    return {"card": _card(card), "plans": _plans_left(conn)}


def delete_of(case: dict[str, Any]) -> dict[str, Any]:
    """`POST /plans/supprimer` : le refus (`None` si la fiche est supprimée) et les fiches restantes."""
    conn = _memory(case)
    if case["opponent"] <= 0:
        return {
            "refused": "La fiche champion ne se supprime pas : vide-la",
            "plans": _plans_left(conn),
        }
    delete_plan(conn, case["champion"], case["role"], case["opponent"])
    return {"refused": None, "plans": _plans_left(conn)}


def _sheet_input(
    champion: int, role: str, opponent: int, **fields: Optional[str]
) -> dict[str, Any]:
    """Une saisie : champion, poste, adversaire et rubriques (les absentes valent `None`)."""
    return {
        "champion": champion,
        "role": role,
        "opponent": opponent,
        **{name: fields.get(name) for name in FIELDS},
    }


def _plan_cases() -> Iterable[dict[str, Any]]:
    """Les cas de page, de saisie et de suppression."""
    for label, role, changes in (
        ("mid", "middle", {}),
        ("top", "top", {}),
        ("bottom_systeme", "bottom", {}),
        ("poste_memorise", None, {"meta_lane": "top"}),
        ("poste_inconnu", "mid", {"meta_lane": "middle"}),
        ("sans_fiches", "middle", {"plans": [], "indices": {}}),
        ("sans_pool", "middle", {"pools": [], "active": None, "by_role": {}}),
    ):
        yield {"label": f"page {label}", "op": "page", "role": role, **_state(**changes)}

    def save(
        label: str, sheet: dict[str, Any], add: bool = False, **changes: Any
    ) -> dict[str, Any]:
        return {
            "label": f"saisie {label}",
            "op": "save",
            "sheet": sheet,
            "add": add,
            **_state(**changes),
        }

    yield save("fiche champion", _sheet_input(8, "middle", 0, identity="Lame de l'ombre"))
    yield save("remplace", _sheet_input(1, "middle", 0, identity="Seul reste", prio_1="lui"))
    yield save("vide la fiche", _sheet_input(1, "middle", 0, identity="  ", threats=""))
    yield save(
        "nettoyee", _sheet_input(1, "middle", 8, threats="  Gank  ", mid_game="", source=" x ")
    )
    yield save("matchup herite", _sheet_input(1, "middle", 6, prio_3="lui"))
    yield save("ajout", _sheet_input(1, "middle", 6), add=True)
    yield save("ajout hors pool", _sheet_input(3, "bottom", 7), add=True)
    yield save("reajout", _sheet_input(1, "middle", 8, threats="écrasée ?"), add=True)
    yield save("reajout champion", _sheet_input(1, "middle", 0), add=True)
    yield save("sans fiche champion", _sheet_input(5, "top", 4, prio_1="moi"))
    yield save("champion inconnu", _sheet_input(99, "middle", 0, identity="?"))
    yield save("poste refuse", _sheet_input(1, "mid", 0, identity="  tel quel  "))
    yield save("prio refusee", _sheet_input(1, "middle", 8, prio_2="nous", threats="Gank"))
    yield save("vagues refusees", _sheet_input(1, "middle", 0, wave_plan="danse"))
    yield save("prio refusee avant vagues", _sheet_input(1, "middle", 2, prio_3="x", wave_plan="y"))

    def delete(label: str, champion: int, role: str, opponent: int) -> dict[str, Any]:
        return {
            "label": f"suppression {label}",
            "op": "delete",
            "champion": champion,
            "role": role,
            "opponent": opponent,
            **_state(),
        }

    yield delete("matchup", 1, "middle", 8)
    yield delete("absente", 1, "middle", 6)
    yield delete("autre poste", 1, "jungle", 8)
    yield delete("champion", 1, "middle", 0)
    yield delete("negatif", 1, "middle", -3)


def cases(_conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `client_plans` : voir l'en-tête du fichier."""
    for case in _strategy_cases():
        yield case, strategies_of(case)
    for case in _plan_cases():
        op = case["op"]
        yield case, {"page": page_of, "save": save_of, "delete": delete_of}[op](case)


# --- Démo (`demo_views.py`) ---

DEMO_ROLE = "top"
DEMO_CUSTOM = [
    {
        "name": "Counter+",
        "force": 0.5,
        "duel": 3.0,
        "other": 1.0,
        "synergy": 0.0,
        "mastery": 0.5,
        "search": False,
    },
    {
        "name": "Équilibre",
        "force": 1.0,
        "duel": 1.0,
        "other": 1.0,
        "synergy": 0.5,
        "mastery": 1.5,
        "search": True,
    },
]
DEMO_ACTIVE = "Équilibre"
DEMO_ENEMIES = 2  # adversaires du pool de la démo qui ont une fiche de matchup


def demo_strategies() -> None:
    """Les stratégies de la démo, dans les préférences du dossier isolé de `demo_views.py`."""
    user_prefs.save_strategies([strategies.strategy_from_dict(raw) for raw in DEMO_CUSTOM])
    user_prefs.save_active_strategy(DEMO_ACTIVE)


def demo_database(database: Path) -> Path:
    """Une copie de la base de la démo avec des fiches de plan pour les champions du pool de la démo : une
    fiche de champion pour chacun, et des matchups contre ses adversaires les plus joués au top."""
    planned = database.with_name("demo-game-plans.db")
    shutil.copyfile(database, planned)
    conn = sqlite3.connect(planned)
    make_plans_table(conn)
    ids = dict(conn.execute("SELECT name, id FROM champions"))
    rows: list[dict[str, Any]] = []
    for position, name in enumerate(client_pool.DEMO_CHAMPIONS):
        if name not in ids:
            continue
        champion = ids[name]
        rows.append(
            {
                "champion": champion,
                "role": DEMO_ROLE,
                "opponent": 0,
                "identity": f"{name} : combattant de lane",
                "power_spikes": "Niveau 6, premier objet",
                "prio_1": ("moi", "egal", "lui")[position % 3],
                "wave_plan": ("freeze", "slow_push", "crash_3")[position % 3],
                "threats": "Les ganks de la jungle adverse",
                "mid_game": "Séparer l'équipe adverse",
                "source": "perso",
            }
        )
        enemies = conn.execute(
            "SELECT enemy FROM matchups WHERE champion = ? AND lane = ? ORDER BY pickrate DESC LIMIT ?",
            (champion, DEMO_ROLE, DEMO_ENEMIES),
        ).fetchall()
        for index, (enemy,) in enumerate(enemies):
            rows.append(
                {
                    "champion": champion,
                    "role": DEMO_ROLE,
                    "opponent": enemy,
                    "prio_1": ("lui", "moi")[index % 2],
                    "prio_note": "Prio au niveau 3",
                    "threats": "Surveiller le premier retour en base",
                }
            )
    client_loadout.insert_plans(conn, rows)
    conn.close()
    return planned


def demo_commands(scene: str, database: Path, _now: str) -> dict[str, Any]:
    """Les commandes de la scène : l'écran Stratégies, ou l'écran Plans de jeu du top sur la base de la démo,
    comme les routes `/strategies` et `/plans`."""
    if scene == "strategies":
        demo_strategies()
        return {"strategies_view": strategies.strategies_view(None)}
    client_pool.demo_setup(database)
    planned = demo_database(database)
    conn = sqlite3.connect(planned)
    try:
        view = game_plans.page_view(conn, DEMO_ROLE, role_pool(DEMO_ROLE))
    finally:
        conn.close()
    return {
        "plans_view": {
            "role": view["role"],
            "lanes": view["lanes"],
            "cards": [
                {
                    "id": entry["id"],
                    "name": entry["name"],
                    "card": _card(entry["card"]),
                    "matchups": [_card(card) for card in entry["matchups"]],
                    "addable": entry["addable"],
                }
                for entry in view["cards"]
            ],
        }
    }
