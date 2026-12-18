"""Données `demo/` des écrans et capture du client Python (SPEC-67 §4.3, tâche 366 ; SPEC-68).

Les vues sont celles du client Python (`src/client`), sur la démo de `scripts/demo_client.py` (faux LCU,
scénario de `scripts/demo/`) et une COPIE de `tests/fixtures/parity/parity.db` : jamais `data/db.db`, ni
`data/`, ni `logs/`, ni le vrai client LoL. Pools, préférences et cache d'images vont dans un dossier
temporaire ; l'instant est fixé, Motion est en Réduit.

USAGE (depuis la racine) :
    python -m scripts.parity.demo_views --dump             # écrit rust/crates/ls-ui/demo/<scène>.json
    python -m scripts.parity.demo_views --serve draft-pick # sert la scène, écrit son URL, attend la
                                                           # fermeture de l'entrée standard

`--dump` : un fichier `{"commands": …, "events": …}` par scène, lu par `DemoBackend` (`ls-ui`), plus
`overlay`, copie d'`en-partie` (Rust seul : la fenêtre `tkinter` ne se capture pas). Les noms
de commandes (`draft_view`, `draft_grimoire`, `queue`, `found`, `ingame`) sont ceux du plan ; les vues
sont celles du Python telles quelles (`Markup` en texte), les tâches 362 à 364 les ajusteront.
`--serve` : le client Python lui-même, sur le faux LCU, pour la capture (`cargo xtask shots --python`).
"""

import argparse
import contextlib
import json
import shutil
import sqlite3
import sys
import tempfile
from dataclasses import asdict
from datetime import datetime
from pathlib import Path
from types import SimpleNamespace
from typing import Any, Callable, Dict, Iterator, List, Tuple
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

# pylint: disable=wrong-import-position
from scripts import demo_client as demo  # noqa: E402
from scripts.parity import (  # noqa: E402
    client_data,
    client_games,
    client_home,
    client_ingame,
    client_loadout,
    client_lol,
    client_meta,
    client_plans,
    client_pool,
    client_progress,
)
from src import pool_manager, user_prefs  # noqa: E402
from src.client import app as client_app  # noqa: E402
from src.client import draft_loadout  # noqa: E402
from src.client.assets import Assets  # noqa: E402
from src.client.db import read_only  # noqa: E402
from src.client.game_plans import _names, plan_view  # noqa: E402
from src.draft import final_analysis, loadout_import  # noqa: E402
from src.draft import loadout as onetricks  # noqa: E402
from src.draft.duel_summary import read as read_duel  # noqa: E402
from src.analysis.lane_indices import expected, load_indices  # noqa: E402
from src.repositories.game_plans import champion_id as id_of_name, resolve  # noqa: E402
from tests.support_game_plans import make_plans_table  # noqa: E402
from src.client.bus import EventBus  # noqa: E402
from src.client.draft_grimoire import grimoire_view  # noqa: E402
from src.client.draft_skins import SkinBook  # noqa: E402
from src.client.draft_view import stage_view  # noqa: E402
from src.client.en_partie import en_partie_view  # noqa: E402
from src.client.draft_view import Champions  # noqa: E402
from src.client.ingame import LiveGame  # noqa: E402
from src.client.lcu_proxy import LcuProxy  # noqa: E402
from src.client import found, lobby  # noqa: E402
from src.config_client import client_config  # noqa: E402
from src.draft.phase_tracker import kind_of  # noqa: E402
from src.lcu_client import LCUClient  # noqa: E402

# pylint: enable=wrong-import-position

