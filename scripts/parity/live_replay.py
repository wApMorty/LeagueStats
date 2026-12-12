"""Rejeu d'un enregistrement du client LoL dans la boucle Python (SPEC-66 §4.3, tâche 357).

`replay` fait tourner le vrai `DraftMonitor` sur une base jetable, à raison d'un tour par seconde simulée,
et rend ses décisions horodatées. `rust/crates/ls-live/tests/replay.rs` fait de même avec `ReplayLcu` et
compare. Aucun réseau, aucun fil, aucune écriture hors du dossier temporaire :

- `LCUClient` sert la dernière réponse enregistrée de chaque chemin ; toute écriture réussit (`{}`) ;
- `time.time`, `time.monotonic`, `datetime.now` de la capture et `datetime('now')` de SQLite donnent
  l'heure de l'enregistrement ;
- les pages OneTricks viennent de l'enregistrement, quel que soit l'instant (l'enregistreur les lit en
  fin de draft) ; une page absente est indisponible ;
- la collecte et l'éclaireur sont neutralisés ; le survol du ban est coupé : le Python ne le fait jamais
  (`DraftRecommender` sort avant d'y arriver), le Rust si ;
- la sortie de `ReadyCheck` remet l'acceptation de la file à zéro, comme `_handle_ready_check` le prévoit.
  Le moniteur réel ne l'appelle que pendant `ReadyCheck` : il accepte en retard une partie trouvée moins
  de 5 s après la précédente. Bug Python, corrigé côté Rust seulement.

`python -m scripts.parity.live_replay` réécrit les deux enregistrements synthétiques de
`tests/fixtures/parity/lcu/`, dérivés de `lcu_forms`, `lcu_endgame` et `spike_gameplay`, en passant par
l'anonymisation de l'enregistreur. Ils ne remplacent pas les parties réelles : les pages de Teemo y tiennent
lieu de pages d'Olaf.
"""

import copy
import gzip
import json
import sqlite3
import sys
import tempfile
from contextlib import redirect_stdout
from datetime import datetime, timezone
from io import StringIO
from pathlib import Path
from types import SimpleNamespace
from typing import Any, Iterable, Iterator
from unittest import mock

from alembic import command
from alembic.config import Config

from scripts.parity import record_lcu as rl
from src.coaching import capture as co_capture
from src.config import config
from src.config_constants import draft_config
from src.draft_monitor import DraftMonitor
from src.lcu_client import LCUClient
from src.utils.console import set_clear_enabled

PROJECT_ROOT = Path(__file__).resolve().parents[2]
FIXTURES = PROJECT_ROOT / "tests" / "fixtures"
PARITY_DB = FIXTURES / "parity" / "parity.db"
RECORDS_DIR = FIXTURES / "parity" / "lcu"
TICK_MS = 1000
TAIL_MS = 30_000  # après la dernière ligne : le détail de la partie n'est relevé qu'à la fermeture
MAX_PLAIN_BYTES = 1_000_000  # au-delà, l'enregistrement reste compressé

# Pool de chaque poste pendant le rejeu : (rôle du pool, poste, champions).
POOLS = (
    ("top", "top", ("Ambessa", "Yorick", "Olaf", "Kennen", "Riven", "Malphite")),
    ("jungle", "jungle", ("Sejuani", "Ivern", "Diana", "Rammus")),
    ("mid", "middle", ("Ahri", "Vex", "Lissandra", "Viktor")),
    ("adc", "bottom", ("Ezreal", "Sivir", "Jhin", "Caitlyn", "Tristana")),
    ("support", "support", ("Nami", "Karma", "Soraka", "Janna")),
)
REFERENCE_TABLES = (
    "champions",
    "champion_lanes",
    "matchups",
    "synergies",
    "champion_scores",
    "db_meta",
)


# ---------- rejeu ----------


