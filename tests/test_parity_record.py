"""Tests de l'enregistreur `scripts/parity/record_lcu.py` (SPEC-66 §4.3, tâche 350).

Faux client, horloge simulée, sorties dans `tmp_path` : aucune requête réelle, ni `data/`, ni `logs/`.
"""

import gzip
import json
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

import pytest

from scripts.parity import record_lcu as rl

UUID = "6f1c0b52-2d7e-4a1e-9c3b-5e8f0a1d2c3b"
SECRET = "SECRETPW123"
OTHER_UUID = "0b9e7c41-5a2d-4f3e-8d6c-1a2b3c4d5e6f"


class FakeClock:
    """Horloge simulée, en secondes."""

    def __init__(self) -> None:
        self.now = 1000.0

    def __call__(self) -> float:
        return self.now

    def advance(self, seconds: float) -> None:
        self.now += seconds


class FakeLcu:
    """Faux client : `routes` donne (code, corps) par chemin ; un chemin absent ne répond pas."""

    def __init__(self, routes: Dict[str, Tuple[Optional[int], Any]]) -> None:
        self.routes = routes
        self.paths: List[str] = []

    def request(self, method: str, path: str) -> Tuple[Optional[int], Any]:
        assert method == "GET"
        self.paths.append(path)
        return self.routes.get(path, (None, None))


def _rows(path: Path) -> List[dict]:
    """Lignes d'un fichier de partie, en-tête compris."""
    with gzip.open(path, "rt", encoding="utf-8") as handle:
        return [json.loads(line) for line in handle.read().splitlines()]


def _text(path: Path) -> str:
    with gzip.open(path, "rt", encoding="utf-8") as handle:
        return handle.read()


def _gets(rows: List[dict], get: str) -> List[dict]:
    return [row for row in rows if row.get("get") == get]


def _base_routes(phase: str = "ChampSelect") -> Dict[str, Tuple[Optional[int], Any]]:
    """Client qui répond à tout, en champ de sélection, avec une identité complète."""
    return {
        rl.PHASE: (200, phase),
        rl.SESSION: (200, {"gameData": {"gameId": 7, "chatDetails": {"x": 1}}}),
        rl.CHAMP_SELECT: (200, {"localPlayerCellId": 0, "myTeam": []}),
        rl.CURRENT_SUMMONER: (
            200,
            {
                "summonerId": 42,
                "summonerName": "Alpha",
                "riotIdGameName": "Alpha",
                "riotIdTagLine": "EUW",
                "puuid": UUID,
            },
        ),
        rl.OWNED: (200, [{"alias": "Yorick", "name": "Yorick", "id": 1}]),
        rl.STYLES: (200, []),
        rl.PAGES: (200, [{"id": 3, "name": "Ma page", "primaryStyleId": 8000}]),
        rl.INVENTORY: (200, {"ownedPageCount": 2}),
        rl.ITEM_SETS.format(id=42): (200, {"itemSets": []}),
    }


def _recorder(
    tmp_path: Path,
    lcu: FakeLcu,
    clock: FakeClock,
    live: Any = lambda: None,
    names: Optional[Dict[int, str]] = None,
) -> rl.Recorder:
    return rl.Recorder(lcu, tmp_path, clock=clock, live=live, names=names)


def _only_file(tmp_path: Path) -> Path:
    files = sorted(tmp_path.glob("*.jsonl.gz"))
    assert len(files) == 1, files
    return files[0]


def test_ecrit_au_changement_seulement(tmp_path):
    clock = FakeClock()
    lcu = FakeLcu(_base_routes())
    recorder = _recorder(tmp_path, lcu, clock)

    recorder.tick()
    clock.advance(1)
    recorder.tick()
    lcu.routes[rl.CHAMP_SELECT] = (
        200,
        {"localPlayerCellId": 0, "myTeam": [{"cellId": 0}]},
    )
    clock.advance(1)
    recorder.tick()
    recorder.shutdown()

    rows = _rows(_only_file(tmp_path))
    assert rows[0] == {"v": 1, "start_ms": rows[0]["start_ms"]}
    session_rows = _gets(rows, rl.CHAMP_SELECT)
    assert len(session_rows) == 2  # premier relevé, puis le changement ; pas le tour intermédiaire
    assert len(_gets(rows, rl.PHASE)) == 1


