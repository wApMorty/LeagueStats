"""Enregistreur des parties réelles pour les tests de parité (SPEC-66 §4.3, tâche 350).

Lecture seule : des GET sur le client LoL et l'abonnement WebSocket déjà utilisé par l'application.
Rien n'est écrit vers le client. Une partie = un fichier `<AAAAMMJJ_HHMMSS>.jsonl.gz` dans le dossier
de sortie (`outputs/lcu_records/` par défaut, ignoré par git) :

- ligne 1 : `{"v": 1, "start_ms": <epoch>}` ;
- puis, seulement quand la réponse change : `{"t", "get", "status", "body"}`, et pour un événement
  WebSocket `{"t", "ws", "type", "data"}`. `t` est en ms depuis le début du fichier ;
  `status: null` signifie pas de réponse. Les pages OneTricks sont rangées sous `onetricks:...`, le
  Live Client API sous `live:allgamedata`.

Identités remplacées en mémoire, avant toute écriture, par un jeu de jetons propre à chaque fichier
(`_Capture._doc`). Une garde relit le fichier fermé et le supprime si une identité subsiste.

USAGE : client LoL ouvert, puis `python -m scripts.parity.record_lcu [--out DOSSIER]` ; Ctrl+C arrête.
"""

import argparse
import gzip
import json
import re
import sys
import threading
import time
from pathlib import Path
from typing import Any, Callable, Dict, List, Optional, Set, Tuple

from scripts.parity.extract_fixture import _token, anonymize
from src.client.lcu_events import LcuEvents
from src.config import config
from src.config_constants import LCU_POSITION_TO_LANE, draft_config
from src.db import Database
from src.draft.loadout import get_page
from src.lcu_client import LCUClient
from src.winprob.live import fetch as live_fetch

PROJECT_ROOT = Path(__file__).resolve().parents[2]
OUT_DIR = PROJECT_ROOT / "outputs" / "lcu_records"
FORMAT_VERSION = 1
TICK_S = 1.0
CHAMP_SELECT_SLOW_S = 10.0
LIVE_POLL_S = 5.0
HISTORY_POLL_S = 5.0
POST_TAIL_S = 60.0
HISTORY_ENDS = (9, 19)

PHASE = "/lol-gameflow/v1/gameflow-phase"
SESSION = "/lol-gameflow/v1/session"
READY_CHECK = "/lol-matchmaking/v1/ready-check"
CHAMP_SELECT = "/lol-champ-select/v1/session"
CURRENT_SUMMONER = "/lol-summoner/v1/current-summoner"
OWNED = "/lol-champions/v1/owned-champions-minimal"
STYLES = "/lol-perks/v1/styles"
PAGES = "/lol-perks/v1/pages"
INVENTORY = "/lol-perks/v1/inventory"
ITEM_SETS = "/lol-item-sets/v1/item-sets/{id}/sets"
END_OF_GAME = "/lol-end-of-game/v1/eog-stats-block"
LP_CHANGE = "/lol-ranked/v1/current-lp-change-notification"
RANKED = "/lol-ranked/v1/current-ranked-stats"
HISTORY = "/lol-match-history/v1/products/lol/current-summoner/matches?begIndex=0&endIndex={end}"
GAME = "/lol-match-history/v1/games/{id}"
TIMELINE = "/lol-match-history/v1/game-timelines/{id}"
LIVE_KEY = "live:allgamedata"

START_PHASES = frozenset({"ReadyCheck", "ChampSelect"})
GAME_PHASES = frozenset(p for p, kind in draft_config.PHASE_KINDS.items() if kind == "game")
POST_PHASES = frozenset(draft_config.OUTCOME_TRIGGER_PHASES)
LOBBY_PHASES = frozenset({"Lobby", "None"})

# Secrets de chat, mot de passe de salle et clés de spectateur : jamais écrits (SPEC-66 §4.3).
SECRET_KEYS = frozenset({"chatDetails", "mucJwtDto", "multiUserChatPassword", "password"})
SECRET_KEY_PREFIX = "spectator"
CHAT_PREFIX = "/lol-chat"

_UUID = re.compile(r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}")
_LONG_ID = re.compile(r"[A-Za-z0-9_-]{78}")
_PUUID_TOKEN = re.compile(r"p\d{4}")
# Identités portées par une valeur seulement (Live Client API) : `anonymize` ne les voit pas.
_IDENTITY_TEXT_KEYS = frozenset({"KillerName", "VictimName", "Assisters"})
_OWN_TITLE_PREFIX = "LS "


