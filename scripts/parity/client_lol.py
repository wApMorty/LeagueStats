"""Sonde `client_lol` : les écrans Profil, Historique, Collection, Social et Lobby du client (SPEC-68 §4, tâches
373 a et 373 b).

`read_profile`, `read_history`, `read_game`, `read_collection` et `read_social` de `src/client/` (`profil.py`,
`historique.py`, `collection.py`, `social.py`), enveloppés comme la route `screen` de `app.py` : une lecture qui
échoue ou une forme inattendue (`KeyError`, `TypeError`, `ValueError`, `IndexError`, `AttributeError`) donne
`{"state": "unavailable"}`. Un cas donne les réponses du client par chemin (`replies`, `null` ou absente : le
client ne répond pas), les champions connus de Data Dragon, l'instant (`now_s`, secondes Unix) et les parties
capturées ; la sortie est la vue, telle que Rust la porte (`ls_domain::view`). Entrée discriminée par `op`
(`profile`, `history`, `game`, `collection`, `social`, `lobby`).

Les ops du lobby (373 b) n'ont que `replies` : `lobby` rend la vue de `read_lobby` ; `lobby_create`
(`queue_id`), `lobby_leave` et `lobby_positions` (`first`, `second`) rendent ce que la route de `app.py`
répond (`{"ok": true}`, ou `{"detail": …}` d'un 409) et les écritures envoyées au client
(`[méthode, chemin, corps]`) : `accepts` faux, le client les refuse. Un refus n'écrit jamais.

Les réponses sont celles figées de `scripts/demo/lcu/` (données **fictives** : « Démo », « Alpha », `puuid-test-…`),
variées pour chaque cas ; aucun nom d'invocateur, Riot ID ni PUUID réel. Client fermé : cas de test de
`ls-app` (aucune lecture), la sonde suppose le client ouvert.

Écarts de Rust, hors de la sonde : `stops` et `color` d'une file du profil, `in_game` et `group` d'un ami, que le
gabarit ne lit pas, ne sont pas portés (la sonde les retire). `ls-app/tests/parity_client.rs` rejoue les cas.
"""

import copy
import json
import shutil
import sqlite3
from datetime import datetime, timezone
from pathlib import Path
from types import SimpleNamespace
from typing import Any, Callable, Iterable, Optional

from scripts.parity import client_ingame
from src.client import collection, historique, lobby, profil, social
from src.client.draft_view import Champions
from src.client.draft_actions import Refusal

ROOT = Path(__file__).resolve().parents[2]
LCU = ROOT / "scripts" / "demo" / "lcu"
FORMAT = "%Y-%m-%d %H:%M:%S"
NOW = datetime(2026, 10, 6, 12, 0, 0, tzinfo=timezone.utc)  # le lendemain des parties de la démo
NOW_S = int(NOW.timestamp())
MATCHES = historique.MATCHES.format(last=19)
CHAT_ME, CHAT_FRIENDS, CHAT_CONVERSATIONS = (
    social.ME,
    social.FRIENDS,
    social.CONVERSATIONS,
)
ME = "puuid-test-0001"  # le joueur de `scripts/demo/lcu/`
# `calibration.json`, `user_prefs.json` et `*.db` sont ignorés par git : les scènes de démo ne portent pas ces noms.
DEMO_VIEWS = {
    "lobby": "lobby",
    "lobby-choix": "lobby",
    "profil": "profile",
    "historique": "history",
    "historique-partie": "history_game",
    "collection": "collection",
    "social": "social",
}
DEMO_OPS = {
    "historique-partie": "game"
}  # l'opération de la sonde, quand elle n'a pas le nom de la commande
DEMO_SCENES = tuple(DEMO_VIEWS)
LOBBY_SCENES = (
    "lobby",
    "lobby-choix",
)  # `lobby` : en file (scène `file` du faux client) ; `lobby-choix` : hors lobby
DEMO_ACCOUNT_DB = "demo-client.db"


STATS = (
    "kills deaths assists champLevel totalMinionsKilled neutralMinionsKilled goldEarned "
    "totalDamageDealtToChampions visionScore win item0 item1 item2 item3 item4 item5 item6"
).split()


def _slim(game: dict[str, Any]) -> dict[str, Any]:
    """La partie réduite à ce que les écrans lisent, pour que la sonde reste compacte : les statistiques de
    `STATS`, sans sorts ni lane."""
    for participant in game["participants"]:
        participant["stats"] = {key: participant["stats"][key] for key in STATS}
        for key in ("spell1Id", "spell2Id", "timeline"):
            participant.pop(key, None)
    return game


def _fixture(name: str) -> Any:
    """La réponse figée `scripts/demo/lcu/<name>.json`, réduite à ce que les écrans lisent si elle est lourde."""
    reply = json.loads((LCU / f"{name}.json").read_text(encoding="utf-8"))
    if name == "game_detail":
        _slim(reply)
    elif (
        name == "match_history"
    ):  # la liste ne lit que le joueur, premier participant de chaque partie
        for game in reply["games"]["games"]:
            game["participants"] = game["participants"][:1]
            game.pop("participantIdentities", None)
            _slim(game)
    elif name == "ranked_stats":  # l'écran ne lit que `queues`
        reply = {"queues": reply["queues"]}
    return reply


class Replies:
    """Un `LcuProxy` qui répond ce que le cas dit : `get` rend `None` pour un chemin sans réponse, `send`
    note l'écriture et la refuse (`None`) si le cas le dit."""

    def __init__(self, replies: dict[str, Any], accepts: bool = True) -> None:
        self._replies = copy.deepcopy(replies)
        self._accepts = accepts
        self.writes: list[list[Any]] = []

    def get(self, endpoint: str) -> Optional[Any]:
        """La réponse du client à `endpoint`, ou `None`."""
        return self._replies.get(endpoint)

    def send(self, method: str, endpoint: str, data: Optional[dict] = None) -> Optional[Any]:
        """L'écriture, notée ; `{}` si le client l'accepte."""
        self.writes.append([method.upper(), endpoint, data])
        return {} if self._accepts else None


