"""Sonde `client_pool` : l'écran Pool du client (SPEC-68 §4, tâche 369 a).

`pools_view` de `src/client/pools.py` pour l'écran et `edit` pour ses actions (avec la logique de la route
`/pool/{action}` de `app.py` : écriture, bans effacés, commande `pool` du Live Coach), puis `tree_view` de
`pool_tree.py` pour l'arbre de décision, sur `parity.db` en lecture seule.

Aucune lecture de `champion_pools.json` ni de `user_prefs.json` de la racine : les pools et les
préférences de chaque cas sont écrits dans un dossier temporaire, les chemins de `pool_manager` et de
`user_prefs` y sont redirigés, et les pools système viennent de l'entrée (jamais de `data/db.db`).

Un cas de vue ou d'édition donne `champions` (les noms de la base), `system` (les champions de chaque
poste, d'où les pools « All <poste> Champions »), les pools de l'utilisateur, le pool par défaut, les pools
désignés par poste, puis `selected` et `notice` (vue) ou `action`, `name` et `arg` (édition). La sortie est
`{"view": pools_view, "reload": le Live Coach recharge-t-il son pool}`. Un cas d'arbre donne le pool, son
poste déclaré et les désignations ; la sortie est `{"t", "message"}` de `partials/pool_tree.html`.

Écarts de Rust, hors de la sonde : « Meta Picks » (pool système fixé dans `constants.py`) n'existe pas en
Rust, le cas le retire ; rendre actif ou désigner à un poste un pool système est refusé (ces deux réglages
pointent la table `pools`), aucun cas n'en fait. Les libellés de postes d'un pool suivent l'ordre des
postes en Rust, celui du fichier de préférences en Python : les cas désignent dans l'ordre des postes.
`rust/crates/ls-app/tests/parity_pool.rs` rejoue les cas.
"""

import contextlib
import io
import json
import sqlite3
import tempfile
from pathlib import Path
from types import SimpleNamespace
from typing import Any, Iterable, Iterator, Optional
from unittest import mock

from src import pool_manager, user_prefs
from src.client.draft_actions import Refusal
from src.client.draft_view import Champions
from src.client.pool_tree import pool_lane, tree_view
from src.client.pools import active_pool_name, edit, pools_view
from src.pool_manager import PoolManager

ROOT = Path(__file__).resolve().parents[2]
PARITY_DB = ROOT / "tests" / "fixtures" / "parity" / "parity.db"
LANES = ("top", "jungle", "middle", "bottom", "support")
# Rôle d'un pool en Python (`ChampionPool.role`) pour chaque poste.
PY_ROLE = {
    "top": "top",
    "jungle": "jungle",
    "middle": "mid",
    "bottom": "adc",
    "support": "support",
}
# Les champions de la base d'un cas de vue : peu, pour des cas compacts.
VIEW_NAMES = [
    "Ahri",
    "Annie",
    "Ashe",
    "Garen",
    "Jax",
    "Lux",
    "Nami",
    "Sejuani",
    "Teemo",
    "Zed",
]
VIEW_SYSTEM = {
    "top": ["Garen", "Jax", "Teemo"],
    "jungle": ["Sejuani", "Zed"],
    "middle": ["Ahri", "Annie", "Lux", "Zed"],
    "bottom": ["Ashe", "Lux"],
    "support": ["Lux", "Nami"],
}


def _names(conn: sqlite3.Connection) -> list[str]:
    """Les noms de la table `champions` de `parity.db`."""
    return [row[0] for row in conn.execute("SELECT name FROM champions ORDER BY name")]


def _prefs_text(active: Optional[str], by_role: dict[str, str]) -> str:
    """`user_prefs.json` : les trois clés du Live Coach, le pool par défaut et les pools par poste."""
    return json.dumps(
        {
            "auto_hover": False,
            "auto_accept_queue": False,
            "auto_ban_hover": False,
            "pool_name": active,
            "pools_by_role": by_role,
        }
    )