PARITY = ROOT / "tests" / "fixtures" / "parity"
OUT = ROOT / "rust" / "crates" / "ls-ui" / "demo"
SCENES = (
    "accueil",
    "file",
    "trouvee",
    "draft-bans",
    "draft-pick",
    "draft-lock",
    "chargement",
    "en-partie",
    "fin",
)
GAME_SCENES = ("chargement", "en-partie", "fin")
HOME_CASE = (
    "un_axe"  # le cas de `client_home` dont la base sert l'accueil (un axe, une proposition)
)
DEMO_DDRAGON_VERSION = (
    "16.24.1"  # `DEMO_DDRAGON_VERSION` de `ls-domain` : mêmes images des deux côtés
)
MOTION = "reduit"
# Les écrans hors partie (SPEC-68) : scène -> (scène du faux LCU qui sert de base, route, commandes de la
# scène `(scène, base de données, instant) -> {commande: réponse}`). Chaque lot en ajoute.
SCREENS = {
    "donnees": ("accueil", "/donnees", client_data.demo_commands),
    "donnees-en-cours": ("accueil", "/donnees", client_data.demo_commands),
    "pool": ("accueil", "/pool", client_pool.demo_commands),
    "meta": ("accueil", "/meta", client_meta.demo_commands),
    "plans": ("accueil", "/plans", client_plans.demo_commands),
    "strategies": ("accueil", "/strategies", client_plans.demo_commands),
    "parties": ("accueil", "/parties", client_games.demo_commands),
    "partie": ("accueil", f"/parties/{client_games.DEMO_GAME}", client_games.demo_commands),
    "postgame": ("accueil", "/postgame", client_games.demo_commands),
    "rang": ("accueil", "/rang", client_progress.demo_commands),
    "progression": ("accueil", "/progression", client_progress.demo_commands),
    "calibrage": ("accueil", "/calibration", client_progress.demo_commands),
    "profil": ("accueil", "/profil", client_lol.demo_commands),
    "historique": ("accueil", "/historique", client_lol.demo_commands),
    "historique-partie": (
        "accueil",
        f"/historique/{client_lol.DEMO_GAME}",
        client_lol.demo_commands,
    ),
    "collection": ("accueil", "/collection", client_lol.demo_commands),
    "social": ("accueil", "/social", client_lol.demo_commands),
    # Le lobby en file (scène `file` du faux client), puis hors lobby ; le banc `/_motion` n'a pas de données.
    "lobby": ("file", "/lobby", client_lol.demo_commands),
    "lobby-choix": ("accueil", "/lobby", client_lol.demo_commands),
    "banc-motion": ("accueil", "/_motion", lambda _scene, _database, _now: {}),
}
# La file de la barre de titre se montre sur l'accueil (le scénario de `scripts/demo/` ouvre `/lobby`,
# écran de la phase 6b).
ROUTES = {"file": "/"}
HOME_SCENES = ("accueil", "file", "trouvee")
# Commandes de la coquille sans réponse (`api.rs`) : `null`.
SHELL_UNIT = (
    "set_motion",
    "minimize",
    "toggle_maximize",
    "close",
    "start_dragging",
    "start_resize_dragging",
)
# `--serve` : la partie simulée se joue en quelques secondes, pas en 25 minutes réelles.
FAST_FRAME_PERIOD_S = 0.25
FAST_POLL_S = 0.05
SERVE_WAIT_S = 60.0
# La colonne loadout (tâche 363) : les pages OneTricks sont des fixtures (jamais le réseau), les arbres de
# runes ceux du LCU relevé, et mon champion du `draft-lock` a une fiche de plan contre son vis-à-vis.
LOADOUT_PAGE = "onetricks_tabs_teemo_top"
LOADOUT_DUEL = "onetricks_tabs_teemo_top_vs_darius"
PLAN_CHAMPION = 36
PLAN_OPPONENT = 122
PLAN_ROWS = (
    {
        "champion": PLAN_CHAMPION,
        "role": "top",
        "opponent": 0,
        "identity": "Combattant de lane",
        "power_spikes": "Niveau 6, Cœur de la Montagne",
        "prio_1": "moi",
        "prio_2": "egal",
        "wave_plan": "freeze",
        "threats": "Les ganks de la jungle adverse",
        "mid_game": "Séparer l'équipe adverse",
        "source": "perso",
    },
    {"champion": PLAN_CHAMPION, "role": "top", "opponent": PLAN_OPPONENT, "prio_3": "lui"},
)


