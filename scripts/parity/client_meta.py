"""Sonde `client_meta` : l'écran Méta du poste du client (SPEC-68 §4, tâche 369 b).

`meta_view` de `src/client/meta_poste.py` et `aside_view` de `pool_swipe.py` pour la page et son panneau,
avec la logique des routes `/meta`, `/meta/generer`, `/meta/creer`, `/meta/exclure`, `/meta/prendre` et
`/meta/passer` de `app.py` (écritures, bans effacés, commande `pool` du Live Coach), sur `parity.db` en
lecture seule. Les pools, les préférences (exclusions, cartes passées, poste mémorisé) et les pools
système de chaque cas sont écrits dans un dossier temporaire, comme `client_pool.py` ; la date des pools
générés est fixée.

Entrée d'un cas : `db` (`parity`, ou `deux` : `parity.db` et une sauvegarde au signal inversé, d'où deux
scrapes distincts pour le mode moyenne), `scrapes` (fin de chaque scrape, la base d'abord, en ms), `system`
(champions de chaque poste, d'où les pools « All <poste> Champions »), `pools`, `active`, `by_role`,
`exclusions`, `passes` (valables pour la version courante des données), `meta_lane` (poste mémorisé), puis
`op` : `view` (poste demandé), `aside`, `generate`, `create`, `exclude`, `take`,
`pass`. La sortie est `{"view" ou "aside", "reload", "after"}` : la page ou le panneau, si le Live Coach
recharge son pool, et l'état écrit (pools de l'utilisateur, pools par poste, pool par défaut, exclusions,
cartes passées, poste mémorisé).

Écarts de Rust, hors de la sonde : l'ordre des champions exclus est alphabétique (le Python garde l'ordre
d'ajout, la base Rust aucun) ; une carte à passer pour un champion inconnu de la base est refusée (le
Python écrit n'importe quel texte) ; les champions du pool se comparent par identifiant, non par nom ;
l'`alpha` entier 0 d'une case sans signal est normalisé en flottant ; la version des données est la fin
du dernier scrape, non `last_scrape_utc` ; les K du shrink d'une archive sont ceux de la base courante.
`rust/crates/ls-app/tests/parity_meta.rs` rejoue les cas.
"""

import contextlib
import io
import json
import shutil
import sqlite3
import tempfile
from datetime import date, datetime, timedelta, timezone
from pathlib import Path
from types import SimpleNamespace
from typing import Any, Iterable, Iterator, Optional
from unittest import mock

from src import pool_manager, user_prefs
from src.analysis.blindability import compute_blindability
from src.analysis.pick_order import pick_order
from src.client import pool_swipe
from src.client.db import read_only
from src.client.draft_actions import Refusal
from src.client.draft_view import Champions
from src.client.meta_poste import meta_view
from src.client.pool_swipe import (
    accept as accept_swipe,
    aside_view,
    create_generated,
    exclude as exclude_champion,
    pass_card,
    require_generated,
)
from src.client.pools import active_pool_name, role_pool
from src.config_constants import scraping_config
from src.pool_manager import PoolManager
from src.user_prefs import (
    load_meta_lane,
    load_pool_exclusions,
    load_swipe_passes,
    load_user_prefs,
    save_meta_lane,
    save_role_pool,
)

from scripts.parity import client_pool

PARITY_DB = client_pool.PARITY_DB
PY_ROLE = client_pool.PY_ROLE
# Les champions des pools de la sonde, sur `parity.db` (`pools.json`, noms de la base).
TOP = ["Ambessa", "Yorick", "Olaf"]
MID = ["Ahri", "Vex", "Lissandra"]
# La date des pools générés, fixée : les cas ne dépendent pas du jour de la sonde.
TODAY = date(2026, 11, 26)
BACKUP_NAME = "db.backup-20261101T000000Z.db"
OLD_SCRAPE = "2026-11-01T10:00:00+00:00"
EPOCH = datetime(1970, 1, 1, tzinfo=timezone.utc)


class _Today(date):
    """`date.today()` fixé à `TODAY`."""

    @classmethod
    def today(cls) -> date:  # type: ignore[override]
        return TODAY


def _ms(text: str) -> int:
    """Instant ISO en ms depuis l'époque Unix (UTC), tronqué à la milliseconde."""
    moment = datetime.fromisoformat(text)
    return (moment - EPOCH) // timedelta(milliseconds=1)


def _scrape_utc(path: Path) -> str:
    """`db_meta.last_scrape_utc` de la base."""
    connection = sqlite3.connect(f"{path.resolve().as_uri()}?mode=ro", uri=True)
    try:
        return connection.execute(
            "SELECT value FROM db_meta WHERE key = 'last_scrape_utc'"
        ).fetchone()[0]
    finally:
        connection.close()