@contextlib.contextmanager
def isolated(case: dict[str, Any]) -> Iterator[PoolManager]:
    """Un `PoolManager` sur l'état du cas, dans un dossier temporaire : pools de l'utilisateur, préférences
    et pools système de l'entrée ; sans « Meta Picks »."""
    with tempfile.TemporaryDirectory(prefix="leaguestats-pool-probe-") as tmp:
        workdir = Path(tmp)
        custom = [
            {
                "name": pool["name"],
                "champions": pool["champions"],
                "description": pool.get("description", ""),
                "role": pool.get("role", "custom"),
                "created_by": "user",
                "tags": [],
            }
            for pool in case["pools"]
        ]
        (workdir / "champion_pools.json").write_text(
            json.dumps({"custom_pools": custom}), encoding="utf-8"
        )
        (workdir / "user_prefs.json").write_text(
            _prefs_text(case["active"], case["by_role"]), encoding="utf-8"
        )
        system = {PY_ROLE[lane]: names for lane, names in case["system"].items()}
        with contextlib.ExitStack() as stack:
            for module in (pool_manager, user_prefs):
                stack.enter_context(
                    mock.patch.object(module, "get_user_data_path", lambda n: str(workdir / n))
                )
            stack.enter_context(
                mock.patch.object(
                    pool_manager,
                    "get_legacy_pools_path",
                    lambda: str(workdir / "absent.json"),
                )
            )
            stack.enter_context(
                mock.patch.object(PoolManager, "_load_role_pools_from_db", lambda _self: system)
            )
            with contextlib.redirect_stdout(io.StringIO()):
                manager = PoolManager()
            manager.pools.pop("Meta Picks", None)
            yield manager


def view_of(case: dict[str, Any]) -> dict[str, Any]:
    """`{"view", "reload"}` d'un cas de vue ou d'édition (voir l'en-tête)."""
    with isolated(case) as manager:
        names = case["champions"]
        if case["op"] == "view":
            return {
                "view": pools_view(manager, case["selected"], names, case["notice"]),
                "reload": False,
            }
        action, name, arg = case["action"], case["name"], case["arg"]
        prefs_only = action in ("actif", "role")
        reload = False
        try:
            notice, selected = edit(manager, action, name, names, arg)
            with contextlib.redirect_stdout(io.StringIO()):
                saved = prefs_only or manager.save_custom_pools(recalculate_bans=False)
            if not saved:
                raise Refusal("Pools non enregistrés")
        except Refusal as refusal:
            notice, selected = str(refusal), name
        else:
            # La route dépose `pool <nom>` si le pool par défaut est celui de la requête, jamais pour un poste.
            active = active_pool_name(manager)
            reload = action != "role" and bool(active) and active == name
        return {"view": pools_view(manager, selected, names, notice), "reload": reload}


def _state(**changes: Any) -> dict[str, Any]:
    """Un état de départ : deux pools de l'utilisateur, l'un par défaut, l'autre désigné au top."""
    return {
        "champions": VIEW_NAMES,
        "system": VIEW_SYSTEM,
        "pools": [
            {
                "name": "Mes mids",
                "role": "mid",
                "champions": ["Zed", "Ahri"],
                "description": "",
            },
            {
                "name": "Mon top",
                "role": "custom",
                "champions": ["Garen", "Jax"],
                "description": "Pour les matchs de lane",
            },
        ],
        "active": "Mes mids",
        "by_role": {"top": "Mon top"},
        **changes,
    }