class Recording:
    """Un enregistrement, lu à l'instant `now` (ms depuis son début)."""

    def __init__(self, path: Path) -> None:
        opener = gzip.open if path.suffix == ".gz" else open
        with opener(path, "rt", encoding="utf-8") as handle:
            header, *rows = [json.loads(line) for line in handle if line.strip()]
        self.start_ms: int = header["start_ms"]
        self.now = 0
        self._tracks: dict[str, list[dict[str, Any]]] = {}
        for row in rows:
            if "get" in row:
                self._tracks.setdefault(row["get"], []).append(row)
        self.end_ms = max(track[-1]["t"] for track in self._tracks.values())

    @property
    def time_s(self) -> float:
        """L'heure simulée, en secondes depuis l'époque Unix."""
        return (self.start_ms + self.now) / 1000

    def get(self, path: str) -> tuple[int | None, Any]:
        """(statut, corps) de `path` ; 404 avant sa première ligne."""
        seen = [row for row in self._tracks.get(path, ()) if row["t"] <= self.now]
        return (seen[-1]["status"], seen[-1]["body"]) if seen else (404, None)

    def page(self, champion: str, lane: str | None, opponent: str | None = None) -> Any:
        """Page OneTricks enregistrée, à tout instant."""
        rows = self._tracks.get(f"onetricks:{champion}:{lane or ''}:{opponent or ''}")
        return copy.deepcopy(rows[-1]["body"]) if rows else None


class _Bus:
    """Bus du client : garde le dernier message de chaque sujet."""

    def __init__(self) -> None:
        self._latest: dict[str, Any] = {}

    def publish(self, topic: str, payload: Any) -> None:
        self._latest[topic] = payload

    def latest(self, topic: str) -> Any:
        return self._latest.get(topic)


def _build_database(path: Path, conn: sqlite3.Connection) -> None:
    """Base Python au schéma courant (migrations Alembic), remplie du référentiel de `parity.db`."""
    alembic = Config(str(PROJECT_ROOT / "alembic.ini"))
    alembic.set_main_option("script_location", str(PROJECT_ROOT / "alembic"))
    alembic.set_main_option("sqlalchemy.url", f"sqlite:///{path.as_posix()}")
    with mock.patch("logging.config.fileConfig"), redirect_stdout(StringIO()):
        command.upgrade(alembic, "head")
    target = sqlite3.connect(path)
    for table in REFERENCE_TABLES:
        cursor = conn.execute(f"SELECT * FROM {table}")  # nom de la liste ci-dessus, jamais saisi
        columns = [column[0] for column in cursor.description]
        marks = ", ".join("?" * len(columns))
        names = ", ".join(f'"{column}"' for column in columns)
        target.execute(f"DELETE FROM {table}")
        target.executemany(f"INSERT INTO {table} ({names}) VALUES ({marks})", cursor.fetchall())
    target.commit()
    target.close()


def _mask_uid(body: Any) -> Any:
    """Le corps d'une écriture, `uid` des sets d'objets du coach masqué (tiré au hasard)."""
    if isinstance(body, dict) and isinstance(body.get("itemSets"), list):
        body = copy.deepcopy(body)
        for item_set in body["itemSets"]:
            if str(item_set.get("title") or "").startswith(draft_config.LOADOUT_PREFIX):
                item_set["uid"] = "*"
    return body


def _seconds(text: str) -> int:
    """Secondes Unix d'une date UTC écrite par SQLite."""
    moment = datetime.strptime(text, "%Y-%m-%d %H:%M:%S").replace(tzinfo=timezone.utc)
    return int(moment.timestamp())