def _strip_secrets(value: Any) -> Any:
    """Copie de `value` sans les secrets de chat ni les clés de spectateur."""
    if isinstance(value, list):
        return [_strip_secrets(item) for item in value]
    if isinstance(value, dict):
        return {
            name: _strip_secrets(item)
            for name, item in value.items()
            if name not in SECRET_KEYS and not name.startswith(SECRET_KEY_PREFIX)
        }
    return value


def _collect(
    value: Any, tokens: Dict[str, Dict[str, str]], path_ids: Set[str], key: Optional[str] = None
) -> None:
    """Enregistre les identités que `anonymize` ne reconnaît pas par leur clé.

    `KillerName`, `VictimName`, `Assisters` (valeurs seules) et les deux moitiés de `riotId` ;
    `puuid` et `summonerId` vont dans `path_ids` pour être remplacés dans les chemins.
    Lancé avant `anonymize` : une identité vue plus tard dans le document garde son jeton.
    """
    if isinstance(value, dict):
        for name, item in value.items():
            _collect(item, tokens, path_ids, name)
        return
    if isinstance(value, list):
        for item in value:
            _collect(item, tokens, path_ids, key)
        return
    if value is None or value == "":
        return
    if key in ("puuid", "summonerId"):
        path_ids.add(str(value))
    elif isinstance(value, str) and key in _IDENTITY_TEXT_KEYS:
        _token(tokens, "n", value)
    elif isinstance(value, str) and key == "riotId" and "#" in value:
        name, _, tag = value.rpartition("#")
        for part in (name, tag):
            if part:
                _token(tokens, "n", part)


def _is_title(key: Optional[str], owner: Optional[dict]) -> bool:
    """Titre de set d'objets (`title` d'un objet à `blocks`) ou de page de runes (`name`)."""
    if owner is None:
        return False
    return (key == "title" and "blocks" in owner) or (key == "name" and "primaryStyleId" in owner)


def _is_champion_field(key: Optional[str], owner: Optional[dict]) -> bool:
    """Champ qui nomme un champion ou un skin (jamais une identité à remplacer)."""
    if key is not None and ("champ" in key.lower() or "skin" in key.lower()):
        return True
    return owner is not None and "alias" in owner


def _rewrite(
    value: Any,
    tokens: Dict[str, Dict[str, str]],
    key: Optional[str] = None,
    owner: Optional[dict] = None,
) -> Any:
    """Second passage : valeurs égales à une identité connue, `riotId`, titres, UUID."""
    if isinstance(value, list):
        return [_rewrite(item, tokens, key, owner) for item in value]
    if isinstance(value, dict):
        return {name: _rewrite(item, tokens, name, value) for name, item in value.items()}
    if not isinstance(value, str) or not value:
        return value
    if key == "riotId" and "#" in value:
        name, _, tag = value.rpartition("#")
        if name and tag:
            return f"{_token(tokens, 'n', name)}#{_token(tokens, 'n', tag)}"
    if _is_title(key, owner):
        return value if value.startswith(_OWN_TITLE_PREFIX) else _token(tokens, "s", value)
    if not _is_champion_field(key, owner):
        # Égalité entière seulement : jamais une sous-chaîne (un pseudo court peut être dans un mot).
        for kind in ("p", "n"):
            if value in tokens.get(kind, {}):
                return tokens[kind][value]
    return _UUID.sub(lambda m: _token(tokens, "u", m.group(0)), value)


def _puuid_leak(value: Any) -> Optional[str]:
    """Un `puuid` qui n'est pas un jeton `pNNNN`, ou None."""
    if isinstance(value, dict):
        for name, item in value.items():
            if name == "puuid" and item not in (None, ""):
                if not (isinstance(item, str) and _PUUID_TOKEN.fullmatch(item)):
                    return "puuid hors jeton"
            leak = _puuid_leak(item)
            if leak:
                return leak
    elif isinstance(value, list):
        for item in value:
            leak = _puuid_leak(item)
            if leak:
                return leak
    return None


def _find_leak(path: Path) -> Optional[str]:
    """Décrit la première identité encore lisible dans le fichier relu, ou None."""
    with gzip.open(path, "rt", encoding="utf-8") as handle:
        return _find_leak_in(handle.read())