def _two_scrapes(root: Path) -> Path:
    """Un dossier avec la base et une sauvegarde au signal inversé, de fin 2026-11-01."""
    base = root / "db.db"
    shutil.copyfile(PARITY_DB, base)
    backup = root / BACKUP_NAME
    shutil.copyfile(PARITY_DB, backup)
    connection = sqlite3.connect(backup)
    try:
        for table in ("matchups", "synergies"):
            connection.execute(f"UPDATE {table} SET delta1 = -delta1, delta2 = -delta2")
        connection.execute(
            "UPDATE db_meta SET value = ? WHERE key = 'last_scrape_utc'", (OLD_SCRAPE,)
        )
        connection.commit()
    finally:
        connection.close()
    return base


def _prefs_text(case: dict[str, Any], version: str) -> str:
    """`user_prefs.json` : les clés du Live Coach, le pool par défaut, les pools par poste, les exclusions,
    les cartes passées de la version courante et le poste mémorisé."""
    data: dict[str, Any] = {
        "auto_hover": False,
        "auto_accept_queue": False,
        "auto_ban_hover": False,
        "pool_name": case["active"],
        "pools_by_role": case["by_role"],
        "pool_exclusions": case["exclusions"],
        "pool_swipe": {"version": version, "passed": case["passes"]},
    }
    if case["meta_lane"]:
        data["meta_lane"] = case["meta_lane"]
    return json.dumps(data)


@contextlib.contextmanager
def isolated(case: dict[str, Any], db_path: Path) -> Iterator[PoolManager]:
    """Un `PoolManager` sur l'état du cas, dans un dossier temporaire ; sans « Meta Picks »."""
    with tempfile.TemporaryDirectory(prefix="leaguestats-meta-probe-") as tmp:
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
        version = pool_swipe.data_version(db_path)
        (workdir / "user_prefs.json").write_text(_prefs_text(case, version), encoding="utf-8")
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
            stack.enter_context(mock.patch.object(pool_swipe, "date", _Today))
            pool_swipe._GENERATED.clear()  # pylint: disable=protected-access
            with contextlib.redirect_stdout(io.StringIO()):
                manager = PoolManager()
            manager.pools.pop("Meta Picks", None)
            yield manager
            pool_swipe._GENERATED.clear()  # pylint: disable=protected-access


def _champions(conn: sqlite3.Connection) -> Champions:
    """Les portraits des champions de `parity.db`."""
    rows = conn.execute("SELECT id, key, name FROM champions").fetchall()
    return Champions(
        SimpleNamespace(
            champions=lambda: [
                {"key": key, "id": ddragon, "name": name, "tags": []} for key, ddragon, name in rows
            ]
        )
    )


def _normalize(value: Any) -> Any:
    """Les `alpha` entiers du Python (case sans signal) en flottants : Rust n'a qu'un type."""
    if isinstance(value, dict):
        return {
            key: float(item) if key == "alpha" and isinstance(item, int) else _normalize(item)
            for key, item in value.items()
        }
    if isinstance(value, list):
        return [_normalize(item) for item in value]
    return value


def _after(manager_class: type, db_path: Path) -> dict[str, Any]:
    """L'état écrit : pools de l'utilisateur, pools par poste, pool par défaut, exclusions, cartes passées,
    poste mémorisé."""
    manager = manager_class()
    prefs = load_user_prefs()
    version = pool_swipe.data_version(db_path)
    passes = load_swipe_passes(version)
    return {
        "pools": {
            pool.name: list(pool.champions)
            for pool in manager.pools.values()
            if pool.created_by == "user"
        },
        "by_role": prefs.pools_by_role if prefs else {},
        "active": prefs.pool_name if prefs else None,
        "exclusions": {
            lane: sorted(names, key=str.casefold) for lane, names in load_pool_exclusions().items()
        },
        "passes": {lane: sorted(names, key=str.casefold) for lane, names in passes.items()},
        "meta_lane": load_meta_lane(),
    }


def _take(manager: PoolManager, db_path: Path, case: dict[str, Any]) -> tuple[str, bool]:
    """La route `/meta/prendre` : la note, et le rechargement du pool par le Live Coach."""
    reload = False
    try:
        notice, pool_name = accept_swipe(
            manager, db_path, case["poste"], case["entrant"], case["sortant"]
        )
        with contextlib.redirect_stdout(io.StringIO()):
            saved = manager.save_custom_pools(recalculate_bans=False)
        if not saved:
            raise Refusal("Pools non enregistrés")
    except Refusal as refusal:
        notice = str(refusal)
    else:
        # `forget_bans` efface les bans de `db_path` : sans effet ici, la base est en lecture seule.
        active = active_pool_name(manager)
        reload = bool(active) and active == pool_name
    return notice, reload