def _table_decisions(db: sqlite3.Connection) -> list[dict[str, Any]]:
    """Tout ce que la boucle a rangé en base : prédictions, issues, captures, photos de rang."""
    found: list[dict[str, Any]] = []
    predictions = db.execute(
        "SELECT created_utc, ally_champions, enemy_champions, ally_lanes, predicted_probability, "
        "model_version, strategy, puuid, recommended_champion_id, picked_champion_id, "
        "adherence_gap_pts, outcome, game_id, id FROM predictions ORDER BY id"
    ).fetchall()
    for row in predictions:
        allies = [int(c) for c in row[1].split(",")]
        enemies = [int(c) for c in row[2].split(",")]
        roles = [role or None for role in (row[3] or "").split(",")]
        roles += [None] * (len(allies) - len(roles))
        found.append(
            {
                "what": "prediction",
                "created_s": _seconds(row[0]),
                "allies": [list(pair) for pair in zip(allies, roles)],
                "enemies": enemies,  # le Python ne range pas leurs postes, le Rust si
                "probability": row[4],
                "model_version": row[5],
                "strategy": row[6],
                "account": row[7],
                "recommended": row[8],
                "picked": row[9],
                "adherence_gap_pts": row[10],
            }
        )
    for row in predictions:
        if row[11] is not None:
            found.append(
                {
                    "what": "outcome",
                    "prediction": row[13],
                    "win": bool(row[11]),
                    "game_id": row[12],
                }
            )
    for row in db.execute(
        "SELECT game_id, queue_id, game_creation_utc, duration_s, player_participant_id, puuid, "
        "raw_timeline IS NOT NULL, raw_eog IS NOT NULL FROM game_records ORDER BY game_id"
    ):
        found.append(
            {
                "what": "capture",
                "game_id": row[0],
                "queue_id": row[1],
                "created_s": _seconds(row[2]),
                "duration_s": row[3],
                "participant_id": row[4],
                "account": row[5],
                "timeline": bool(row[6]),
                "eog": bool(row[7]),
            }
        )
    for row in db.execute(
        "SELECT queue, tier, division, lp, wins, losses, lp_delta, game_id, puuid "
        "FROM rank_snapshots ORDER BY id"
    ):
        keys = ("queue", "tier", "division", "lp", "wins", "losses", "lp_delta", "game_id")
        found.append({"what": "rank", **dict(zip(keys, row)), "account": row[8]})
    return found


def _user_files(folder: Path) -> tuple[Path, Path]:
    """Fichiers de pools et de préférences de l'utilisateur simulé."""
    pools = [
        {
            "name": f"Rejeu {role}",
            "champions": list(champions),
            "description": "",
            "role": role,
            "created_by": "user",
            "tags": [],
        }
        for role, _, champions in POOLS
    ]
    prefs = {
        "auto_hover": True,
        "auto_accept_queue": True,
        "auto_ban_hover": False,
        "pool_name": None,
        "pools_by_role": {lane: f"Rejeu {role}" for role, lane, _ in POOLS},
    }
    pools_path, prefs_path = folder / "pools.json", folder / "prefs.json"
    pools_path.write_text(json.dumps({"custom_pools": pools}), encoding="utf-8")
    prefs_path.write_text(json.dumps(prefs), encoding="utf-8")
    return pools_path, prefs_path


def _patches(record: Recording, folder: Path, journal: list[dict[str, Any]]) -> Iterator[Any]:
    """Tout ce qui sépare la boucle du client, de l'heure réelle, du réseau et de `data/`."""

    def request(lcu: LCUClient, endpoint: str, method: str = "GET", data: Any = None) -> Any:
        lcu.last_status_code = None
        if lcu.yield_if is not None and lcu.yield_if():
            return None
        if method != "GET":
            body = _mask_uid(data)
            journal.append({"what": "write", "method": method, "path": endpoint, "body": body})
            lcu.last_status_code = 200
            return {}
        status, body = record.get(endpoint)
        lcu.last_status_code = status
        return body if status is not None and 200 <= status < 300 else None

    class Now(datetime):
        """`datetime.now` à l'heure de l'enregistrement."""

        @classmethod
        def now(cls, tz: Any = None) -> datetime:
            return datetime.fromtimestamp(record.time_s, tz=tz)

    pools_path, prefs_path = _user_files(folder)
    yield mock.patch.object(config, "DATABASE_PATH", str(folder / "db.db"))
    yield mock.patch("src.pool_manager.get_user_pools_path", return_value=str(pools_path))
    yield mock.patch("src.user_prefs.get_user_prefs_path", return_value=str(prefs_path))
    yield mock.patch("time.time", lambda: record.time_s)
    yield mock.patch("time.monotonic", lambda: record.time_s)
    yield mock.patch.object(co_capture, "datetime", Now)
    yield mock.patch.object(LCUClient, "_make_request", request)
    yield mock.patch.object(LCUClient, "find_lcu_credentials", return_value=None)
    yield mock.patch("src.draft.loadout_import.get_page", record.page)
    yield mock.patch("src.draft.final_analysis.get_page", record.page)
    yield mock.patch("src.coaching.grid.fetch_page", return_value=None)
    yield mock.patch("requests.get", side_effect=AssertionError("réseau interdit pendant le rejeu"))