def _find_leak_in(text: str) -> Optional[str]:
    """Décrit la première identité encore lisible dans un enregistrement, ou None."""
    if _UUID.search(text):
        return "UUID"
    if _LONG_ID.search(text):
        return "suite de 78 caractères"
    for row in text.splitlines():
        leak = _puuid_leak(json.loads(row))
        if leak:
            return leak
    return None


def _game_id(session: Any) -> Optional[int]:
    """`gameData.gameId` de la session gameflow, ou None."""
    data = session.get("gameData") if isinstance(session, dict) else None
    game = data.get("gameId") if isinstance(data, dict) else None
    return game if isinstance(game, int) else None


class ReadOnlyLcu:
    """Accès au client réservé aux GET : toute autre méthode lève (lecture seule, SPEC-66 §4.3)."""

    def __init__(self, lcu: LCUClient) -> None:
        self._lcu = lcu

    def request(self, method: str, path: str) -> Tuple[Optional[int], Any]:
        """(code HTTP ou None, corps) d'un GET ; relit les identifiants si le client ne répond plus."""
        if method != "GET":
            raise PermissionError(f"méthode {method} refusée : l'enregistreur ne lit qu'en GET")
        body = self._lcu._make_request(path, "GET")  # pylint: disable=protected-access
        status = self._lcu.last_status_code
        if status is None:
            self._lcu.credentials = self._lcu.find_lcu_credentials()
        return status, body