def screened(read: Callable[[], Optional[dict]]) -> dict:
    """La route `screen` de `app.py` pour un client ouvert."""
    try:
        view = read()
    except (KeyError, TypeError, ValueError, IndexError, AttributeError):
        view = None
    return view or {"state": "unavailable"}


def _champions(rows: Iterable[Iterable[Any]]) -> Champions:
    return Champions(
        SimpleNamespace(
            champions=lambda: [
                {"key": key, "id": ddragon, "name": name, "tags": []} for key, ddragon, name in rows
            ]
        )
    )


def shaped(view: dict) -> dict:
    """La vue du Python telle que Rust la porte : sans les clés que le gabarit ne lit pas."""
    for card in view.get("queues") or []:
        card.pop("stops", None)
        card.pop("color", None)
    for group in ("in_game", "online", "offline"):
        for friend in view.get(group, []):
            friend.pop("in_game", None)
            friend.pop("group", None)
    return view


LOBBY_ACTIONS = {
    "lobby_create": lambda proxy, case: lobby.create(proxy, case["queue_id"]),
    "lobby_leave": lambda proxy, case: lobby.leave(proxy),
    "lobby_positions": lambda proxy, case: lobby.set_positions(
        proxy, case["first"], case["second"]
    ),
}


def lobby_output(case: dict[str, Any]) -> dict:
    """Le cas du lobby : la vue de `read_lobby` (sans les clés que le gabarit ne lit pas), ou la réponse de
    la route d'écriture (`lobby_action` de `app.py`) et les écritures envoyées."""
    proxy = Replies(case["replies"], case["accepts"])
    if case["op"] == "lobby":
        view = screened(lambda: lobby.read_lobby(proxy))
        if "positions" in view:
            view["positions"].pop("options")
        for key in ("state", "elapsed", "estimated"):
            (view.get("search") or {}).pop(key, None)
        return view
    try:
        LOBBY_ACTIONS[case["op"]](proxy, case)
        result: dict[str, Any] = {"ok": True}
    except Refusal as refusal:
        result = {"detail": str(refusal)}
    except (KeyError, TypeError, ValueError, IndexError, AttributeError):
        result = {"detail": "Réponse inattendue du client LoL"}
    return {"result": result, "writes": proxy.writes}


def view_of(case: dict[str, Any]) -> dict:
    """La vue du cas, par la fonction de lecture de l'écran."""
    if case["op"].startswith("lobby"):
        return lobby_output(case)
    proxy = Replies(case["replies"])
    champions = _champions(case["champions"])
    captured = set(case["captured"])
    now = datetime.fromtimestamp(case["now_s"], timezone.utc)
    vue = case["view"] if case["view"] in dict(collection.VIEWS) else "champions"
    reads: dict[str, Callable[[], Optional[dict]]] = {
        "profile": lambda: profil.read_profile(proxy),
        "history": lambda: historique.read_history(proxy, captured, champions, now),
        "game": lambda: historique.read_game(proxy, case["game_id"], captured, champions, now),
        "collection": lambda: collection.read_collection(proxy, vue, case["role"], champions),
        "social": lambda: social.read_social(proxy, champions),
    }
    read = reads[case["op"]]
    return shaped(screened(read))


# --- Les cas ---


def _champion_ids(node: Any, found: Optional[set[int]] = None) -> set[int]:
    """Les identifiants de champion qu'une réponse du client cite (partie, set d'objets, possédés, ami)."""
    found = set() if found is None else found
    if isinstance(node, dict):
        for key, value in node.items():
            if key == "championId" and str(value).isdigit():
                found.add(int(value))
            elif key == "associatedChampions":
                found.update(i for i in value if isinstance(i, int))
            else:
                _champion_ids(value, found)
        if "roles" in node and isinstance(node.get("id"), int):
            found.add(node["id"])
    elif isinstance(node, list):
        for item in node:
            _champion_ids(item, found)
    return found


def _case(
    conn: sqlite3.Connection,
    label: str,
    op: str,
    replies: dict[str, Any],
    **fields: Any,
) -> dict[str, Any]:
    """Un cas : les champions de `parity.db` que ses réponses citent, hors `unknown` (laissés inconnus)."""
    unknown = set(fields.pop("unknown", ()))
    wanted = _champion_ids(replies) - unknown
    rows = conn.execute("SELECT id, key, name FROM champions ORDER BY id").fetchall()
    return {
        "label": label,
        "op": op,
        "replies": {path: reply for path, reply in replies.items() if reply is not None},
        "champions": [[key, ddragon, name] for key, ddragon, name in rows if key in wanted],
        "now_s": NOW_S,
        "captured": [],
        "game_id": 0,
        "view": "champions",
        "role": None,
        **fields,
    }