def test_meme_identite_meme_jeton_entre_sources(tmp_path):
    clock = FakeClock()
    lcu = FakeLcu(_base_routes())
    live = {
        "allPlayers": [{"riotId": "Alpha#EUW", "summonerName": "Alpha", "team": "ORDER"}],
        "events": {"Events": [{"KillerName": "Alpha", "VictimName": "Beta", "Assisters": []}]},
    }
    recorder = _recorder(tmp_path, lcu, clock, live=lambda: live)

    recorder.tick()
    lcu.routes[rl.PHASE] = (200, "InProgress")
    clock.advance(6)
    recorder.tick()
    recorder.shutdown()

    text = _text(_only_file(tmp_path))
    rows = _rows(_only_file(tmp_path))
    summoner = _gets(rows, rl.CURRENT_SUMMONER)[0]["body"]
    token = summoner["summonerName"]
    assert token.startswith("n") and token != "Alpha"
    assert summoner["riotIdGameName"] == token
    assert "Alpha" not in text and "Beta" not in text and "EUW" not in text

    live_row = _gets(rows, rl.LIVE_KEY)[0]["body"]
    assert live_row["allPlayers"][0]["summonerName"] == token
    assert live_row["allPlayers"][0]["riotId"] == f"{token}#{summoner['riotIdTagLine']}"
    event = live_row["events"]["Events"][0]
    assert event["KillerName"] == token

    # summonerId est un entier avant anonymisation et un jeton ensuite : le chemin le porte aussi.
    item_sets = [r for r in rows if r.get("get", "").startswith("/lol-item-sets")]
    assert item_sets[0]["get"] == f"/lol-item-sets/v1/item-sets/{summoner['summonerId']}/sets"


def test_chat_et_secrets_absents(tmp_path):
    clock = FakeClock()
    routes = _base_routes()
    routes[rl.SESSION] = (
        200,
        {
            "gameData": {
                "gameId": 7,
                "multiUserChatPassword": SECRET,
                "password": SECRET,  # salle d'une partie personnalisée
                "chatDetails": {"mucJwtDto": {"jwt": SECRET}},
                "spectatorEncryptionKey": SECRET,
                "spectatorIpAddress": "203.0.113.9",
            }
        },
    )
    recorder = _recorder(tmp_path, FakeLcu(routes), clock)

    recorder.tick()
    recorder.publish(
        "lcu", {"uri": "/lol-chat/v1/me", "eventType": "Update", "data": {"a": SECRET}}
    )
    recorder.publish("lcu", {"uri": "/lol-gameflow/v1/session", "eventType": "Update", "data": {}})
    recorder.shutdown()

    text = _text(_only_file(tmp_path))
    for leak in (
        SECRET,
        "203.0.113.9",
        "chatDetails",
        "mucJwtDto",
        "spectator",
        "/lol-chat",
    ):
        assert leak not in text
    assert "/lol-gameflow/v1/session" in text  # l'événement hors chat est gardé


def test_garde_finale_supprime_le_fichier(tmp_path):
    capture = rl._Capture(tmp_path / "fuite.jsonl.gz", FakeClock())
    capture._emit(
        {"t": 0, "get": "/x", "status": 200, "body": {"puuid": UUID}}
    )  # sans anonymisation

    assert capture.close() is False
    assert not (tmp_path / "fuite.jsonl.gz").exists()


def test_garde_finale_refuse_une_suite_de_78_caracteres(tmp_path):
    capture = rl._Capture(tmp_path / "longue.jsonl.gz", FakeClock())
    capture._emit({"t": 0, "get": "/x", "status": 200, "body": {"x": "A" * 78}})

    assert capture.close() is False
    assert not (tmp_path / "longue.jsonl.gz").exists()


def test_seul_get_est_permis():
    class RawLcu:
        def __init__(self) -> None:
            self.calls: List[str] = []
            self.last_status_code: Optional[int] = None
            self.credentials = None

        def _make_request(self, endpoint, method="GET", data=None):
            self.calls.append(method)
            self.last_status_code = 200
            return {}

        def find_lcu_credentials(self):
            return None

    raw = RawLcu()
    wrapper = rl.ReadOnlyLcu(raw)
    with pytest.raises(PermissionError):
        wrapper.request("POST", "/lol-lobby/v2/lobby")
    assert raw.calls == []

    assert wrapper.request("GET", "/x") == (200, {})
    assert raw.calls == ["GET"]


def test_esquive_ferme_au_retour_au_lobby(tmp_path):
    clock = FakeClock()
    lcu = FakeLcu(_base_routes(phase="ReadyCheck"))
    recorder = _recorder(tmp_path, lcu, clock)

    recorder.tick()
    assert recorder._capture is not None
    lcu.routes[rl.PHASE] = (200, "Lobby")
    clock.advance(1)
    recorder.tick()

    assert recorder._capture is None
    assert len(list(tmp_path.glob("*.jsonl.gz"))) == 1
    # Le compte est relevé dès l'ouverture : le rejeu en a besoin avant la draft.
    assert len(_gets(_rows(_only_file(tmp_path)), rl.CURRENT_SUMMONER)) == 1