def _create(manager: PoolManager, db_path: Path, case: dict[str, Any]) -> str:
    """La route `/meta/creer`."""
    poste = case["poste"]
    try:
        name, notice = create_generated(manager, db_path, poste, case["taille"], case["mode"])
        with contextlib.redirect_stdout(io.StringIO()):
            saved = manager.save_custom_pools(recalculate_bans=False)
        if not saved:
            raise Refusal("Pools non enregistrés")
        if not save_role_pool(poste, name):
            raise Refusal("Préférences non enregistrées")
    except Refusal as refusal:
        notice = str(refusal)
    return notice


def view_of(conn: sqlite3.Connection, case: dict[str, Any], db_path: Path) -> dict[str, Any]:
    """`{"view" ou "aside", "reload", "after"}` d'un cas (voir l'en-tête)."""
    champions = _champions(conn)
    op = case["op"]
    reload = False
    with isolated(case, db_path) as manager:
        if op == "view":
            poste = case["poste"]
            if poste in scraping_config.LANES:
                save_meta_lane(poste)
                lane = poste
            else:
                lane = load_meta_lane()
            with read_only(db_path) as db:
                data = compute_blindability(db.connection)
            picks = pick_order(data.get("matchups", {}), data.get("synergies", {}))
            result = meta_view(data, champions, lane, role_pool(lane), picks)
            result["aside"] = aside_view(PoolManager(), db_path, lane, champions)
            out = {"view": result}
        else:
            poste = case["poste"]
            notice: Optional[str] = None
            taille, mode = case.get("taille"), case.get("mode")
            if op == "generate":
                try:
                    require_generated(db_path, poste, taille, mode)
                except Refusal as refusal:
                    notice = str(refusal)
            elif op == "create":
                notice = _create(manager, db_path, case)
            elif op == "exclude":
                try:
                    notice = exclude_champion(
                        db_path, poste, case["champion"], case["retirer"] == "1"
                    )
                except Refusal as refusal:
                    notice = str(refusal)
            elif op == "take":
                notice, reload = _take(manager, db_path, case)
                taille = mode = None
            elif op == "pass":
                try:
                    notice = pass_card(db_path, poste, case["entrant"])
                except Refusal as refusal:
                    notice = str(refusal)
                taille = mode = None
            elif op == "aside":
                notice = case["notice"]
            panel = aside_view(
                PoolManager() if op in ("take", "create") else manager,
                db_path,
                poste,
                champions,
                notice,
                size=taille,
                mode=mode,
            )
            out = {"aside": panel}
        after = _after(PoolManager, db_path)
    return _normalize({**out, "reload": reload, "after": after})


def _state(**changes: Any) -> dict[str, Any]:
    """Un état de départ : « Mon top » désigné au top, un pool vide pour les quatre autres postes (sans lui,
    ils prendraient le pool système, qui est toute la liste du poste)."""
    return {
        "db": "parity",
        "scrapes": [],
        "system": {},
        "pools": [
            {"name": "Mon top", "role": "top", "champions": TOP, "description": ""},
            {"name": "Vide", "role": "custom", "champions": [], "description": ""},
        ],
        "active": None,
        "by_role": {
            "top": "Mon top",
            "jungle": "Vide",
            "middle": "Vide",
            "bottom": "Vide",
            "support": "Vide",
        },
        "exclusions": {},
        "passes": {},
        "meta_lane": None,
        **changes,
    }


def _case(label: str, op: str, **fields: Any) -> dict[str, Any]:
    """Un cas : l'état de départ, puis les champs de l'opération (`poste` et les paramètres du formulaire)."""
    base: dict[str, Any] = {
        "poste": "top",
        "taille": "",
        "mode": "",
        "notice": None,
        "champion": "",
        "retirer": "0",
        "entrant": "",
        "sortant": "",
    }
    state = {key: fields.pop(key) for key in tuple(fields) if key in _state()}
    return {"label": label, "op": op, **_state(**state), **base, **fields}