def _profile_cases(conn: sqlite3.Connection) -> Iterable[dict[str, Any]]:
    def replies(**changes: Any) -> dict[str, Any]:
        base = {
            profil.SUMMONER: _fixture("current_summoner"),
            profil.RANKED: _fixture("ranked_stats"),
            profil.REGALIA: _fixture("regalia"),
            profil.CHALLENGES: _fixture("challenges_summary"),
        }
        return {**base, **changes}

    def only(*paths: str) -> dict[str, Any]:
        return {path: reply for path, reply in replies().items() if path in paths}

    def edited(path: str, change: Callable[[Any], None]) -> dict[str, Any]:
        """L'invocateur et la section `path` changée : les autres sections sont absentes (cas compacts)."""
        reply = replies()
        change(reply[path])
        keep = (profil.SUMMONER, path)
        return {key: value for key, value in reply.items() if key in keep}

    def solo_flex(change: Callable[[dict, dict], None]) -> dict[str, Any]:
        return edited(profil.RANKED, lambda ranked: change(*ranked["queues"][:2]))

    def placement(solo: dict, flex: dict) -> None:
        solo.update(tier="", division="NA", isProvisional=True, provisionalGamesRemaining=3)
        flex.update(tier="", division="NA", isProvisional=False)

    def promotion(solo: dict, flex: dict) -> None:
        solo.update(miniSeriesProgress="WLN")
        flex.update(tier="PLATINUM", division="IV")
        del flex["highestTier"], flex["highestDivision"]

    def apex(solo: dict, _flex: dict) -> None:
        solo.update(tier="MASTER", division="NA", leaguePoints=120, wins=0, losses=0)

    def limits(summary: dict) -> None:
        summary["categoryProgress"] += [
            {"category": "SPECIAL_ONE", "current": 5, "level": "WOOD", "max": 8},
            {"category": "TEAMWORK", "current": 0, "level": "IRON", "max": 0},
        ]
        summary["topChallenges"][0]["nextLevel"] = ""
        summary["positionPercentile"] = 0.05
        del summary["title"]

    def no_prestige(regalia: dict) -> None:
        regalia["highestRankedEntry"] = {}
        regalia["lastSeasonHighestRank"] = ""

    cases = [
        ("demo", replies()),
        ("sans_rangs", only(profil.SUMMONER, profil.REGALIA)),
        ("sans_regalia", only(profil.SUMMONER, profil.RANKED)),
        ("sans_defis", only(profil.SUMMONER, profil.CHALLENGES)),
        ("sans_invocateur", replies(**{profil.SUMMONER: None})),
        (
            "sans_aucune_section",
            replies(**{profil.RANKED: None, profil.REGALIA: None, profil.CHALLENGES: None}),
        ),
        ("invocateur_incomplet", edited(profil.SUMMONER, lambda s: s.pop("tagLine"))),
        ("rang_incomplet", edited(profil.RANKED, lambda r: r["queues"][0].pop("wins"))),
        (
            "regalia_incomplete",
            edited(profil.REGALIA, lambda r: r.pop("lastSeasonHighestRank")),
        ),
        ("placement", solo_flex(placement)),
        ("promotion", solo_flex(promotion)),
        ("apex_sans_partie", solo_flex(apex)),
        ("defis_limites", edited(profil.CHALLENGES, limits)),
        ("sans_prestige", edited(profil.REGALIA, no_prestige)),
        (
            "profil_prive",
            edited(profil.SUMMONER, lambda s: s.update(privacy="PRIVATE")),
        ),
        ("profil_inconnu", edited(profil.SUMMONER, lambda s: s.pop("privacy"))),
        (
            "sans_file_suivie",
            edited(profil.RANKED, lambda r: r.update(queues=r["queues"][2:])),
        ),
    ]
    for label, reply in cases:
        yield _case(conn, label, "profile", reply)


def _matches(count: int = 20) -> dict[str, Any]:
    """L'historique du faux client, réduit à ses `count` premières parties."""
    matches = _fixture("match_history")
    matches["games"]["games"] = matches["games"]["games"][:count]
    return matches


def _history_cases(conn: sqlite3.Connection) -> Iterable[dict[str, Any]]:
    ids = [g["gameId"] for g in _matches(8)["games"]["games"]]

    def with_games(change: Callable[[list], list]) -> dict[str, Any]:
        matches = _matches(8)
        matches["games"]["games"] = change(matches["games"]["games"])
        return {MATCHES: matches}

    def broken(rows: list) -> list:
        no_stats = copy.deepcopy(rows[1])
        del no_stats["participants"][0]["stats"]
        return [
            rows[0],
            {"gameId": 1},
            no_stats,
            {**rows[2], "participants": []},
            rows[3],
        ]

    def odd(rows: list) -> list:
        short, unknown_queue = copy.deepcopy(rows[0]), copy.deepcopy(rows[1])
        short["gameDuration"] = 0
        unknown_queue["queueId"] = 9999
        return [short, unknown_queue, rows[2]]

    yield _case(conn, "demo", "history", {MATCHES: _matches(8)}, captured=[ids[1], ids[3]])
    yield _case(conn, "toutes_capturees", "history", with_games(lambda r: r[:3]), captured=ids)
    yield _case(conn, "vide", "history", with_games(lambda _r: []))
    yield _case(conn, "une_partie", "history", with_games(lambda r: r[:1]))
    yield _case(conn, "entrees_illisibles", "history", with_games(broken))
    yield _case(
        conn,
        "duree_nulle_file_inconnue",
        "history",
        with_games(odd),
        now_s=NOW_S + 86400 * 40,
    )
    yield _case(conn, "champions_inconnus", "history", {MATCHES: _matches(4)}, unknown=[83, 64])
    yield _case(conn, "sans_liste", "history", {MATCHES: {"games": None}})
    yield _case(conn, "sans_reponse", "history", {})


def _game_replies(path_id: int, game: Any, me: Any = ...) -> dict[str, Any]:
    return {
        historique.GAME.format(id=path_id): game,
        profil.SUMMONER: _fixture("current_summoner") if me is ... else me,
    }


def _game_cases(conn: sqlite3.Connection) -> Iterable[dict[str, Any]]:
    base = _fixture("game_detail")
    gid = base["gameId"]

    other = {**_fixture("current_summoner"), "puuid": "autre"}

    def edited(change: Callable[[dict], None], me: Any = ...) -> dict[str, Any]:
        game = copy.deepcopy(base)
        change(game)
        return _game_replies(gid, game, me)

    def old_names(game: dict) -> None:
        game["participantIdentities"][0]["player"] = {
            "summonerName": "Ancien",
            "puuid": "x",
        }
        game["participantIdentities"][1]["player"].update(gameName="", tagLine=None)

    def no_damage(game: dict) -> None:
        for participant in game["participants"]:
            participant["stats"]["totalDamageDealtToChampions"] = 0

    def odd_team(game: dict) -> None:
        for participant in game["participants"][:3]:
            participant["teamId"] = 300
        game["teams"][0]["teamId"] = 300
        game["teams"][1]["bans"] = [{"championId": -1}, {"championId": 99999}]
        game["teams"][0]["win"] = "Fail"

    def three(game: dict) -> dict:
        """Trois joueurs seulement : un cas qui échoue en route n'a pas besoin des dix."""
        return {
            **game,
            "participants": game["participants"][:3],
            "participantIdentities": game["participantIdentities"][:3],
        }

    def old_names_no_damage(game: dict) -> None:
        old_names(game)
        no_damage(game)

    def case(label: str, replies: dict[str, Any], **fields: Any) -> dict[str, Any]:
        return _case(conn, label, "game", replies, game_id=gid, **fields)

    yield case("demo", _game_replies(gid, base), captured=[gid])
    yield case("sans_invocateur", _game_replies(gid, {}, None))
    yield case("sans_partie", _game_replies(gid, None))
    yield case(
        "sans_equipes", _game_replies(gid, three({k: v for k, v in base.items() if k != "teams"}))
    )
    yield case("sans_puuid", _game_replies(gid, {}, {"gameName": "x"}))
    yield case("pseudos_anciens_sans_degats", edited(old_names_no_damage))
    yield case("equipe_inconnue_bans", edited(odd_team, other), unknown=[83])
    broken = three(base)
    del broken["participants"][2]["stats"]["item3"]
    yield case("joueur_incomplet", _game_replies(gid, broken))