def test_deux_parties_deux_fichiers(tmp_path):
    clock = FakeClock()
    lcu = FakeLcu(_base_routes(phase="ReadyCheck"))
    recorder = _recorder(tmp_path, lcu, clock)

    phases = [
        ("ChampSelect", 0),
        ("InProgress", 30),
        ("EndOfGame", 30),
        ("Lobby", 30),  # 30 s après la fin : encore ouvert
        ("Lobby", 40),  # 70 s après la fin : fermé
        ("ReadyCheck", 30),  # seconde partie
    ]
    for phase, delay in phases:
        clock.advance(delay)
        lcu.routes[rl.PHASE] = (200, phase)
        recorder.tick()
    recorder.shutdown()

    files = sorted(tmp_path.glob("*.jsonl.gz"))
    assert len(files) == 2
    first = _rows(files[0])
    assert _gets(first, rl.GAME.format(id=7)) or _gets(first, rl.TIMELINE.format(id=7))


def test_pages_onetricks_fin_de_draft(tmp_path, monkeypatch):
    clock = FakeClock()
    routes = _base_routes()
    routes[rl.CHAMP_SELECT] = (
        200,
        {
            "localPlayerCellId": 0,
            "myTeam": [{"cellId": 0, "championId": 1, "assignedPosition": "jungle"}],
            "theirTeam": [{"cellId": 5, "championId": 2, "assignedPosition": "jungle"}],
        },
    )
    lcu = FakeLcu(routes)
    calls: List[tuple] = []

    def fake_page(champion, lane, opponent=None):
        calls.append((champion, lane, opponent))
        return None if opponent else {"champion": champion}

    monkeypatch.setattr(rl, "get_page", fake_page)
    recorder = _recorder(tmp_path, lcu, clock, names={1: "Yorick", 2: "Irelia"})

    recorder.tick()
    lcu.routes[rl.PHASE] = (200, "GameStart")
    clock.advance(1)
    recorder.tick()
    recorder.shutdown()

    assert calls == [("Yorick", "jungle", None), ("Yorick", "jungle", "Irelia")]
    rows = _rows(_only_file(tmp_path))
    general = _gets(rows, "onetricks:Yorick:jungle:")[0]
    assert general["body"] == {"champion": "Yorick"} and general["status"] == 200
    duel = _gets(rows, "onetricks:Yorick:jungle:Irelia")[0]
    assert duel["body"] is None and duel["status"] is None


def test_anonymisation_collecte_avant_remplacement(tmp_path):
    capture = rl._Capture(tmp_path / "a.jsonl.gz", FakeClock())
    doc = {
        "Events": [{"KillerName": "Alpha"}],  # vu avant le joueur qui le définit
        "allPlayers": [{"summonerName": "Alpha", "puuid": UUID}],
    }
    out = capture._doc(doc)

    token = out["allPlayers"][0]["summonerName"]
    assert out["Events"][0]["KillerName"] == token
    assert "Alpha" not in json.dumps(out)
    capture.close()


def test_pas_de_remplacement_de_sous_chaine_ni_de_champion(tmp_path):
    capture = rl._Capture(tmp_path / "b.jsonl.gz", FakeClock())
    capture._doc({"summonerName": "Yorick", "gameName": "Ali"})
    out = capture._doc(
        {
            "owned": [{"alias": "Yorick", "name": "Yorick"}],
            "text": "Alibaba",
            "championName": "Yorick",
        }
    )

    assert out["owned"][0] == {"alias": "Yorick", "name": "Yorick"}
    assert out["text"] == "Alibaba"
    assert out["championName"] == "Yorick"
    capture.close()


def test_titres_uuid_et_chemin_puuid(tmp_path):
    capture = rl._Capture(tmp_path / "c.jsonl.gz", FakeClock())
    out = capture._doc(
        {
            "puuid": UUID,
            "itemSets": [
                {"uid": OTHER_UUID, "title": "Ma build", "blocks": []},
                {"uid": "ls", "title": "LS Standard", "blocks": []},
            ],
        }
    )

    assert out["itemSets"][0]["title"].startswith("s")
    assert out["itemSets"][1]["title"] == "LS Standard"
    assert out["itemSets"][0]["uid"].startswith("u")
    assert out["puuid"].startswith("p")
    assert capture._path(f"/lol-match-history/v1/products/lol/{UUID}/matches") == (
        f"/lol-match-history/v1/products/lol/{out['puuid']}/matches"
    )
    capture.close()


def test_joueur_masque_ne_change_pas_les_chemins(tmp_path):
    capture = rl._Capture(tmp_path / "d.jsonl.gz", FakeClock())
    capture._doc({"theirTeam": [{"cellId": 5, "summonerId": 0, "puuid": ""}]})

    path = rl.HISTORY.format(end=9)
    assert capture._path(path) == path
    assert capture._doc({"division": "0"}) == {"division": "0"}
    capture.close()


def test_enregistrements_commites_sans_identite():
    """Critère 6 de SPEC-66, que `rg` ne vérifie pas dans un fichier compressé."""
    paths = sorted((rl.PROJECT_ROOT / "tests/fixtures/parity/lcu").glob("*.jsonl*"))
    assert paths
    for path in paths:
        opener = gzip.open if path.suffix == ".gz" else open
        with opener(path, "rt", encoding="utf-8") as handle:
            assert rl._find_leak_in(handle.read()) is None, path.name