class _Idle:
    """Remplace `LiveGame` dans la démo du `--dump` : l'écran « En partie » y est rejoué à la main."""

    def __init__(self, *_args: Any, **_kwargs: Any) -> None:
        pass

    def start(self) -> None:
        """Ne fait rien."""

    def stop(self) -> None:
        """Ne fait rien."""


class _Clock(datetime):
    """`datetime` dont `now()` vaut toujours l'instant des données (`--serve`)."""

    instant = datetime(2026, 1, 1)

    @classmethod
    def now(cls, tz: Any = None) -> "_Clock":
        """L'instant fixé, dans `tz`."""
        return cls.instant.replace(tzinfo=tz)  # type: ignore[return-value]


def _champions(memory: sqlite3.Connection) -> List[List[Any]]:
    """Tous les champions de la base, `[clé, id Data Dragon, nom]` : chacun a un nom et un portrait."""
    renamed = {62: "Wukong", 200: "Bel'Veth", 888: "Renata Glasc"}
    rows = memory.execute("SELECT id, key, name FROM champions ORDER BY id").fetchall()
    return [[key, ddragon, renamed.get(key, name)] for key, ddragon, name in rows]


def build_database(workdir: Path) -> Tuple[Path, str, Dict[str, Any], List[List[Any]]]:
    """La base de la démo : `parity.db` et le cas `HOME_CASE` de la sonde `client_home` (parties
    analysées, axes, photos de rang). Renvoie son chemin, l'instant des données, la vue de l'accueil
    et les champions."""
    from scripts.parity import dump  # pylint: disable=import-outside-toplevel

    source = workdir / "parity.db"
    shutil.copyfile(PARITY / "parity.db", source)
    shutil.copyfile(PARITY / "winprob_model.json", workdir / "winprob_model.json")
    connection = sqlite3.connect(source)
    kept: List[sqlite3.Connection] = []
    real = client_home._memory  # pylint: disable=protected-access

    def memory(*args: Any) -> sqlite3.Connection:
        kept.append(real(*args))
        return kept[-1]

    with (
        mock.patch.object(client_home, "_memory", memory),
        mock.patch.object(client_home, "_champions", _champions),
    ):
        cases = dump._client_home_probe(connection)  # pylint: disable=protected-access
        for case_input, view, _ in cases:
            if case_input["name"] == HOME_CASE:
                break
        else:
            raise RuntimeError(f"cas {HOME_CASE} absent de la sonde client_home")
        cases.close()
    database = workdir / "demo.db"
    target = sqlite3.connect(database)
    kept[-1].commit()  # la sonde écrit sans valider : la copie attendrait indéfiniment
    kept[-1].backup(target)
    target.close()
    connection.close()
    return database, case_input["now"], view, case_input["champions"]


def _write(scene: str, commands: Dict[str, Any], phase: Dict[str, Any]) -> None:
    """Écrit `demo/<scène>.json` : octets UTF-8, clés triées, fins de ligne LF."""
    data = {"commands": commands, "events": {"phase": phase}}
    text = json.dumps(data, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / f"{scene}.json").write_bytes(text.encode("utf-8"))


def _status(phase: str) -> Dict[str, Any]:
    """Pastille de la barre de titre pour une phase gameflow (libellés de `config/client.rs`)."""
    kind = kind_of(phase)
    return {"kind": kind, "label": client_config.PHASE_LABELS[kind], "open": True}


# Taux de victoire des dix derniers matchs de chaque joueur de la draft (alliés puis ennemis, dans l'ordre
# des lignes) : ce que l'éclaireur du Python lit dans l'historique du faux LCU.
SCOUT_RATES = ((0.4, 0.5, 0.3, 0.6, 0.3), (0.6, 0.7, 0.9, 0.0, 0.5))
# La démo ouvre le client sur une partie déjà lancée depuis 1:30 (`INGAME_LATE_START_S`), comme la capture.
LATE_START_S = 90.0
CHECKED_POSTS = 10