def _cases() -> Iterable[dict[str, Any]]:
    """Les cas de la page, du panneau et de chaque action ; `take` et `pass` visent la première carte."""
    for lane in scraping_config.LANES:
        yield _case(f"page {lane}", "view", poste=lane)
    yield _case(
        "panneau pool système",
        "aside",
        poste="middle",
        pools=[],
        by_role={},
        system={"middle": ["Ahri", "Annie", "Lux"]},
        notice="Une note",
    )
    yield _case(
        "panneau réglages invalides",
        "aside",
        poste="mid",
        taille="9",
        mode="x",
        exclusions={"top": ["Teemo", "Zed"], "support": ["Lux"]},
        passes={"top": ["Garen"]},
    )
    yield _case("génération", "generate", taille="4", mode="actuel")
    yield _case("génération deux scrapes", "generate", db="deux", taille="3", mode="moyenne")
    yield _case("création", "create", taille="4", mode="actuel")
    yield _case(
        "création nom pris",
        "create",
        taille="4",
        mode="actuel",
        pools=[
            {
                "name": "TOP GÉNÉRÉ 2026-11-26",
                "role": "top",
                "champions": TOP,
                "description": "",
            }
        ],
        by_role={},
    )
    yield _case("exclusion", "exclude", poste="jungle", champion="  teemo ")
    yield _case(
        "exclusion rétablie",
        "exclude",
        poste="jungle",
        exclusions={"jungle": ["Teemo", "Zed"]},
        champion="TEEMO",
        retirer="1",
    )
    yield _case("exclusion champion inconnu", "exclude", poste="jungle", champion="Inconnu")
    yield _case("exclusion champion vide", "exclude", poste="jungle")
    yield _case("passer champion vide", "pass", poste="jungle")
    yield _case("prendre pool vide", "take", poste="jungle", entrant="Zed", sortant="Yorick")


def _with_card(case: dict[str, Any], aside: dict[str, Any]) -> dict[str, Any]:
    """Un cas `take` ou `pass` sur la première carte du panneau."""
    card = aside["card"]
    return {
        **case,
        "entrant": card["incoming"]["name"],
        "sortant": card["outgoing"]["name"],
    }


def _card_cases(conn: sqlite3.Connection, db_path: Path) -> Iterable[tuple[dict, dict]]:
    """Les cas `take` et `pass` sur la première carte, que le panneau du poste donne."""
    probe = _case("carte", "aside", poste="top")
    first = view_of(conn, probe, db_path)["aside"]
    if not first["card"]:
        raise RuntimeError("aucune carte au top sur parity.db : la sonde ne peut pas prendre")
    for case in (
        _case("prendre", "take", poste="top"),
        _case("prendre pool par défaut", "take", poste="top", active="Mon top"),
        _case("passer", "pass", poste="top"),
    ):
        case = _with_card(case, first)
        yield case, view_of(conn, case, db_path)


def cases(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `client_meta` : voir l'en-tête du fichier."""
    with tempfile.TemporaryDirectory(prefix="leaguestats-meta-two-") as tmp:
        two = _two_scrapes(Path(tmp))
        new = _ms(_scrape_utc(PARITY_DB))
        meta = dict(conn.execute("SELECT key, value FROM db_meta WHERE key LIKE 'shrink_k_%'"))
        k = [float(meta["shrink_k_matchup"]), float(meta["shrink_k_synergy"])]
        for case in _cases():
            path = two if case["db"] == "deux" else PARITY_DB
            case["scrapes"] = [new, _ms(OLD_SCRAPE)] if case["db"] == "deux" else [new]
            case["k"] = k
            yield case, view_of(conn, case, path)
        for case, output in _card_cases(conn, PARITY_DB):
            case["scrapes"] = [new]
            case["k"] = k
            yield case, output


def demo_prime(database: Path) -> None:
    """Calcule le pool généré de la démo (top, 5 champions, moyenne), que le panneau montre sans calcul."""
    pool_swipe._GENERATED.clear()  # pylint: disable=protected-access
    require_generated(database, "top", "5", "moyenne")


def demo_commands(_scene: str, database: Path, _now: str) -> dict[str, Any]:
    """La commande de la scène : la page du top avec son pool et un pool généré déjà calculé, comme la route
    `/meta` sur la base de la démo."""
    client_pool.demo_setup(database)
    connection = sqlite3.connect(f"{database.resolve().as_uri()}?mode=ro", uri=True)
    try:
        champions = _champions(connection)
    finally:
        connection.close()
    lane = "top"
    demo_prime(database)
    with read_only(database) as db:
        data = compute_blindability(db.connection)
    picks = pick_order(data.get("matchups", {}), data.get("synergies", {}))
    view = meta_view(data, champions, lane, role_pool(lane), picks)
    view["aside"] = aside_view(PoolManager(), database, lane, champions)
    return {"meta_view": _normalize(view)}