def _collection_cases(conn: sqlite3.Connection) -> Iterable[dict[str, Any]]:
    owned = _fixture("owned_champions")
    sets = _fixture("item_sets")
    summoner = _fixture("current_summoner")
    sets_path = collection.SETS.format(summoner_id=summoner["summonerId"])

    def free_owned() -> list:
        rows = copy.deepcopy(owned)
        rows[0]["freeToPlay"] = True
        rows[0]["ownership"]["owned"] = False
        rows[1]["freeToPlay"] = True
        rows[2]["roles"] = ["unknown", "mage"]
        del rows[3]["ownership"]  # jamais lue : le champion n'est pas en rotation
        return rows

    def odd_pages() -> list:
        pages = _fixture("pages")
        pages.append({**copy.deepcopy(pages[0]), "name": "alpha copie"})
        pages[0]["isActive"], pages[1]["isActive"] = False, True
        pages[1]["isValid"] = False
        pages[1]["pageKeystone"]["iconPath"] = "/autre/chemin.png"
        pages[2]["pageKeystone"]["iconPath"] = None
        return pages

    def odd_sets() -> dict:
        extra = copy.deepcopy(sets)
        block = extra["itemSets"][0]["blocks"][0]
        block["items"] = [
            {"id": "3089"},
            {"id": "abc"},
            {"id": 3157},
            {"id": None},
            {"id": "-1"},
        ]
        extra["itemSets"][0]["associatedChampions"] = [14, 99999]
        extra["itemSets"] += [
            {
                **copy.deepcopy(extra["itemSets"][0]),
                "title": "Sans champion",
                "associatedChampions": [],
            }
        ]
        return extra

    def champions(label: str, **fields: Any) -> dict[str, Any]:
        return _case(conn, label, "collection", {collection.OWNED: owned}, **fields)

    yield champions("champions")
    yield champions("champions_mage", role="mage")
    yield champions("champions_classe_vide", role="marksman")
    yield champions("champions_classe_inconnue", role="inconnue")
    yield _case(
        conn,
        "champions_rotation",
        "collection",
        {collection.OWNED: free_owned()},
        role="mage",
    )
    yield champions("vue_et_classe_inconnues", view="x", role="inconnue")
    yield _case(conn, "champions_vides", "collection", {collection.OWNED: []})
    yield _case(conn, "champions_absents", "collection", {})
    yield _case(
        conn, "runes", "collection", {collection.PAGES: _fixture("pages")[:1]}, view="runes"
    )
    yield _case(
        conn,
        "runes_variees",
        "collection",
        {collection.PAGES: odd_pages()},
        view="runes",
    )
    yield _case(conn, "runes_vides", "collection", {collection.PAGES: []}, view="runes")
    yield _case(
        conn,
        "runes_forme_inattendue",
        "collection",
        {collection.PAGES: {"a": 1}},
        view="runes",
    )
    yield _case(
        conn,
        "objets",
        "collection",
        {profil.SUMMONER: summoner, sets_path: sets},
        view="objets",
    )
    yield _case(
        conn,
        "objets_varies",
        "collection",
        {profil.SUMMONER: summoner, sets_path: odd_sets()},
        view="objets",
    )
    yield _case(conn, "objets_sans_invocateur", "collection", {sets_path: sets}, view="objets")
    yield _case(
        conn,
        "objets_sans_set",
        "collection",
        {profil.SUMMONER: summoner, sets_path: {"itemSets": []}},
        view="objets",
    )