def _scouts(analysis: Dict[str, Any], source: Any, ready: bool) -> Dict[str, Any]:
    """Les pastilles de forme : un joueur par champion de la draft ; `ready` faux pour les ennemis (lecture
    en cours, comme au chargement de la partie)."""
    champions = Champions(source)
    ids = {c["name"]: c["key"] for c in source.champions()}
    players: Dict[str, Any] = {}
    for side, team in enumerate(("ally", "enemy")):
        for row, line in zip(SCOUT_RATES[side], analysis["lines"]):
            known = champions.by_name(line[team]["name"])
            windows = {n: client_ingame.form(10, None, 0, row) for n in (5, 10, 20)}
            players[f"{team}-{known['name']}"] = client_ingame.player(
                ids[known["name"]],
                windows if ready or side == 0 else None,
                team=100 + 100 * side,
                ready=ready or side == 0,
            )
    return players


def _game_view(handle: Any, scene: str, assets: Any, analysis: Dict[str, Any]) -> Dict[str, Any]:
    """L'écran « En partie » : la partie simulée rejouée trame par trame (30 s de jeu), sans fil.

    Noms et objets sortent du cache Data Dragon de `data/client_assets` (hors ligne, comme le client) ; à
    défaut, les noms de la démo et pas d'objets. Éclaireur et vérification des postes y sont écrits comme
    le Live Coach les publie.
    """
    real = Assets(ROOT / client_config.ASSETS_DIR, fetch=lambda _url: None)
    with mock.patch.object(client_config, "DDRAGON_VERSION", DEMO_DDRAGON_VERSION):
        source = real if real.champions() else assets
        items = real.items()
    scenario = handle.fake.scenario
    template = json.loads(demo.ALLGAMEDATA_PATH.read_text(encoding="utf-8"))
    state = {"time": 0.0 if scene == "chargement" else LATE_START_S, "phase": "InProgress"}
    bus = EventBus()
    game = LiveGame(
        bus,
        lambda: state["phase"],
        fetch=lambda: demo.frame(state["time"], scenario["game"], template),
    )
    duration = float(scenario["game"]["duration_s"])
    last = 0.0 if scene == "chargement" else duration
    step = demo.demo_config.INGAME_FRAME_STEP_S
    while state["time"] <= last:
        game.tick()
        state["time"] += step
    if scene == "fin":
        state["phase"] = "EndOfGame"
        game.tick()
    if (
        scene != "chargement"
    ):  # `RealityCheck._confirm` : aucun écart, le constat à côté de l'analyse
        analysis = {
            **analysis,
            "reality": {
                "state": "ok",
                "checked": CHECKED_POSTS,
                "mismatches": [],
                "at": LATE_START_S,
            },
        }
    scouts = _scouts(analysis, source, ready=scene != "chargement")
    return en_partie_view(bus.latest("ingame"), analysis, items, Champions(source), scouts)


def _with_plans(database: Path) -> Path:
    """Une copie de la base de la démo avec les fiches de plan : seules les scènes de draft les montrent
    (les écrans de partie gardent leurs données de la tâche 364)."""
    planned = database.with_name("demo-plans.db")
    shutil.copyfile(database, planned)
    connection = sqlite3.connect(planned)
    make_plans_table(connection)
    client_loadout.insert_plans(connection, list(PLAN_ROWS))
    connection.close()
    return planned


@contextlib.contextmanager
def _offline_loadout() -> Iterator[None]:
    """Pages OneTricks et arbres de runes sans réseau, pour la colonne loadout du Python."""
    tree = client_loadout.tree_from_lcu()
    pages = {
        None: client_loadout._page(LOADOUT_PAGE),  # pylint: disable=protected-access
        "Darius": client_loadout._page(LOADOUT_DUEL),  # pylint: disable=protected-access
    }

    def get_page(_champion: str, _lane: Any, opponent: Any = None) -> Any:
        return pages.get(opponent)

    # Le Live Coach importe `get_page` par son nom : sans ces deux remplacements, sa build et son plan
    # viendraient du vrai site OneTricks, et les scènes changeraient d'une génération à l'autre.
    with (
        mock.patch.object(onetricks, "get_page", get_page),
        mock.patch.object(loadout_import, "get_page", get_page),
        mock.patch.object(final_analysis, "get_page", get_page),
        mock.patch.object(Assets, "rune_styles", lambda _self: tree),
    ):
        yield