def _monitor(record: Recording, journal: list[dict[str, Any]]) -> DraftMonitor:
    """Le moniteur tel que `start_monitoring` le prépare, sans ses fils."""
    monitor = DraftMonitor(auto_hover=True, auto_accept_queue=True, console_input=False, bus=_Bus())
    connection = monitor.assistant.db.connection
    now = lambda _text: datetime.fromtimestamp(  # noqa: E731
        record.time_s, tz=timezone.utc
    ).strftime("%Y-%m-%d %H:%M:%S")
    connection.create_function("datetime", 1, now)
    clock = lambda: record.time_s  # noqa: E731
    tracker, timer = monitor.phase_tracker, monitor.tick_timer
    tracker._clock, tracker._entered = clock, clock()

    def read_phase() -> str | None:
        phase = monitor.lcu._make_request(rl.PHASE)
        return phase if isinstance(phase, str) else None

    tracker._read = read_phase
    timer._clock = clock
    timer.sink = lambda line: journal.append({"what": "journal", "line": line})
    monitor.crawler = SimpleNamespace(report=lambda: None, seed=lambda: None, stop=lambda: None)
    monitor.scout = SimpleNamespace(
        armed=True, active=False, stop=lambda: None, shutdown=lambda: None
    )
    monitor._resolve_pending_outcomes(limit=draft_config.OUTCOME_BACKFILL_LIMIT)
    monitor.game_capture.on_startup()
    monitor._load_champion_mappings()
    monitor._load_lane_distributions()
    monitor.pool_selector.select_at_launch()
    return monitor


def replay(path: Path, conn: sqlite3.Connection) -> list[dict[str, Any]]:
    """Décisions de la boucle Python sur l'enregistrement `path`, horodatées (`t`, ms)."""
    record = Recording(path)
    decisions: list[dict[str, Any]] = []
    journal: list[dict[str, Any]] = []
    set_clear_enabled(False)
    with (
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as name,
        mock.patch.object(sys, "stdout", StringIO()),
    ):
        folder = Path(name)
        _build_database(folder / "db.db", conn)
        patches = list(_patches(record, folder, journal))
        for patch in patches:
            patch.start()
        try:
            monitor = _monitor(record, journal)
            known: list[dict[str, Any]] = []
            for t in range(0, record.end_ms + TAIL_MS + 1, TICK_MS):
                record.now = t
                monitor.phase_tracker.poll_once()
                if monitor.phase_tracker.kind == "post":
                    monitor.game_capture.read_transients()
                monitor._monitor_loop()
                if monitor.phase_tracker.phase != "ReadyCheck":
                    monitor.last_gameflow_phase, monitor.ready_check_accepted_time = "", 0
                stored = _table_decisions(monitor.assistant.db.connection)
                fresh = list(stored)
                for row in known:
                    if row in fresh:
                        fresh.remove(row)  # une fois : un doublon rangé en base reste visible
                decisions.extend({"t": t, **decision} for decision in journal + fresh)
                known = stored
                journal.clear()
            monitor.cleanup()
        finally:
            for patch in patches:
                patch.stop()
    return decisions