def _social_cases(conn: sqlite3.Connection) -> Iterable[dict[str, Any]]:
    me, friends, chats = (
        _fixture("chat_me"),
        _fixture("chat_friends"),
        _fixture("chat_conversations"),
    )

    def replies(**changes: Any) -> dict[str, Any]:
        return {
            CHAT_ME: me,
            CHAT_FRIENDS: friends,
            CHAT_CONVERSATIONS: chats,
            **changes,
        }

    def friend(game_name: Optional[str], **fields: Any) -> dict[str, Any]:
        return {
            "gameName": game_name,
            "gameTag": "EUW",
            "availability": "chat",
            "lol": {},
            **fields,
        }

    def lol(**fields: Any) -> dict[str, Any]:
        return {"lol": fields}

    odd_friends = [
        friend(
            "zèbre",
            availability="mobile",
            icon=29,
            **lol(
                gameStatus="hosting_RANKED",
                rankedLeagueTier="MASTER",
                rankedLeagueDivision="NA",
            ),
        ),
        friend("Écho", availability="xx", statusMessage="Absent du clavier"),
        friend("Delta", **lol(gameStatus="inGame", queueId="450", championId="64")),
        friend("Charlie", **lol(gameStatus="inGame", queueId=420, championId="0")),
        friend("bravo", **lol(gameStatus="inGame", queueId="99999", championId=83)),
        friend(
            "Alpha",
            availability="away",
            **lol(gameStatus="inGame", gameQueueType="RANKED_FLEX_SR"),
        ),
        friend(
            "Foxtrot",
            availability="offline",
            **lol(gameStatus="inGame", rankedLeagueTier="GOLD", rankedLeagueDivision=""),
        ),
        friend("Golf", **lol(gameStatus="championSelect")),
        friend("Hotel", **lol(gameStatus="spectating")),
        friend(None, name="Sans nom de jeu", availability="dnd", lol=None, icon=0),
        {"availability": None},
    ]
    long_text = "  " + "Un très long message pour la conversation, " * 4 + "fin.  "
    odd_chats = [
        {
            "gameName": "Alpha",
            "lastMessage": long_text,
            "unreadMessageCount": "3",
            "isMuted": True,
        },
        {"name": "Anonyme", "unreadMessageCount": None},
        {"gameName": "Bravo", "lastMessage": "x" * 80, "unreadMessageCount": 1},
        {"gameName": "Charlie", "lastMessage": "y" * 81},
    ]
    sparse_me = {
        "gameName": "Moi",
        "availability": "mobile",
        "statusMessage": "",
        "lol": None,
    }
    yield _case(conn, "demo", "social", replies())
    yield _case(
        conn,
        "amis_varies",
        "social",
        replies(**{CHAT_FRIENDS: odd_friends, CHAT_CONVERSATIONS: odd_chats}),
    )
    yield _case(
        conn,
        "sans_amis",
        "social",
        replies(**{CHAT_FRIENDS: {}, CHAT_CONVERSATIONS: None}),
    )
    yield _case(
        conn,
        "liste_vide",
        "social",
        replies(**{CHAT_FRIENDS: [], CHAT_CONVERSATIONS: []}),
    )
    yield _case(conn, "moi_epure", "social", replies(**{CHAT_ME: sparse_me}))
    yield _case(conn, "sans_profil", "social", replies(**{CHAT_ME: None}))
    yield _case(conn, "ami_illisible", "social", replies(**{CHAT_FRIENDS: ["texte"]}))
    yield _case(conn, "champions_inconnus", "social", replies(), unknown=[64])


def _lobby_case(label: str, op: str, replies: dict[str, Any], **fields: Any) -> dict[str, Any]:
    """Un cas du lobby : les réponses du client (`None` : pas de réponse) et, selon `op`, `queue_id`, `first` et
    `second`."""
    return {
        "label": label,
        "op": op,
        "replies": {path: reply for path, reply in replies.items() if reply is not None},
        "accepts": True,
        **fields,
    }


def _slim_queues() -> list[dict[str, Any]]:
    """Les files de la démo, réduites aux clés que `queue_choices` lit."""
    keep = (
        "id name shortName category gameSelectModeGroup isCustom isVisible queueAvailability "
        "showPositionSelector"
    ).split()
    return [{key: queue[key] for key in keep} for queue in _fixture("queues")]


def _slim_lobby() -> dict[str, Any]:
    """Le lobby de la démo, réduit aux clés que `lobby_view` lit."""
    room = _fixture("lobby")
    member_keys = (
        "summonerName summonerIconId summonerLevel puuid isLeader ready isBot "
        "firstPositionPreference secondPositionPreference allowedStartActivity"
    ).split()
    config_keys = ["queueId", "maxLobbySize", "showPositionSelector"]

    def slim(member: dict[str, Any]) -> dict[str, Any]:
        return {key: member[key] for key in member_keys}

    return {
        "members": [slim(m) for m in room["members"]],
        "localMember": slim(room["localMember"]),
        "gameConfig": {key: room["gameConfig"][key] for key in config_keys},
        "canStartActivity": room["canStartActivity"],
        "restrictions": room["restrictions"],
    }