def _view_cases() -> Iterable[dict[str, Any]]:
    """Les cas de vue : pool ouvert, repli, pool système, état vide de réglages."""
    yield {"label": "defaut", "op": "view", **_state(), "selected": None, "notice": None}
    yield {
        "label": "pool_ouvert",
        "op": "view",
        **_state(),
        "selected": "Mon top",
        "notice": "Une note",
    }
    yield {
        "label": "pool_systeme",
        "op": "view",
        **_state(),
        "selected": "All Mid Champions",
        "notice": None,
    }
    yield {
        "label": "pool_inconnu",
        "op": "view",
        **_state(),
        "selected": "Absent",
        "notice": None,
    }
    yield {
        "label": "sans_reglages",
        "op": "view",
        **_state(pools=[], active=None, by_role={}),
        "selected": None,
        "notice": None,
    }
    yield {
        "label": "pool_par_defaut_inconnu",
        "op": "view",
        **_state(active="Absent"),
        "selected": None,
        "notice": None,
    }
    yield {
        "label": "pool_defaut_couvre_le_poste",
        "op": "view",
        **_state(by_role={}),
        "selected": "Mes mids",
        "notice": None,
    }
    yield {
        "label": "un_pool_deux_postes",
        "op": "view",
        **_state(by_role={"top": "Mon top", "jungle": "Mon top", "support": "Mes mids"}),
        "selected": "Mon top",
        "notice": None,
    }
    yield {
        "label": "un_champion",
        "op": "view",
        **_state(pools=[{"name": "Seul", "role": "custom", "champions": ["Lux"]}], by_role={}),
        "selected": "Seul",
        "notice": None,
    }


def _edit_cases() -> Iterable[dict[str, Any]]:
    """Les cas d'édition : chaque action, chaque refus, et la règle du rechargement."""
    steps = [
        ("creer", "", "  Neuf  "),
        ("creer", "", ""),
        ("creer", "", "Mes mids"),
        ("creer", "", "All Top Champions"),
        ("actif", "Mon top", ""),
        ("actif", "Mes mids", ""),
        ("actif", "Absent", ""),
        ("role", "Mon top", "middle"),
        ("role", "Mon top", "top"),
        ("role", "Mes mids", "jungle"),
        ("role", "Mon top", "mid"),
        ("role", "Absent", "top"),
        ("dupliquer", "Mon top", "Copie"),
        ("dupliquer", "Mes mids", "Mon top"),
        ("dupliquer", "Mes mids", " "),
        ("dupliquer", "All Mid Champions", "Copie du système"),
        ("dupliquer", "Absent", "Copie"),
        ("supprimer", "Mon top", ""),
        ("supprimer", "Mes mids", ""),
        ("supprimer", "All Mid Champions", ""),
        ("ajouter", "Mes mids", "lux"),
        ("ajouter", "Mes mids", "AHRI"),
        ("ajouter", "Mon top", "Teemo"),
        ("ajouter", "Mon top", "Inconnu"),
        ("ajouter", "All Mid Champions", "Lux"),
        ("retirer", "Mes mids", "zed"),
        ("retirer", "Mes mids", "Nami"),
        ("retirer", "Mon top", "jax"),
        ("retirer", "All Mid Champions", "Zed"),
        ("danse", "Mes mids", ""),
        ("danse", "All Mid Champions", ""),
    ]
    for action, name, arg in steps:
        yield {
            "label": f"{action} {name} {arg}".strip(),
            "op": "edit",
            **_state(),
            "action": action,
            "name": name,
            "arg": arg,
        }


def _tree_case(
    label: str,
    pool: dict[str, Any],
    k: list[float],
    by_role: Optional[dict[str, str]] = None,
) -> dict:
    """Un cas d'arbre : le pool, ses désignations, le pool ouvert et les K de shrink de `db_meta` (le Rust
    ne les lit pas : l'entrée les donne)."""
    return {
        "op": "tree",
        "label": label,
        "k": k,
        "pools": [pool],
        "by_role": by_role or {},
        "active": None,
        "system": {},
        "name": pool["name"],
    }


def tree_of(conn: sqlite3.Connection, case: dict[str, Any]) -> dict[str, Any]:
    """`{"t", "message"}` de `pool_tree_fragment` sur `parity.db`, portraits de ses champions."""
    rows = conn.execute("SELECT id, key, name FROM champions").fetchall()
    assets = SimpleNamespace(
        champions=lambda: [
            {"key": key, "id": ddragon, "name": name, "tags": []} for key, ddragon, name in rows
        ]
    )
    with isolated(case) as manager:
        pool = manager.get_pool(case["name"])
        lane = pool_lane(pool, PARITY_DB)
        tree = tree_view(PARITY_DB, lane, pool.champions, Champions(assets))
    if tree is None:
        message = (
            "Aucun poste pour ce pool"
            if lane is None
            else "Pool vide" if not pool.champions else "Base de données indisponible"
        )
        return {"t": None, "message": message}
    return {"t": tree, "message": None}