def cases(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `live_replay` : un cas par enregistrement de `tests/fixtures/parity/lcu/`."""
    ids = {name: champion for champion, name in conn.execute("SELECT id, name FROM champions")}
    pools = [
        {"role": lane, "name": f"Rejeu {role}", "champions": [ids[name] for name in champions]}
        for role, lane, champions in POOLS
    ]
    for path in sorted(RECORDS_DIR.glob("*.jsonl*")):
        case_input = {"recording": path.name, "pools": pools, "tail_ms": TAIL_MS}
        yield case_input, replay(path, conn), {"float_abs": 1e-9}, f"{path.name.split('.')[0]}_"


# ---------- enregistrements synthétiques ----------

PICK_ORDER = (0, 5, 6, 1, 2, 7, 8, 3, 4, 9)  # cellule de chaque tour de pick
MY_PUUID = "anon-4"  # moi dans `spike_gameplay`
MY_SUMMONER = 41
GAME_ID = 7998195590
LOCKED_AT = 5  # s entre le survol et le verrouillage
PICK_EVERY = 9  # s entre deux picks


def _fixture(name: str) -> Any:
    return json.loads((FIXTURES / name).read_text(encoding="utf-8"))


class _Script:
    """Écrit un enregistrement avec l'anonymisation de l'enregistreur, à une heure simulée."""

    def __init__(self, path: Path, start_ms: int) -> None:
        self.now = 0.0
        self._path = path
        self._start_s = start_ms / 1000
        with mock.patch("time.time", lambda: self._start_s):
            self._capture = rl._Capture(path, lambda: self.now)

    def set(self, path: str, body: Any, status: int | None = 200) -> None:
        self._capture.change(path, path, status, body)

    def phase(self, at: float, phase: str, data: dict[str, Any] | None = None) -> None:
        """La phase et la session gameflow, à l'instant `at` (s)."""
        self.now = at
        self.set(rl.PHASE, phase)
        self.set(rl.SESSION, {"phase": phase, "gameData": data or {"gameId": 0}})

    def close(self) -> None:
        """Ferme, vérifie l'anonymisation, et décompresse un petit enregistrement (relisible)."""
        if not self._capture.close():
            raise SystemExit(1)
        text = gzip.decompress(self._path.read_bytes())
        if len(text) <= MAX_PLAIN_BYTES:
            self._path.with_suffix("").write_bytes(text)
            self._path.unlink()


class _Draft:
    """Une draft jouée d'un bout à l'autre dans un `_Script` : champion et poste de chaque cellule."""

    def __init__(
        self, script: _Script, picks: list[tuple[int, str]], local: int, bans: list[int]
    ) -> None:
        self._script, self._picks, self._local, self._bans = script, picks, local, bans
        self._template = _fixture("lcu_forms/session_pick.json")
        self.trade: dict[int, int] = {}  # champion par cellule, après un échange

    def show(self, phase: str, banned: bool, picked: int, hovering: bool = False) -> None:
        """La session : `picked` champions verrouillés, le suivant survolé si `hovering`."""
        session = copy.deepcopy(self._template)
        player, action = session["myTeam"][0], session["actions"][0][0]
        locked = set(PICK_ORDER[:picked])
        acting = PICK_ORDER[picked] if banned and picked < len(PICK_ORDER) else None

        def champion(cell: int) -> int:
            if cell in locked:
                return self.trade.get(cell, self._picks[cell][0])
            return self._picks[cell][0] if hovering and cell == acting else 0

        def seat(cell: int) -> dict[str, Any]:
            mine = cell < 5
            return {
                **player,
                "cellId": cell,
                "championId": champion(cell),
                "assignedPosition": self._picks[cell][1] if mine else "",
                "puuid": MY_PUUID if cell == self._local else "",
                "spell1Id": 4 if mine else 0,
                "spell2Id": 12 if mine else 0,
                "team": 1 if mine else 2,
            }

        def turn(number: int, cell: int, kind: str, pick: int, done: bool) -> dict[str, Any]:
            return {
                **action,
                "id": number,
                "actorCellId": cell,
                "type": kind,
                "championId": pick,
                "completed": done,
                "isInProgress": (
                    (not banned and phase == "BAN_PICK") if kind == "ban" else cell == acting
                ),
                "isAllyAction": cell < 5,
            }

        session["localPlayerCellId"] = self._local
        session["myTeam"] = [seat(cell) for cell in range(5)]
        session["theirTeam"] = [seat(cell) for cell in range(5, 10)]
        session["actions"] = [
            [
                turn(cell, cell, "ban", ban if banned else 0, banned)
                for cell, ban in enumerate(self._bans)
            ],
            *(
                [
                    turn(
                        10 + rank,
                        cell,
                        "pick",
                        self._picks[cell][0] if cell in locked else champion(cell),
                        cell in locked,
                    )
                ]
                for rank, cell in enumerate(PICK_ORDER)
            ),
        ]
        session["timer"]["phase"] = phase
        self._script.set(rl.CHAMP_SELECT, session)

    def play(self, start: float, until: int = 10, trade_at: int | None = None) -> None:
        """Déroule la draft depuis `start` (s) : préparation, bans, puis `until` picks. `trade_at` :
        nombre de picks après lequel les échanges de `trade` ont lieu."""
        script, trade, self.trade = self._script, self.trade, {}
        script.now = start
        self.show("PLANNING", banned=False, picked=0)
        script.now = start + 12
        self.show("BAN_PICK", banned=False, picked=0)
        for picked in range(until):
            script.now = start + 40 + picked * PICK_EVERY
            if picked == trade_at:
                self.trade = trade
            self.show("BAN_PICK", banned=True, picked=picked)
            script.now += LOCKED_AT
            self.show("BAN_PICK", banned=True, picked=picked, hovering=True)
        if until == len(PICK_ORDER):
            script.now = start + 40 + until * PICK_EVERY
            self.show("FINALIZATION", banned=True, picked=until)


def _static(script: _Script, names: list[tuple[int, str]]) -> None:
    """Ce que le client sert de la même façon pendant toute la partie."""
    script.set(rl.CURRENT_SUMMONER, {"puuid": MY_PUUID, "summonerId": MY_SUMMONER})
    script.set(rl.OWNED, [{"id": champion, "name": name} for champion, name in names])
    script.set(rl.STYLES, _fixture("lcu_forms/styles.json"))
    script.set(rl.PAGES, _fixture("lcu_forms/pages.json"))
    script.set(rl.INVENTORY, _fixture("lcu_forms/perks_inventory.json"))
    mine = {"title": "Mon set", "uid": "a", "blocks": [], "sortrank": 3, "map": "any"}
    old = {"title": "LS Olaf top", "uid": "b", "blocks": [], "sortrank": 0, "map": "any"}
    sets = {"accountId": 9, "itemSets": [mine, old], "timestamp": 1}
    script.set(rl.ITEM_SETS.format(id=MY_SUMMONER), sets)
    script.set(rl.RANKED, _fixture("spike_gameplay/current-ranked-stats.json"))


def _set_history(script: _Script, games: list[dict[str, Any]]) -> None:
    for end in rl.HISTORY_ENDS:
        script.set(rl.HISTORY.format(end=end), {"games": {"games": games}})


def _pages(script: _Script, champion: str, opponent: str, general: str, duel: str) -> None:
    script.set(f"onetricks:{champion}:top:", _fixture(general))
    script.set(f"onetricks:{champion}:top:{opponent}", _fixture(duel))


def _whole_game(path: Path, names: list[tuple[int, str]]) -> None:
    """Partie complète : file refusée puis acceptée, draft, partie, écran de fin, LP, retour à l'accueil.
    Phases et durées de `lcu_endgame/gameflow_events.json`, partie de `spike_gameplay`."""
    game = _fixture("spike_gameplay/7998195590_game.json")
    events = _fixture("lcu_endgame/gameflow_events.json")
    first = events[0]["t"]
    at = {event["phase"]: event["t"] - first for event in events}
    started = at["GameStart"]
    script = _Script(path, game["gameCreation"] - round(started * 1000))
    _static(script, names)
    _set_history(script, [])
    identities = {i["participantId"]: i["player"]["puuid"] for i in game["participantIdentities"]}
    teams: dict[int, list[dict[str, Any]]] = {100: [], 200: []}
    for player in game["participants"]:
        puuid = identities[player["participantId"]]
        teams[player["teamId"]].append({"puuid": puuid, "championId": player["championId"]})
    data = {"gameId": GAME_ID, "teamOne": teams[100], "teamTwo": teams[200]}
    draft = _Draft(
        script,
        [
            (57, "jungle"),
            (236, "bottom"),
            (2, "top"),
            (4, "middle"),
            (412, "utility"),
            (141, "jungle"),
            (117, "utility"),
            (240, "top"),
            (45, "middle"),
            (804, "bottom"),
        ],
        local=2,
        bans=[29, 526, 36, 157, 58, 56, 246, 51, 11, 164],
    )
    for event in events:
        phase, t = event["phase"], event["t"] - first
        script.phase(t, phase, data if t >= started else None)
        if phase == "ChampSelect":
            draft.play(t)
        elif phase == "GameStart":
            script.set(rl.CHAMP_SELECT, None, 404)
            tabs = "onetricks_tabs_teemo_top"
            _pages(script, "Olaf", "Kled", f"{tabs}.json", f"{tabs}_vs_darius.json")
        elif phase == "PreEndOfGame":
            script.set(rl.END_OF_GAME, _fixture("spike_gameplay/eog_stats_block.json"))
        elif phase == "EndOfGame":
            note = _fixture("spike_gameplay/current-lp-change-notification.json")
            script.set(rl.LP_CHANGE, note)
        elif phase == "None":
            script.set(rl.END_OF_GAME, None, 404)
            script.set(rl.LP_CHANGE, None, 200)
    script.now += rl.POST_TAIL_S
    script.set(rl.GAME.format(id=GAME_ID), game)
    script.set(rl.TIMELINE.format(id=GAME_ID), _fixture("spike_gameplay/7998195590_timeline.json"))
    script.close()


def _dodge(path: Path, names: list[tuple[int, str]]) -> None:
    """Draft esquivée après quatre picks, puis une autre menée au bout, avec un échange de champion. La
    partie d'avant attend dans l'historique : elle est capturée au démarrage."""
    game = _fixture("spike_gameplay/7998195590_game.json")
    script = _Script(path, game["gameCreation"] + 2 * 3_600_000)
    _static(script, names)
    mine = {**game, "participants": game["participants"][:1]}
    _set_history(script, [{**mine, "participantIdentities": game["participantIdentities"][:1]}])
    script.set(rl.GAME.format(id=GAME_ID), game)
    script.set(rl.TIMELINE.format(id=GAME_ID), _fixture("spike_gameplay/7998195590_timeline.json"))
    allies = [(113, "top"), (54, "jungle"), (61, "middle"), (51, "bottom"), (117, "utility")]
    enemies = [(254, ""), (103, ""), (222, ""), (412, ""), (75, "")]
    bans = [29, 526, 36, 157, 58, 56, 246, 11, 64, 164]
    script.phase(0, "ReadyCheck")
    script.phase(8, "ChampSelect")
    first = [(86, "top"), (64, "jungle"), (103, "middle"), (222, "bottom"), (12, "utility")]
    _Draft(script, [*first, *enemies], local=0, bans=bans).play(8, until=4)
    script.phase(95, "Matchmaking")
    script.set(rl.CHAMP_SELECT, None, 404)
    script.phase(130, "ReadyCheck")
    script.phase(139, "ChampSelect")
    draft = _Draft(script, [*allies, *enemies], local=0, bans=bans)
    draft.trade = {0: 54, 1: 113}
    draft.play(139, trade_at=7)
    script.phase(300, "GameStart")
    script.set(rl.CHAMP_SELECT, None, 404)
    tabs = "onetricks_tabs_malphite_top"
    _pages(script, "Malphite", "Nasus", f"{tabs}.json", f"{tabs}_vs_nasus.json")
    script.phase(310, "InProgress")
    script.phase(370, "None")
    script.close()


def main() -> None:
    """Réécrit les deux enregistrements synthétiques."""
    uri = f"file:{PARITY_DB.resolve().as_posix()}?mode=ro"
    conn = sqlite3.connect(uri, uri=True)
    names = conn.execute("SELECT id, name FROM champions ORDER BY id").fetchall()
    conn.close()
    RECORDS_DIR.mkdir(parents=True, exist_ok=True)
    _whole_game(RECORDS_DIR / "synthetique_partie.jsonl.gz", names)
    _dodge(RECORDS_DIR / "synthetique_esquive.jsonl.gz", names)


if __name__ == "__main__":
    main()