def _lobby_cases() -> Iterable[dict[str, Any]]:
    every = _slim_queues()
    queues = [
        q for q in every if q["id"] in (420, 450, 880)
    ]  # une file de chaque sorte, pour rester compact
    searching = {
        "searchState": "Searching",
        "errors": [],
    }
    timing = {"timeInQueue": 47.5, "estimatedQueueTime": 190.0}

    def room(**changes: Any) -> dict[str, Any]:
        """Le lobby de la démo, un champ de premier niveau changé (`None` : absent)."""
        base = _slim_lobby()
        base.update(changes)
        return {key: value for key, value in base.items() if value is not None}

    def edited(change: Callable[[dict], None]) -> dict[str, Any]:
        base = _slim_lobby()
        change(base)
        return base

    def replies(phase: Any = "Lobby", **changes: Any) -> dict[str, Any]:
        base = {
            lobby.PHASE: phase,
            lobby.QUEUES: queues,
            lobby.LOBBY: room() if phase in ("Lobby", "Matchmaking") else None,
        }
        return {**base, **changes}

    def searching_replies(**changes: Any) -> dict[str, Any]:
        return replies(
            "Matchmaking",
            **{lobby.SEARCH_STATE: searching, lobby.MATCHMAKING: timing, **changes},
        )

    def queue(queue_id: int, name: str, **changes: Any) -> dict[str, Any]:
        return {
            "id": queue_id,
            "name": name,
            "shortName": "",
            "category": "PvP",
            "gameSelectModeGroup": "kSummonersRift",
            "isCustom": False,
            "isVisible": True,
            "queueAvailability": "Available",
            "showPositionSelector": False,
            **changes,
        }

    def member(name: Any, **changes: Any) -> dict[str, Any]:
        return {
            "summonerName": name,
            "summonerIconId": 29,
            "summonerLevel": 30,
            "puuid": f"puuid-test-{name}",
            "isLeader": False,
            "ready": False,
            "isBot": False,
            "firstPositionPreference": "TOP",
            "secondPositionPreference": "JUNGLE",
            **changes,
        }

    def local(**changes: Any) -> dict[str, Any]:
        return {**member("Démo", isLeader=True, allowedStartActivity=True), **changes}

    def members(*others: dict[str, Any], mine: Any = ..., **config: Any) -> dict[str, Any]:
        me = local() if mine is ... else mine
        return room(
            members=[me, *others],
            localMember=me,
            gameConfig={**_slim_lobby()["gameConfig"], **config},
        )

    def without(key: str, section: Optional[str] = None) -> dict[str, Any]:
        def drop(base: dict) -> None:
            (base[section] if section else base).pop(key)

        return edited(drop)

    # La vue : hors lobby, en lobby, en file.
    yield _lobby_case("demo_en_file", "lobby", searching_replies(**{lobby.QUEUES: every}))
    yield _lobby_case(
        "demo_en_file_etat_libre",
        "lobby",
        searching_replies(
            **{
                lobby.SEARCH_STATE: _fixture("search_state_searching"),
                lobby.MATCHMAKING: _fixture("matchmaking_search"),
            }
        ),
    )
    yield _lobby_case("lobby_chef", "lobby", replies())
    yield _lobby_case(
        "lobby_membre",
        "lobby",
        replies(
            **{
                lobby.LOBBY: edited(
                    lambda r: (
                        r["localMember"].update(isLeader=False, allowedStartActivity=False),
                        r.update(canStartActivity=False),
                    )
                )
            }
        ),
    )
    yield _lobby_case(
        "restrictions",
        "lobby",
        replies(
            **{
                lobby.LOBBY: room(
                    canStartActivity=False,
                    restrictions=[
                        {"restrictionCode": "PlayerLevelRestriction"},
                        {},
                        {"restrictionCode": 7},
                    ],
                )
            }
        ),
    )
    yield _lobby_case(
        "membres_varies",
        "lobby",
        replies(
            **{
                lobby.LOBBY: members(
                    member(None, summonerIconId=0, summonerLevel=None, ready=True),
                    member(
                        "Bot",
                        isBot=True,
                        summonerLevel=0,
                        firstPositionPreference="FILL",
                        secondPositionPreference=None,
                    ),
                    member(
                        "Zoé",
                        isLeader=True,
                        firstPositionPreference="INCONNU",
                        secondPositionPreference="UTILITY",
                        ready=True,
                    ),
                    member("Élise", summonerIconId=4500, secondPositionPreference=""),
                    maxLobbySize=5,
                )
            }
        ),
    )
    yield _lobby_case(
        "lobby_plein",
        "lobby",
        replies(**{lobby.LOBBY: members(*[member(f"J{n}") for n in range(1, 5)], maxLobbySize=5)}),
    )
    yield _lobby_case(
        "lobby_surcharge",
        "lobby",
        replies(**{lobby.LOBBY: members(member("Autre"), maxLobbySize=1)}),
    )
    yield _lobby_case(
        "joueur_seul",
        "lobby",
        replies(**{lobby.LOBBY: members(maxLobbySize=5)}),
    )
    yield _lobby_case(
        "sans_choix_de_poste",
        "lobby",
        replies(**{lobby.LOBBY: members(member("Zoé"), showPositionSelector=False, queueId=450)}),
    )
    yield _lobby_case(
        "identifiants_absents",
        "lobby",
        replies(
            **{
                lobby.LOBBY: edited(
                    lambda r: [m.pop("puuid") for m in (r["localMember"], *r["members"])]
                )
            }
        ),
    )
    yield _lobby_case(
        "file_inconnue",
        "lobby",
        replies(**{lobby.LOBBY: members(queueId=9, showPositionSelector=False)}),
    )
    yield _lobby_case(
        "file_nommee_par_le_client",
        "lobby",
        replies(
            **{
                lobby.LOBBY: members(queueId=9),
                lobby.QUEUES: [*queues, queue(9, "Maison")],
            }
        ),
    )
    yield _lobby_case(
        "file_nommee_par_le_depot",
        "lobby",
        replies(**{lobby.LOBBY: members(queueId=450), lobby.QUEUES: [queue(450, "Autre nom")]}),
    )
    yield _lobby_case(
        "file_sans_nom_ni_liste",
        "lobby",
        replies(**{lobby.LOBBY: members(queueId=9), lobby.QUEUES: None}),
    )
    yield _lobby_case(
        "recherche_longue",
        "lobby",
        searching_replies(
            **{
                lobby.SEARCH_STATE: {
                    "searchState": "Error",
                    "errors": [
                        {"message": "Pénalité", "errorType": "x"},
                        {"errorType": "QUEUE_DODGER"},
                        {"message": ""},
                        {},
                    ],
                },
                lobby.MATCHMAKING: {"timeInQueue": 3725.7, "estimatedQueueTime": 0},
            }
        ),
    )
    yield _lobby_case(
        "recherche_sans_reponse",
        "lobby",
        searching_replies(**{lobby.SEARCH_STATE: None, lobby.MATCHMAKING: None}),
    )
    yield _lobby_case(
        "recherche_chaines",
        "lobby",
        searching_replies(
            **{lobby.MATCHMAKING: {"timeInQueue": "12.5", "estimatedQueueTime": "61"}}
        ),
    )
    yield _lobby_case(
        "en_file_sans_lobby",
        "lobby",
        replies("Matchmaking", **{lobby.SEARCH_STATE: searching, lobby.MATCHMAKING: timing}),
    )
    yield _lobby_case(
        "en_file_sans_can_start",
        "lobby",
        searching_replies(**{lobby.LOBBY: without("canStartActivity")}),
    )
    yield _lobby_case("hors_lobby_aucune_phase", "lobby", replies("None"))
    yield _lobby_case("lobby_sans_lobby", "lobby", replies("Lobby", **{lobby.LOBBY: None}))
    yield _lobby_case("champ_select", "lobby", replies("ChampSelect"))
    yield _lobby_case("phase_inconnue", "lobby", replies(None))
    yield _lobby_case("phase_numerique", "lobby", replies(3))
    yield _lobby_case("sans_files", "lobby", replies("None", **{lobby.QUEUES: None}))
    yield _lobby_case("files_vides", "lobby", replies("None", **{lobby.QUEUES: []}))

    # Les files : écartées comme `queue_choices`, triées sans casse.
    other = {"gameSelectModeGroup": "kTeamfightTactics"}
    yield _lobby_case(
        "files_variees",
        "lobby",
        replies(
            "None",
            **{
                lobby.QUEUES: [
                    queue(4000, "zèbre"),
                    queue(4001, "Éclair", gameSelectModeGroup="kARAM", showPositionSelector=True),
                    queue(4002, "Alpha"),
                    queue(4003, "alpha"),
                    queue(420, "Ranked", showPositionSelector=True),
                    queue(880, "Beginner", category="VersusAi"),
                    queue(881, "Intro", category="VersusAi", gameSelectModeGroup="kARAM"),
                    queue(1100, "TFT", **other),
                    queue(3100, "Perso", isCustom=True),
                    queue(721, "Clash", queueAvailability="PlatformDisabled"),
                    queue(722, "Cachée", isVisible=False),
                    queue(723, "Autre", category="Custom"),
                    queue(724, "", shortName="Court"),
                    queue(725, "", shortName=""),
                    queue(726, None, shortName="Court 2"),
                    {"queueAvailability": "Unavailable"},
                    {"queueAvailability": "Available", "isVisible": False},
                    {"queueAvailability": "Available", "isVisible": True, "isCustom": True},
                ]
            },
        ),
    )
    yield _lobby_case(
        "files_une_categorie",
        "lobby",
        replies("None", **{lobby.QUEUES: [queue(880, "Beginner", category="VersusAi")]}),
    )
    yield _lobby_case(
        "files_pas_de_choix",
        "lobby",
        replies("None", **{lobby.QUEUES: [queue(3100, "Perso", isCustom=True)]}),
    )
    yield _lobby_case(
        "files_en_champ_select",
        "lobby",
        replies("ChampSelect"),
    )

    # Les formes inattendues : « indisponible ».
    queue_ok = queue(420, "Ranked")
    for label, changes in (
        ("file_sans_cle", {lobby.QUEUES: [{"queueAvailability": "Available"}]}),
        ("file_sans_nom", {lobby.QUEUES: [{k: v for k, v in queue_ok.items() if k != "name"}]}),
        ("file_nom_numerique", {lobby.QUEUES: [queue(5, 7)]}),
        ("file_categorie_liste", {lobby.QUEUES: [queue(5, "x", category=["PvP"])]}),
        ("files_texte", {lobby.QUEUES: "texte"}),
        ("files_dict", {lobby.QUEUES: {"a": 1}}),
        ("file_illisible", {lobby.QUEUES: [3]}),
        ("lobby_texte", {lobby.LOBBY: "texte"}),
        ("lobby_liste", {lobby.LOBBY: [1]}),
        ("lobby_vide", {lobby.LOBBY: {}}),
        ("lobby_sans_membre_local", {lobby.LOBBY: without("localMember")}),
        ("lobby_sans_membres", {lobby.LOBBY: without("members")}),
        ("lobby_sans_config", {lobby.LOBBY: without("gameConfig")}),
        ("lobby_sans_capacite", {lobby.LOBBY: without("maxLobbySize", "gameConfig")}),
        ("lobby_sans_can_start", {lobby.LOBBY: without("canStartActivity")}),
        ("lobby_sans_file", {lobby.LOBBY: without("queueId", "gameConfig")}),
        ("lobby_membre_illisible", {lobby.LOBBY: room(members=["x"])}),
        ("lobby_membres_texte", {lobby.LOBBY: room(members="texte")}),
        ("lobby_membre_local_texte", {lobby.LOBBY: room(localMember="texte")}),
        ("lobby_restrictions_texte", {lobby.LOBBY: room(restrictions="abc")}),
        ("lobby_restrictions_illisibles", {lobby.LOBBY: room(restrictions=["x"])}),
        (
            "lobby_poste_illisible",
            {lobby.LOBBY: members(member("Z", firstPositionPreference=["TOP"]))},
        ),
        ("recherche_texte", {lobby.SEARCH_STATE: "texte"}),
    ):
        phase = "Matchmaking" if label == "recherche_texte" else "Lobby"
        yield _lobby_case(label, "lobby", replies(phase, **changes))
    yield _lobby_case(
        "recherche_erreurs_illisibles",
        "lobby",
        searching_replies(**{lobby.SEARCH_STATE: {"errors": ["x"]}}),
    )
    yield _lobby_case(
        "recherche_temps_illisible",
        "lobby",
        searching_replies(**{lobby.MATCHMAKING: {"timeInQueue": "long"}}),
    )
    yield _lobby_case(
        "recherche_sans_lobby_illisible",
        "lobby",
        replies("Matchmaking", **{lobby.SEARCH_STATE: "texte", lobby.LOBBY: None}),
    )

    # Les écritures : mêmes vérifications, mêmes textes, aucune écriture sur un refus.
    for phase in ("None", "Lobby", "Matchmaking", "ChampSelect", None):
        yield _lobby_case(f"ouvrir_{phase}", "lobby_create", replies(phase), queue_id=420)
    yield _lobby_case("ouvrir_aram", "lobby_create", replies("None"), queue_id=450)
    yield _lobby_case("ouvrir_personnalisee", "lobby_create", replies("None"), queue_id=3100)
    yield _lobby_case("ouvrir_inconnue", "lobby_create", replies("None"), queue_id=99999)
    yield _lobby_case(
        "ouvrir_sans_files", "lobby_create", replies("None", **{lobby.QUEUES: None}), queue_id=420
    )
    yield _lobby_case(
        "ouvrir_files_illisibles",
        "lobby_create",
        replies("None", **{lobby.QUEUES: [3]}),
        queue_id=420,
    )
    yield _lobby_case("ouvrir_refuse", "lobby_create", replies("None"), queue_id=420, accepts=False)
    for phase in ("Lobby", "Matchmaking", "None", "ChampSelect", None):
        yield _lobby_case(f"quitter_{phase}", "lobby_leave", replies(phase))
    yield _lobby_case("quitter_refuse", "lobby_leave", replies("Lobby"), accepts=False)
    for first, second in (
        ("TOP", "JUNGLE"),
        ("FILL", "FILL"),
        ("FILL", "TOP"),
        ("MIDDLE", "MIDDLE"),
        ("ADC", "TOP"),
        ("TOP", "mid"),
        ("", ""),
    ):
        yield _lobby_case(
            f"postes_{first}_{second}", "lobby_positions", replies(), first=first, second=second
        )
    for label, phase, room_reply in (
        ("postes_en_file", "Matchmaking", room()),
        ("postes_hors_lobby", "None", None),
        ("postes_sans_lobby", "Lobby", None),
        ("postes_lobby_vide", "Lobby", {}),
        ("postes_sans_selecteur", "Lobby", members(showPositionSelector=False)),
        ("postes_sans_config", "Lobby", without("gameConfig")),
        ("postes_config_texte", "Lobby", room(gameConfig="texte")),
        ("postes_lobby_texte", "Lobby", "texte"),
    ):
        yield _lobby_case(
            label,
            "lobby_positions",
            replies(phase, **{lobby.LOBBY: room_reply}),
            first="TOP",
            second="JUNGLE",
        )
    yield _lobby_case(
        "postes_refuses", "lobby_positions", replies(), first="TOP", second="JUNGLE", accepts=False
    )