def _loadout_commands(
    snapshot: Dict[str, Any], view: Dict[str, Any], database: Path
) -> Dict[str, Any]:
    """Les commandes de la colonne loadout : celles du Python, pour le champion que la scène montre."""
    state = view["state"]
    champion = state["locked_id"] or state["hover_id"] or (state["recs"] or [0])[0]
    styles = client_loadout.tree_from_lcu()
    commands: Dict[str, Any] = {
        "draft_runes": draft_loadout.runes_payload(styles),
        "draft_loadout": draft_loadout.plan(snapshot, champion, styles),
        "draft_loadout_pages": draft_loadout.pages(snapshot, champion, styles),
        "draft_loadout_manual": None,
        "draft_plan": None,
    }
    lane = snapshot.get("local_role")
    if not lane:
        return commands
    with read_only(str(database)) as db:  # comme la route `/draft/plan`
        conn = db.connection
        opponent = id_of_name(conn, snapshot.get("versus"))
        page = onetricks.get_page(
            next(
                (c["champion"] for c in snapshot["champions"] if c["champion_id"] == champion), ""
            ),
            lane,
            snapshot.get("versus"),
        )
        summary = read_duel(page) if page else None
        plan = plan_view(
            resolve(conn, champion, lane, opponent),
            (expected(load_indices(conn), lane, champion, opponent) if opponent else []),
            _names(conn),
            champion=champion,
            opponent=opponent,
            duel=asdict(summary) if summary else None,
        )
    if plan["champion"] and plan["rubrics"]:
        commands["draft_plan"] = plan
    return commands


def _scene_commands(
    scene: str, handle: Any, assets: Any, home: Dict[str, Any], proxy: LcuProxy, database: Path
) -> Dict[str, Any]:
    """Les commandes propres à la scène, sur l'état de la démo."""
    bus = handle.bus
    if scene in HOME_SCENES:  # la file et la partie trouvée se montrent sur l'accueil (route `/`)
        # Sans message d'écriture : l'accueil s'ouvre sans (comme `home_view` du Python), et le test de
        # `screens/home.rs` veut les trois vues d'axes égales.
        axes = {**home["axes"], "notice": None}
        commands = {"home": {**home, "axes": axes}, "goal_set": axes, "goal_drop": axes}
        if scene == "file":
            return {**commands, "queue": client_ingame.file_json(lobby.file_state(proxy))}
        if scene == "trouvee":
            return {**commands, "found": found.state(proxy)}
        return commands
    if scene in GAME_SCENES:
        view = _game_view(handle, scene, assets, bus.latest("game"))
        return {"ingame": client_ingame.ingame_json(view)}
    snapshot = bus.latest("draft")
    me = next((p for p in snapshot["allies"] if p["is_local"]), None)
    skins = SkinBook(proxy).skins(me["champion_id"]) if me and me["champion_id"] else None
    view = stage_view(snapshot, assets, intro=True, skins=skins)
    return {
        "draft_view": view,
        "draft_grimoire": grimoire_view(snapshot, assets),
        **_loadout_commands(snapshot, view, database),
    }