class _Capture:
    """Un fichier de partie : anonymise chaque document, l'écrit, puis le relit à la fermeture."""

    def __init__(self, path: Path, clock: Callable[[], float]) -> None:
        self.path = path
        self._clock = clock
        self._start = clock()
        self._lock = threading.Lock()
        # 0 = joueur masqué, pas une identité : sans cette entrée, `begIndex=0` deviendrait un jeton.
        self._tokens: Dict[str, Dict[str, str]] = {"n": {"0": "0"}}
        self._path_ids: Set[str] = set()
        self._last: Dict[str, Tuple[Optional[int], Any]] = {}
        self._file = gzip.open(path, "wt", encoding="utf-8", newline="\n")
        self._emit({"v": FORMAT_VERSION, "start_ms": int(time.time() * 1000)})

    def _emit(self, row: dict) -> None:
        """Écrit une ligne ; sans effet après `close` (un événement WebSocket peut arriver tard)."""
        if not self._file.closed:
            self._file.write(json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n")

    def _at(self) -> int:
        return round((self._clock() - self._start) * 1000)

    def change(self, key: str, path: str, status: Optional[int], body: Any) -> None:
        """Écrit la réponse de `path` si elle diffère de la dernière écrite sous `key`."""
        with self._lock:
            if key in self._last and self._last[key] == (status, body):
                return
            self._last[key] = (status, body)
            anonymized = self._doc(body)
            self._emit(
                {"t": self._at(), "get": self._path(path), "status": status, "body": anonymized}
            )

    def ws(self, uri: str, event_type: Any, data: Any) -> None:
        """Écrit un événement WebSocket."""
        with self._lock:
            self._emit(
                {
                    "t": self._at(),
                    "ws": self._path(uri),
                    "type": event_type,
                    "data": self._doc(data),
                }
            )

    def _doc(self, value: Any) -> Any:
        """Anonymise un document : secrets retirés, identités collectées, puis remplacées."""
        value = _strip_secrets(value)
        _collect(value, self._tokens, self._path_ids)
        value = anonymize(value, self._tokens)
        return _rewrite(value, self._tokens)

    def _path(self, path: str) -> str:
        """Chemin anonymisé : `puuid` et `summonerId` en segment entier, puis UUID."""
        parts = re.split(r"([/?&=])", path)
        joined = "".join(self._id_token(p) if p and p in self._path_ids else p for p in parts)
        return _UUID.sub(lambda m: _token(self._tokens, "u", m.group(0)), joined)

    def _id_token(self, raw: str) -> str:
        """Jeton d'un identifiant déjà vu dans un document (même jeton que dans le corps)."""
        for kind in ("p", "n"):
            if raw in self._tokens.get(kind, {}):
                return self._tokens[kind][raw]
        return _token(self._tokens, "n", raw)

    def close(self) -> bool:
        """Ferme le fichier, le relit ; le supprime et renvoie False si une identité subsiste."""
        with self._lock:
            self._file.close()
        leak = _find_leak(self.path)
        if leak is None:
            print(f"[OK] Partie enregistrée : {self.path}")
            return True
        self.path.unlink()
        print(f"[ERREUR] {self.path.name} supprimé : {leak} non anonymisé")
        return False


class Recorder:
    """Relève le client pendant une partie.

    Ouverture au premier `ReadyCheck` ou `ChampSelect` ; fermeture 60 s après la sortie de la famille
    post, ou au retour au lobby s'il n'y a pas eu de partie (esquive). Sert aussi de bus à `LcuEvents`
    (seul `publish` est appelé).
    """

    def __init__(
        self,
        client: ReadOnlyLcu,
        out_dir: Path,
        clock: Callable[[], float] = time.monotonic,
        live: Callable[[], Optional[dict]] = live_fetch,
        names: Optional[Dict[int, str]] = None,
    ) -> None:
        """`names` : nom de champion par identifiant, pour les pages OneTricks de fin de draft."""
        self._client = client
        self._out = out_dir
        self._clock = clock
        self._live = live
        self._names = names or {}
        self._lock = threading.Lock()
        self._capture: Optional[_Capture] = None
        self._reset()

    def _reset(self) -> None:
        """État propre à une partie."""
        self._last_at: Dict[str, float] = {}
        self._last_post_at: Optional[float] = None
        self._game_id: Optional[int] = None
        self._champ_select: Optional[dict] = None
        self._draft_done = False

    def publish(self, _topic: str, event: dict) -> None:
        """Un événement WebSocket ; `/lol-chat` jamais écrit."""
        uri = str(event.get("uri", ""))
        if uri.startswith(CHAT_PREFIX):
            return
        with self._lock:
            capture = self._capture
        if capture is not None:
            capture.ws(uri, event.get("eventType"), event.get("data"))

    def run(self, ticks: Optional[int] = None, sleep: Callable[[float], None] = time.sleep) -> None:
        """Tours jusqu'à Ctrl+C (ou `ticks` tours, pour les tests) ; une erreur ne coupe pas le relevé."""
        count = 0
        while ticks is None or count < ticks:
            try:
                self.tick()
            except Exception as exc:  # pylint: disable=broad-exception-caught
                print(f"[ALERTE] tour ignoré : {exc}")
            count += 1
            sleep(TICK_S)

    def tick(self) -> None:
        """Un tour : lit la phase, ouvre ou ferme la partie, relève les points de la phase."""
        status, phase = self._client.request("GET", PHASE)
        if self._capture is None:
            if phase not in START_PHASES:
                return
            self._open()
        now = self._clock()
        self._record(PHASE, PHASE, status, phase)
        self._game_id = _game_id(self._poll(SESSION)) or self._game_id
        if phase in POST_PHASES:
            self._last_post_at = now
            self._poll(END_OF_GAME)
            self._poll(LP_CHANGE)
        if phase == "ReadyCheck":
            self._poll(READY_CHECK)
        if phase == "ChampSelect":
            self._champ_select_tick(now)
        if phase in GAME_PHASES and self._due("live", LIVE_POLL_S, now):
            self._live_tick()
        if self._in_post_window(now) and self._due("post", HISTORY_POLL_S, now):
            self._ranked_and_history()
        if phase != "ChampSelect" and self._champ_select is not None and not self._draft_done:
            self._draft_end()
        if self._over(phase, now):
            self._close()

    def shutdown(self) -> None:
        """Ferme le fichier en cours sans relever les points de fin (Ctrl+C)."""
        with self._lock:
            capture, self._capture = self._capture, None
        if capture is not None:
            capture.close()

    def _open(self) -> None:
        self._out.mkdir(parents=True, exist_ok=True)
        stamp = time.strftime("%Y%m%d_%H%M%S")
        path = self._out / f"{stamp}.jsonl.gz"
        number = 2
        while path.exists():
            path = self._out / f"{stamp}_{number}.jsonl.gz"
            number += 1
        self._reset()
        capture = _Capture(path, self._clock)
        with self._lock:
            self._capture = capture
        print(f"[INFO] Partie ouverte : {path}")
        self._poll(CURRENT_SUMMONER)  # la boucle rejouée lit le compte avant la draft
        self._ranked_and_history()

    def _close(self) -> None:
        """Ferme la partie ; après la partie, `games/{id}` et `game-timelines/{id}`, une fois."""
        if self._last_post_at is not None and self._game_id is not None:
            self._poll(GAME.format(id=self._game_id))
            self._poll(TIMELINE.format(id=self._game_id))
        with self._lock:
            capture, self._capture = self._capture, None
        self._reset()
        if capture is not None:
            capture.close()

    def _over(self, phase: Optional[str], now: float) -> bool:
        if self._last_post_at is None:
            return phase in LOBBY_PHASES
        return phase not in POST_PHASES and now - self._last_post_at >= POST_TAIL_S

    def _in_post_window(self, now: float) -> bool:
        return self._last_post_at is not None and now - self._last_post_at <= POST_TAIL_S

    def _due(self, name: str, period: float, now: float) -> bool:
        """Vrai si `period` secondes ont passé depuis le dernier passage (le premier passe toujours)."""
        last = self._last_at.get(name)
        if last is not None and now - last < period:
            return False
        self._last_at[name] = now
        return True

    def _request(self, path: str) -> Tuple[Optional[int], Any]:
        return self._client.request("GET", path)

    def _poll(self, path: str, key: Optional[str] = None) -> Any:
        status, body = self._request(path)
        self._record(key or path, path, status, body)
        return body

    def _record(self, key: str, path: str, status: Optional[int], body: Any) -> None:
        with self._lock:
            capture = self._capture
        if capture is not None:
            capture.change(key, path, status, body)

    def _champ_select_tick(self, now: float) -> None:
        session = self._poll(CHAMP_SELECT)
        if isinstance(session, dict):
            self._champ_select = session
        if not self._due("champ_select_slow", CHAMP_SELECT_SLOW_S, now):
            return
        summoner = self._poll(CURRENT_SUMMONER)
        for path in (OWNED, STYLES, PAGES, INVENTORY):
            self._poll(path)
        summoner_id = summoner.get("summonerId") if isinstance(summoner, dict) else None
        if summoner_id is not None:
            self._poll(ITEM_SETS.format(id=summoner_id))

    def _live_tick(self) -> None:
        body = self._live()
        self._record(LIVE_KEY, LIVE_KEY, None if body is None else 200, body)

    def _ranked_and_history(self) -> None:
        self._poll(RANKED)
        for end in HISTORY_ENDS:
            self._poll(HISTORY.format(end=end))

    def _draft_end(self) -> None:
        """Fin de draft : page OneTricks du champion à mon poste, puis une par champion ennemi."""
        self._draft_done = True
        session = self._champ_select or {}
        local = session.get("localPlayerCellId")
        me = next((p for p in session.get("myTeam") or [] if p.get("cellId") == local), None)
        if me is None:
            return
        champion = self._names.get(me.get("championId"))
        if champion is None:
            return
        lane = LCU_POSITION_TO_LANE.get(me.get("assignedPosition"))
        self._onetricks_page(champion, lane, None)
        for enemy in session.get("theirTeam") or []:
            opponent = self._names.get(enemy.get("championId"))
            if opponent:
                self._onetricks_page(champion, lane, opponent)

    def _onetricks_page(self, champion: str, lane: Optional[str], opponent: Optional[str]) -> None:
        """Rangée sous `onetricks:<champion>:<poste>:<adversaire>` ; None si la page est absente."""
        key = f"onetricks:{champion}:{lane or ''}:{opponent or ''}"
        try:
            page = get_page(champion, lane, opponent)
        except Exception as exc:  # pylint: disable=broad-exception-caught
            print(f"[ALERTE] page OneTricks {key} indisponible : {exc}")
            page = None
        self._record(key, key, 200 if page else None, page)


def main(argv: Optional[List[str]] = None) -> int:
    """Attend le client, relève les parties jusqu'à Ctrl+C."""
    parser = argparse.ArgumentParser(
        description="Enregistre les parties du client LoL (lecture seule)."
    )
    parser.add_argument("--out", type=Path, default=OUT_DIR, help="dossier de sortie")
    args = parser.parse_args(argv)

    lcu = LCUClient()
    db = Database(config.DATABASE_PATH)
    db.connect_read_only()
    names = db.get_all_champion_names()
    db.close()
    recorder = Recorder(ReadOnlyLcu(lcu), args.out, names=names)
    events = LcuEvents(recorder, lcu.find_lcu_credentials)
    events.start()
    print(f"[INFO] Enregistreur lancé, sortie dans {args.out} : Ctrl+C arrête")
    try:
        recorder.run()
    except KeyboardInterrupt:
        pass
    finally:
        events.stop()
        recorder.shutdown()
    return 0


if __name__ == "__main__":
    sys.exit(main())