def _tree_cases(conn: sqlite3.Connection) -> Iterable[dict[str, Any]]:
    """Les cas d'arbre : pool de poste, sans poste (le poste dominant), désigné, vide, un seul champion."""
    pools = json.loads((PARITY_DB.parent / "pools.json").read_text(encoding="utf-8"))
    meta = dict(conn.execute("SELECT key, value FROM db_meta WHERE key LIKE 'shrink_k_%'"))
    k = [float(meta["shrink_k_matchup"]), float(meta["shrink_k_synergy"])]
    canonical = {name.lower(): name for name in _names(conn)}
    named = [[canonical[name.lower()] for name in pool] for pool in pools]
    top, support = named[0], named[1]
    user = lambda name, role, champions: {  # noqa: E731
        "name": name,
        "role": role,
        "champions": champions,
        "description": "",
    }
    yield _tree_case("poste_du_pool", user("Arbre top", "top", top), k)
    yield _tree_case("poste_dominant", user("Arbre sans poste", "custom", support), k)
    yield _tree_case(
        "poste_designe", user("Arbre désigné", "custom", top), k, {"top": "Arbre désigné"}
    )
    yield _tree_case("un_seul_champion", user("Seul", "mid", named[2][:1]), k)
    yield _tree_case("pool_vide", user("Vide", "top", []), k)
    yield _tree_case("pool_vide_sans_poste", user("Vide sans poste", "custom", []), k)


def cases(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `client_pool` : voir l'en-tête du fichier."""
    for case in (*_view_cases(), *_edit_cases()):
        yield case, view_of(case)
    for case in _tree_cases(conn):
        yield case, tree_of(conn, case)


# Les scènes de la démo (`demo_views.py`) : un pool personnalisé, désigné au poste, et son arbre.
DEMO_POOL = "Mon top"
DEMO_CHAMPIONS = ["Ambessa", "Yorick", "Olaf", "Kennen", "Riven"]


def _champion_rows(database: Path) -> list[tuple[Any, ...]]:
    """`(id, key, name)` de chaque champion de la base de la démo, en lecture seule."""
    connection = sqlite3.connect(f"{database.resolve().as_uri()}?mode=ro", uri=True)
    try:
        return connection.execute("SELECT id, key, name FROM champions ORDER BY name").fetchall()
    finally:
        connection.close()


def demo_setup(database: Path) -> list[str]:
    """Écrit le pool de la démo dans les pools et préférences du dossier isolé de `demo_views.py` : ses
    champions sont ceux de `pools.json` que la base connaît. Rend les noms des champions de la base.
    """
    names = [name for _, _, name in _champion_rows(database)]
    known = {name.lower(): name for name in names}
    manager = PoolManager()
    manager.create_pool(
        DEMO_POOL,
        [known[name.lower()] for name in DEMO_CHAMPIONS if name.lower() in known],
        "Mes champions du top",
        "top",
    )
    with contextlib.redirect_stdout(io.StringIO()):
        manager.save_custom_pools(recalculate_bans=False)
    user_prefs.save_pool_name(DEMO_POOL)
    user_prefs.save_role_pool("top", DEMO_POOL)
    return names


def demo_commands(_scene: str, database: Path, _now: str) -> dict[str, Any]:
    """Les commandes de la scène : l'écran Pool et l'arbre du pool ouvert, comme les routes `/pool` et
    `/pool/arbre` sur la base de la démo."""
    names = demo_setup(database)
    assets = SimpleNamespace(
        champions=lambda: [
            {"key": key, "id": ddragon, "name": name, "tags": []}
            for key, ddragon, name in _champion_rows(database)
        ]
    )
    manager = PoolManager()
    pool = manager.get_pool(DEMO_POOL)
    lane = pool_lane(pool, database)
    tree = tree_view(database, lane, pool.champions, Champions(assets))
    return {
        "pool_view": pools_view(manager, DEMO_POOL, names, None),
        "pool_tree": {"t": tree, "message": None},
    }