@contextlib.contextmanager
def _isolated(workdir: Path) -> Iterator[None]:
    """Pools, préférences (Motion en Réduit) et cache d'images sous `workdir`, jamais ceux de @pj35."""

    def user_path(name: str) -> str:
        return str(workdir / "user" / name)

    (workdir / "user").mkdir()
    (workdir / "user" / "user_prefs.json").write_text(json.dumps({"motion": MOTION}), "utf-8")
    with contextlib.ExitStack() as stack:
        for module in (pool_manager, user_prefs, client_app):
            stack.enter_context(mock.patch.object(module, "get_user_data_path", user_path))
        # L'ancien emplacement des pools (un cran au-dessus du dépôt) n'est jamais touché.
        stack.enter_context(
            mock.patch.object(
                pool_manager, "get_legacy_pools_path", lambda: user_path("absent.json")
            )
        )
        yield


def dump() -> None:
    """Écrit les neuf scènes, et `overlay` (Rust seul : la fenêtre `tkinter` ne se capture pas)."""
    with tempfile.TemporaryDirectory(
        prefix="leaguestats-demo-views-", ignore_cleanup_errors=True
    ) as tmp:
        workdir = Path(tmp)
        with _isolated(workdir):
            database, now, home, champions = build_database(workdir)
            assets = SimpleNamespace(
                champions=lambda: [
                    {"key": key, "id": ddragon, "name": name, "tags": []}
                    for key, ddragon, name in champions
                ],
            )
            no_server = mock.patch.object(
                demo.server, "start", lambda *a, **k: "http://127.0.0.1:0"
            )
            no_stop = mock.patch.object(demo.server, "stop", lambda: None)
            with no_server, no_stop, mock.patch.object(demo, "LiveGame", _Idle), _offline_loadout():
                planned = _with_plans(database)
                for scene in SCENES:
                    scene_db = planned if scene.startswith("draft") else database
                    handle = demo.start_demo(scene, window=False, db_src=scene_db)
                    if handle is None:
                        raise RuntimeError(f"démo impossible pour la scène {scene}")
                    try:
                        proxy = LcuProxy(LCUClient())
                        if (
                            scene == "draft-lock"
                        ):  # la page écrite par le Live Coach, comme en `--serve`
                            _wait(
                                lambda: (handle.bus.latest("draft") or {}).get("loadout"),
                                "page de runes écrite",
                            )
                        phase = handle.fake.phase()
                        commands = {
                            "client_status": _status(phase),
                            "get_motion": MOTION,
                            **dict.fromkeys(SHELL_UNIT),
                            **_scene_commands(scene, handle, assets, home, proxy, scene_db),
                        }
                        _write(scene, commands, _status(phase))
                        if scene == "en-partie":  # l'overlay lit la même commande `ingame`
                            _write("overlay", commands, _status(phase))
                        print(f"[OK] {scene}")
                    finally:
                        handle.stop()
                for scene, (base, _route, view) in SCREENS.items():
                    handle = demo.start_demo(base, window=False, db_src=database)
                    if handle is None:
                        raise RuntimeError(f"démo impossible pour la scène {scene}")
                    try:
                        phase = handle.fake.phase()
                        commands = {
                            "client_status": _status(phase),
                            "get_motion": MOTION,
                            **dict.fromkeys(SHELL_UNIT),
                            **view(scene, database, now),
                        }
                        _write(scene, commands, _status(phase))
                        print(f"[OK] {scene}")
                    finally:
                        handle.stop()


def _wait(ready: Callable[[], Any], what: str) -> None:
    """Attend `ready()` au plus `SERVE_WAIT_S` secondes ; sinon une alerte, la capture continue."""
    deadline = demo.time.monotonic() + SERVE_WAIT_S
    while not ready() and demo.time.monotonic() < deadline:
        demo.time.sleep(demo.demo_config.READY_POLL_S)
    if not ready():
        print(f"[ALERTE] {what} : non atteint dans le délai", file=sys.stderr)