def cases(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `client_lol` : voir l'en-tête du fichier."""
    for group in (
        _profile_cases,
        _history_cases,
        _game_cases,
        _collection_cases,
        _social_cases,
    ):
        for case in group(conn):
            yield case, view_of(case)
    for case in _lobby_cases():
        yield case, view_of(case)


# --- Démo (`demo_views.py`) ---


def demo_database(database: Path) -> Path:
    """Une copie de la base de la démo où deux parties de l'historique du client sont aussi capturées : l'écran
    montre le badge « Capturée » et, dans le détail, le lien vers l'analyse."""
    prepared = database.with_name(DEMO_ACCOUNT_DB)
    shutil.copyfile(database, prepared)
    ids = [g["gameId"] for g in _matches()["games"]["games"]]
    conn = sqlite3.connect(prepared)
    old = [
        row[0] for row in conn.execute("SELECT game_id FROM game_records ORDER BY game_id LIMIT 2")
    ]
    for before, after in zip(old, (ids[1], ids[3])):
        conn.execute("UPDATE game_records SET game_id = ? WHERE game_id = ?", (after, before))
    conn.commit()
    conn.close()
    return prepared


DEMO_GAME = _matches()["games"]["games"][1]["gameId"]  # une partie capturée de la démo


def demo_commands(scene: str, database: Path, now: str) -> dict[str, Any]:
    """La commande de la scène, comme la route `/profil`, `/historique`, `/historique/{id}`, `/collection` ou
    `/social` sur le faux client de `scripts/demo/lcu/` : la vue du Python, sans les clés que Rust ne porte pas.
    """
    if scene in LOBBY_SCENES:
        case = {"op": "lobby", "accepts": True, "replies": _demo_lobby_replies(scene)}
        commands = {DEMO_VIEWS[scene]: view_of(case)}
        if scene == "lobby":  # la file de la barre de titre, comme la scène `file`
            file_state = lobby.file_state(Replies(case["replies"]))
            commands["queue"] = client_ingame.file_json(file_state)
        return commands
    prepared = demo_database(database)
    conn = sqlite3.connect(prepared)
    try:
        rows = conn.execute("SELECT id, key, name FROM champions ORDER BY id").fetchall()
        captured = {row[0] for row in conn.execute("SELECT game_id FROM game_records")}
    finally:
        conn.close()
    # Comme `demo_views`, et le nom que Data Dragon donne à Lee Sin (la base de la démo garde sa clé).
    renamed = {62: "Wukong", 64: "Lee Sin", 200: "Bel'Veth", 888: "Renata Glasc"}
    case = {
        "op": DEMO_OPS.get(scene, DEMO_VIEWS[scene]),
        "champions": [[key, ddragon, renamed.get(key, name)] for key, ddragon, name in rows],
        "captured": sorted(captured),
        "now_s": int(datetime.strptime(now, FORMAT).replace(tzinfo=timezone.utc).timestamp()),
        "game_id": DEMO_GAME,
        "view": "champions",
        "role": None,
        "replies": _demo_replies(),
    }
    return {DEMO_VIEWS[scene]: view_of(case)}


def _demo_lobby_replies(scene: str) -> dict[str, Any]:
    """Les réponses du faux client à l'écran Lobby : le lobby en file de la démo (la scène `file` du
    scénario), ou les files à ouvrir quand aucun lobby n'est ouvert."""
    queues = _fixture("queues")
    if scene == "lobby-choix":
        return {lobby.PHASE: "None", lobby.QUEUES: queues}
    return {
        lobby.PHASE: "Matchmaking",
        lobby.QUEUES: queues,
        lobby.LOBBY: _fixture("lobby"),
        lobby.SEARCH_STATE: _fixture("search_state_searching"),
        lobby.MATCHMAKING: _fixture("matchmaking_search"),
    }


def _demo_replies() -> dict[str, Any]:
    """Les réponses du faux client à chaque lecture des écrans (`ROUTES` de `scripts/demo_client.py`)."""
    summoner = _fixture("current_summoner")
    detail = _fixture("game_detail")
    detail["gameId"] = DEMO_GAME
    return {
        profil.SUMMONER: summoner,
        profil.RANKED: _fixture("ranked_stats"),
        profil.REGALIA: _fixture("regalia"),
        profil.CHALLENGES: _fixture("challenges_summary"),
        MATCHES: _matches(),
        historique.GAME.format(id=DEMO_GAME): detail,
        collection.OWNED: _fixture("owned_champions"),
        collection.PAGES: _fixture("pages"),
        collection.SETS.format(summoner_id=summoner["summonerId"]): _fixture("item_sets"),
        CHAT_ME: _fixture("chat_me"),
        CHAT_FRIENDS: _fixture("chat_friends"),
        CHAT_CONVERSATIONS: _fixture("chat_conversations"),
    }