def serve(scene: str) -> None:
    """Sert la scène par le client Python (faux LCU), écrit son URL, attend la fin de l'entrée standard."""
    with tempfile.TemporaryDirectory(
        prefix="leaguestats-demo-views-", ignore_cleanup_errors=True
    ) as tmp:
        workdir = Path(tmp)
        with _isolated(workdir), contextlib.ExitStack() as stack:
            database, now, _, _ = build_database(workdir)
            _Clock.instant = datetime.strptime(now, client_home.FORMAT)
            stack.enter_context(_offline_loadout())
            for target, name, value in (
                (client_app, "datetime", _Clock),
                (
                    client_app,
                    "current_puuid",
                    lambda _proxy: None,
                ),  # le dernier compte de la base
                (client_config, "DDRAGON_VERSION", DEMO_DDRAGON_VERSION),
                (client_config, "INGAME_POLL_S", FAST_POLL_S),
                (client_config, "INGAME_IDLE_POLL_S", FAST_POLL_S),
                (demo.demo_config, "INGAME_FRAME_PERIOD_S", FAST_FRAME_PERIOD_S),
            ):
                stack.enter_context(mock.patch.object(target, name, value))
            screen = SCREENS.get(scene)
            if scene in client_games.DEMO_SCENES:  # le modèle de la fixture, pas celui de `data/`
                stack.enter_context(
                    mock.patch.object(client_app, "load_model", client_games.fixture_model)
                )
            if scene in client_data.DEMO_RUNS:  # l'écran Données montre un run figé
                stack.enter_context(
                    mock.patch.object(
                        client_app,
                        "UpdateJob",
                        lambda: client_data.StubJob(client_data.DEMO_RUNS[scene]),
                    )
                )
            handle = demo.start_demo(
                screen[0] if screen else ("en-partie" if scene == "fin" else scene),
                window=False,
                db_src=(
                    _with_plans(database)
                    if scene.startswith("draft")
                    else (
                        client_plans.demo_database(database)
                        if scene == "plans"
                        else (
                            client_games.demo_database(database)
                            if scene in client_games.DEMO_SCENES
                            else (
                                client_progress.demo_database(database)
                                if scene in client_progress.DEMO_SCENES
                                else (
                                    client_lol.demo_database(database)
                                    if scene in client_lol.DEMO_SCENES
                                    else database
                                )
                            )
                        )
                    )
                ),
            )
            if handle is None:
                raise RuntimeError(f"démo impossible pour la scène {scene}")
            try:
                if (
                    scene == "pool"
                ):  # le pool de la démo, dans les pools et préférences du dossier isolé
                    client_pool.demo_setup(database)
                if scene == "meta":  # le pool de la démo et le pool généré, déjà calculé
                    client_pool.demo_setup(database)
                    client_meta.demo_prime(database)
                if scene == "plans":  # le pool de la démo, ses fiches de plan
                    client_pool.demo_setup(database)
                if scene == "strategies":  # des stratégies perso, dans les préférences isolées
                    client_plans.demo_strategies()
                if scene in ("en-partie", "fin"):
                    over = float(handle.fake.scenario["game"]["duration_s"])
                    _wait(
                        lambda: ((handle.bus.latest("ingame") or {}).get("game_time", 0) >= over),
                        "partie",
                    )
                if scene == "fin":
                    handle.goto("fin")
                    _wait(
                        lambda: ((handle.bus.latest("ingame") or {}).get("state") == "ended"),
                        "fin",
                    )
                route = (
                    screen[1]
                    if screen
                    else ROUTES.get(scene)
                    or next(s["route"] for s in handle.fake.scenes if s["name"] == scene)
                )
                print(handle.url + route, flush=True)
                sys.stdin.read()  # la capture ferme l'entrée : arrêt propre
            finally:
                handle.stop()


def main() -> int:
    """Point d'entrée."""
    parser = argparse.ArgumentParser(description="Vues du client Python pour `ls-ui` (SPEC-67)")
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--dump", action="store_true", help="écrit rust/crates/ls-ui/demo/*.json")
    action.add_argument(
        "--serve", choices=SCENES + tuple(SCREENS), metavar="SCÈNE", help="sert la scène"
    )
    args = parser.parse_args()
    if args.dump:
        dump()
    else:
        serve(args.serve)
    return 0


if __name__ == "__main__":
    sys.exit(main())
