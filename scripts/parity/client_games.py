"""Sonde `client_games` : les écrans Parties et Post-game du client (SPEC-68 §4, tâche 371 a).

`games_view` et `game_page` de `src/client/review.py` (avec `lp_view`, `ranking` de `classement.py` et les
graphiques de `charts.py`), sur une base en mémoire que le cas décrit : parties capturées, postes, impacts,
photos de rang, prédictions, axes jugés et constats. Un cas donne les champions connus de l'écran, l'instant et
les parties ; la sortie est la vue, telle que Rust la porte (`ls_domain::view::{GamesView, GamePage}`).

Les parties sont **fictives** : dix participants, un joueur (le n° 3, au mid), une timeline de quelques images et
une vingtaine d'événements écrits ici, jamais un brut de `parity.db`. Les impacts sont ceux du Python sur ce
brut (`winprob.impact.impacts`, modèle de `winprob_model.json`), sauf dans les cas qui les veulent faux. Le
logit de draft de la courbe est une entrée du cas : `ls-app` le calcule avec l'évaluateur de la base, qu'un
cas ne sème pas (`winprob_infer` couvre ce calcul).

Écarts de Rust, hors de la sonde : la phrase « lance `python -m src.winprob.retrain --force` » devient
« lance `ls-train --save` » (la sonde la normalise) ; `events` (impact), `pid` (classement) et `untraded` (une mort), que
le gabarit ne lit pas, ne sont pas portés. `ls-app/tests/parity_games.rs` rejoue les cas.
"""

import json
import shutil
import sqlite3
from datetime import datetime, timedelta, timezone
from pathlib import Path
from types import SimpleNamespace
from typing import Any, Iterable, Optional

from src.client import review
from src.client.draft_view import Champions
from src.config_winprob import winprob_config
from src.repositories.coaching import CoachingRepository
from src.winprob.draft import recorded_draft
from src.winprob.impact import impacts
from src.winprob.model import WinModel

ROOT = Path(__file__).resolve().parents[2]
MODEL = ROOT / "tests" / "fixtures" / "parity" / "winprob_model.json"
FORMAT = "%Y-%m-%d %H:%M:%S"
ACCOUNT = "p0001"
OTHER = "p0002"
ME = 3  # le joueur : mid de l'équipe bleue ; son adversaire de voie est le n° 8
ROLES = {1: "top", 2: "jungle", 3: "middle", 4: "bottom", 5: "support"}
ROLES = {**ROLES, **{pid + 5: role for pid, role in ROLES.items()}}
NEW_RETRAIN = "ls-train --save"
OLD_RETRAIN = "python -m src.winprob.retrain --force"
CREATED = "2026-12-08 20:00:00"
DEMO_GAME = 8072516393  # la dernière partie de `parity.db` (la scène de démo)
DEMO_SCENES = ("parties", "partie", "postgame")

DDL = (
    """CREATE TABLE game_records (game_id INTEGER, queue_id INTEGER, game_creation_utc TEXT,
        duration_s INTEGER, player_participant_id INTEGER, raw_game TEXT, raw_timeline TEXT,
        raw_eog TEXT, puuid TEXT)""",
    """CREATE TABLE game_metrics (
        game_id INTEGER NOT NULL, participant_id INTEGER NOT NULL, metric TEXT NOT NULL,
        is_player INTEGER NOT NULL DEFAULT 0, role TEXT, champion_id INTEGER, value REAL NOT NULL,
        norm_mean REAL, norm_sd REAL, norm_n INTEGER, z_norm REAL, objective_value REAL,
        objective_sd REAL, objective_source TEXT, z_objective REAL, grid_version INTEGER,
        PRIMARY KEY (game_id, participant_id, metric))""",
    """CREATE TABLE game_findings (
        game_id INTEGER NOT NULL, metric TEXT NOT NULL, polarity TEXT NOT NULL, z REAL NOT NULL,
        reference TEXT NOT NULL, rank INTEGER NOT NULL, PRIMARY KEY (game_id, metric))""",
    """CREATE TABLE coaching_goals (
        id INTEGER PRIMARY KEY AUTOINCREMENT, metric TEXT NOT NULL, role TEXT NOT NULL,
        target REAL NOT NULL, origin TEXT NOT NULL, status TEXT NOT NULL, started_utc TEXT NOT NULL,
        acquired_utc TEXT, reference TEXT NOT NULL DEFAULT 'norm')""",
    """CREATE TABLE goal_verdicts (
        goal_id INTEGER NOT NULL, game_id INTEGER NOT NULL, value REAL NOT NULL,
        held INTEGER NOT NULL, PRIMARY KEY (goal_id, game_id))""",
    """CREATE TABLE rank_snapshots (
        id INTEGER PRIMARY KEY AUTOINCREMENT, captured_utc TEXT NOT NULL, queue TEXT NOT NULL,
        tier TEXT NOT NULL, division TEXT, lp INTEGER NOT NULL, wins INTEGER, losses INTEGER,
        lp_delta INTEGER, game_id INTEGER, puuid TEXT)""",
    """CREATE TABLE game_impact (
        game_id INTEGER NOT NULL, participant_id INTEGER NOT NULL, event_time_ms INTEGER NOT NULL,
        event_type TEXT NOT NULL, delta_p REAL NOT NULL, model_version TEXT NOT NULL)""",
    """CREATE TABLE predictions (
        game_id INTEGER, predicted_probability REAL, model_version TEXT)""",
)


# --- La partie fictive ---


def _kill(ts: int, killer: int, victim: int, assists: Iterable[int] = ()) -> dict[str, Any]:
    return {
        "type": "CHAMPION_KILL",
        "timestamp": ts,
        "killerId": killer,
        "victimId": victim,
        "assistingParticipantIds": list(assists),
    }


def _building(
    ts: int, owner: int, kind: str, killer: int, assists: Iterable[int] = ()
) -> dict[str, Any]:
    return {
        "type": "BUILDING_KILL",
        "timestamp": ts,
        "teamId": owner,
        "buildingType": f"{kind}_BUILDING",
        "killerId": killer,
        "assistingParticipantIds": list(assists),
        "position": {"x": 4000, "y": 3000},
    }


def _monster(ts: int, killer: int, mob: str, sub: str = "") -> dict[str, Any]:
    return {
        "type": "ELITE_MONSTER_KILL",
        "timestamp": ts,
        "killerId": killer,
        "monsterType": mob,
        "monsterSubType": sub,
        "position": {"x": 5000, "y": 4000},
    }


# Une vingtaine d'événements : trois morts du joueur avant 14 min (une échangée contre un kill, une contre une
# tour, une sans contrepartie), un kill sur son adversaire de voie, puis les objectifs des deux équipes.
EVENTS = (
    _kill(95_000, 8, ME),
    _kill(110_000, 4, 9, [5]),
    _kill(240_000, 6, ME, [7]),
    _kill(480_000, 0, ME),
    _building(490_000, 200, "TOWER", 2, [1, ME]),
    _monster(540_000, 7, "RIFTHERALD"),
    _kill(600_000, ME, 8, [1, 5]),
    _monster(660_000, 2, "HORDE"),
    _kill(700_000, 9, 4, [10]),
    _building(780_000, 100, "TOWER", 10),
    _kill(800_000, 6, ME, [8]),
    _monster(900_000, 1, "DRAGON", "FIRE_DRAGON"),
    _kill(960_000, ME, 6, [4]),
    _kill(1_000_000, 2, 7, [1, ME]),
    _monster(1_080_000, 7, "DRAGON", "EARTH_DRAGON"),
    _building(1_150_000, 200, "INHIBITOR", 4),
    _monster(1_200_000, 1, "BARON_NASHOR"),
    _kill(1_260_000, 1, 9, [2, ME, 5]),
    _monster(1_300_000, 5, "DRAGON", "ELDER_DRAGON"),
    _building(1_380_000, 100, "INHIBITOR", 9),
)
FRAMES = (0, 300_000, 600_000, 900_000, 1_200_000, 1_500_000)
# Un échange très court : la mort solo du joueur et l'événement qui la rachète, pour les petits cas.
MINI_EVENTS = (_kill(95_000, 8, ME), _kill(100_000, ME, 8, [1]))
MINI_FRAMES = (0, 600_000)


def _frame(ts: int, events: Iterable[dict[str, Any]]) -> dict[str, Any]:
    minute = ts / 60_000
    frames = {}
    for pid in range(1, 11):
        blue = pid <= 5
        frames[str(pid)] = {
            "level": min(18, 1 + int(minute * 0.65) + (pid % 3 == 0)),
            "minionsKilled": int(minute * (6 + pid % 4)) if pid not in (2, 7) else 0,
            "jungleMinionsKilled": int(minute * 5) if pid in (2, 7) else 0,
            "totalGold": 500 + int(minute * (380 + 12 * pid)) + (100 * int(minute) if blue else 0),
            "xp": int(minute * (330 + 9 * pid)),
            "position": {"x": 1000 + pid * 700 + int(minute * 10), "y": 2000 + pid * 500},
        }
    return {"timestamp": ts, "participantFrames": frames, "events": list(events)}


def timeline(events: Iterable[dict[str, Any]], frames: Iterable[int]) -> dict[str, Any]:
    """La timeline de `events`, chacun dans la première image qui le suit."""
    stamps = list(frames)
    out = []
    for index, ts in enumerate(stamps):
        before = stamps[index - 1] if index else -1
        out.append(_frame(ts, [e for e in events if before < e["timestamp"] <= ts]))
    return {"frames": out}


def match(
    game_id: int,
    champions: list[int],
    events: Iterable[dict[str, Any]] = EVENTS,
    *,
    win: bool = True,
    duration: int = 1500,
    remake: bool = False,
    queue_id: int = 420,
) -> dict[str, Any]:
    """Le brut de la partie : dix participants, l'équipe bleue gagne si `win`."""
    events = [e for e in events if e["type"] == "CHAMPION_KILL"]
    participants = []
    for pid in range(1, 11):
        blue = pid <= 5
        participants.append(
            {
                "participantId": pid,
                "teamId": 100 if blue else 200,
                "championId": champions[pid - 1],
                "stats": {
                    "win": win == blue,
                    "kills": sum(e["killerId"] == pid for e in events),
                    "deaths": sum(e["victimId"] == pid for e in events),
                    "assists": sum(pid in e["assistingParticipantIds"] for e in events),
                    "gameEndedInEarlySurrender": remake,
                },
            }
        )
    return {
        "gameId": game_id,
        "queueId": queue_id,
        "gameDuration": duration,
        "participants": participants,
        "teams": [
            {"teamId": 100, "win": "Win" if win else "Fail"},
            {"teamId": 200, "win": "Fail" if win else "Win"},
        ],
    }


def fixture_model() -> WinModel:
    return WinModel.from_json(MODEL.read_text(encoding="utf-8"))


def impact_rows(game: dict[str, Any], tl: dict[str, Any]) -> list[list[Any]]:
    """Les impacts du Python sur la partie, `[participant, ms, type, ΔP, version]` ; ils portent la version du
    modèle suivie de la convention (`wp-xxxxxxxx+c3`), comme `save_impact`."""
    model = fixture_model()
    version = f"{model.version}+c{winprob_config.WINPROB_IMPACT_CONVENTION}"
    rows = impacts(model, game, tl)["rows"]
    return [
        [r["participant_id"], r["event_time_ms"], r["event_type"], r["delta_p"], version]
        for r in rows
    ]


# --- La base du cas ---


def _parse(text: str) -> datetime:
    return datetime.strptime(text, FORMAT).replace(tzinfo=timezone.utc)


def _seed(conn: sqlite3.Connection, case: dict[str, Any]) -> None:
    """Les parties du cas dans les tables du Python."""
    goal = 0
    for g in case["games"]:
        game_id, ended = g["id"], _parse(g["created"]) + timedelta(seconds=g["duration_s"] or 0)
        conn.execute(
            "INSERT INTO game_records VALUES (?, ?, ?, ?, ?, ?, ?, NULL, ?)",
            (
                game_id,
                g["queue"],
                g["created"],
                g["duration_s"],
                g["pid"],
                json.dumps(g["game"]),
                json.dumps(g["timeline"]) if g["timeline"] is not None else None,
                g["account"],
            ),
        )
        for pid, role in g["roles"].items():
            conn.execute(
                "INSERT INTO game_metrics (game_id, participant_id, metric, is_player, role, value) "
                "VALUES (?, ?, 'role', 0, ?, 0)",
                (game_id, int(pid), role),
            )
        for row in g["impacts"]:
            conn.execute("INSERT INTO game_impact VALUES (?, ?, ?, ?, ?, ?)", (game_id, *row))
        if g["rank"]:
            conn.execute(
                "INSERT INTO rank_snapshots (captured_utc, queue, tier, division, lp, lp_delta, "
                "game_id, puuid) VALUES (?, 'RANKED_SOLO_5x5', ?, ?, ?, ?, ?, ?)",
                (
                    ended.strftime(FORMAT),
                    g["rank"]["tier"],
                    g["rank"]["division"],
                    g["rank"]["lp"],
                    g["rank"]["lp_delta"],
                    game_id,
                    g["account"],
                ),
            )
        if g["prediction"]:
            conn.execute("INSERT INTO predictions VALUES (?, ?, ?)", (game_id, *g["prediction"]))
        for verdict in g["verdicts"]:
            goal += 1
            conn.execute(
                "INSERT INTO coaching_goals (id, metric, role, target, origin, status, started_utc, "
                "reference) VALUES (?, ?, 'middle', ?, 'player', 'active', ?, ?)",
                (goal, verdict["metric"], verdict["target"], g["created"], verdict["reference"]),
            )
            conn.execute(
                "INSERT INTO goal_verdicts VALUES (?, ?, ?, ?)",
                (goal, game_id, verdict["value"], int(verdict["held"])),
            )
        for rank, f in enumerate(g["findings"], start=1):
            conn.execute(
                "INSERT INTO game_metrics (game_id, participant_id, metric, is_player, role, value, "
                "norm_mean, norm_n, objective_value) VALUES (?, ?, ?, 1, 'middle', ?, ?, ?, ?)",
                (
                    game_id,
                    g["pid"],
                    f["metric"],
                    f["value"],
                    f["norm_mean"],
                    f["norm_n"],
                    f["objective_value"],
                ),
            )
            conn.execute(
                "INSERT INTO game_findings VALUES (?, ?, ?, ?, 'norm', ?)",
                (game_id, f["metric"], f["polarity"], f["z"], rank),
            )
    conn.commit()


def _champions(case: dict[str, Any]) -> Champions:
    return Champions(
        SimpleNamespace(
            champions=lambda: [
                {"key": key, "id": ddragon, "name": name, "tags": []}
                for key, ddragon, name in case["champions"]
            ]
        )
    )


def _repo(case: dict[str, Any]) -> CoachingRepository:
    conn = sqlite3.connect(":memory:")
    for statement in DDL:
        conn.execute(statement)
    _seed(conn, case)
    return CoachingRepository(SimpleNamespace(connection=conn), ACCOUNT)


# --- Sorties telles que Rust les porte ---

EVENT_FIELDS = ("time", "label", "who", "delta_text", "color")
STACK_FIELDS = ("time", "label", "mine", "delta", "delta_text", "color", "left", "width", "delay")
PLAYER_FIELDS = (
    "rank",
    "champion",
    "portrait",
    "role",
    "kda",
    "me",
    "badge",
    "tone",
    "impact_text",
    "left",
    "width",
)


def _keep(row: dict[str, Any], fields: Iterable[str]) -> dict[str, Any]:
    return {key: row[key] for key in fields}


def shaped(page: dict[str, Any]) -> dict[str, Any]:
    """La page du Python sous la forme de `GamePage` : sans `events` ni `pid`, `Markup` en texte, la phrase du
    modèle absent normalisée."""
    impact = page["impact"]
    out = {
        **page,
        "curve": str(page["curve"]) if page["curve"] is not None else None,
        "curve_note": (page["curve_note"] or "").replace(OLD_RETRAIN, NEW_RETRAIN) or None,
        "impact": {
            "available": impact["available"],
            "stack": [_keep(e, STACK_FIELDS) for e in impact.get("stack", [])],
            "costly": [_keep(e, EVENT_FIELDS) for e in impact["costly"]],
            "profitable": [_keep(e, EVENT_FIELDS) for e in impact["profitable"]],
            "attributed": impact.get("attributed"),
            "residual": impact.get("residual"),
        },
    }
    if page["deaths"]:  # `untraded` d'une ligne se lit dans `traded` (None)
        rows = [{k: v for k, v in row.items() if k != "untraded"} for row in page["deaths"]["rows"]]
        out["deaths"] = {**page["deaths"], "rows": rows}
    if page["ranking"]:
        out["ranking"] = {
            "teams": [
                {**team, "players": [_keep(p, PLAYER_FIELDS) for p in team["players"]]}
                for team in page["ranking"]["teams"]
            ]
        }
    return out


def list_of(case: dict[str, Any]) -> dict[str, Any]:
    """`games_view` sur la base du cas."""
    return review.games_view(_repo(case), _champions(case), _parse(case["now"]))


def page_of(case: dict[str, Any]) -> Optional[dict[str, Any]]:
    """`game_page` de la partie du cas, `None` si elle est inconnue."""
    draft = case["draft"]
    page = review.game_page(
        _repo(case),
        case["game_id"],
        _champions(case),
        fixture_model() if case["model"] else None,
        _parse(case["now"]),
        review=case["review"],
        draft_of=(lambda _game, _roles: draft) if draft else None,
    )
    return shaped(page) if page else None


# --- Les cas ---


def _champion_rows(conn: sqlite3.Connection) -> list[list[Any]]:
    """Les champions de `parity.db`, `[clé, id Data Dragon, nom]` : un nom par clé."""
    rows = conn.execute("SELECT id, key, name FROM champions ORDER BY id LIMIT 14").fetchall()
    return [[key, ddragon, name] for key, ddragon, name in rows]


def _game(
    game_id: int,
    keys: list[int],
    created: str,
    *,
    roles: bool = True,
    tl: Optional[dict[str, Any]] = None,
    rows: Optional[list[list[Any]]] = None,
    raw: Optional[dict[str, Any]] = None,
    win: bool = True,
    duration_s: Optional[int] = 1500,
    **extra: Any,
) -> dict[str, Any]:
    """Une partie du cas : le brut, la timeline, les postes et ce que la base en dit."""
    raw = raw if raw is not None else match(game_id, keys, win=win)
    base = {
        "id": game_id,
        "account": ACCOUNT,
        "queue": 420,
        "created": created,
        "duration_s": duration_s,
        "pid": ME,
        "game": raw,
        "timeline": tl,
        "roles": {str(pid): role for pid, role in ROLES.items()} if roles else {},
        "impacts": rows or [],
        "rank": None,
        "prediction": None,
        "verdicts": [],
        "findings": [],
    }
    return {**base, **extra}


def _case(label: str, op: str, games: list[dict[str, Any]], champions: Any, **fields: Any) -> dict:
    return {
        "label": label,
        "op": op,
        "champions": champions,
        "games": games,
        "now": "2026-12-08 22:30:00",
        "game_id": games[0]["id"] if games else 0,
        "review": False,
        "model": True,
        "draft": 0.0,
        **fields,
    }


def _rank(delta: Optional[int], lp: int = 45, tier: str = "EMERALD", division: Any = "II") -> dict:
    return {"tier": tier, "division": division, "lp": lp, "lp_delta": delta}


def _findings() -> list[dict[str, Any]]:
    """Quatre constats : norme et objectif, norme seule, rien de fiable, écart face à l'adversaire."""

    def finding(metric: str, polarity: str, z: float, value: float, **fields: Any) -> dict:
        return {
            "metric": metric,
            "polarity": polarity,
            "z": z,
            "value": value,
            "norm_mean": None,
            "norm_n": None,
            "objective_value": None,
            **fields,
        }

    return [
        finding(
            "deaths_before_14", "negative", -1.8, 3.0, norm_mean=1.4, norm_n=30, objective_value=1.0
        ),
        finding("solo_deaths", "negative", -1.1, 2.0, norm_mean=0.8, norm_n=30),
        finding("cs_per_min", "positive", 1.2, 8.14, norm_mean=7.0, norm_n=10),
        finding(
            "gold_diff_15", "positive", 1.5, 412.0, norm_mean=0.0, norm_n=20, objective_value=150.0
        ),
    ]


def _verdicts() -> list[dict[str, Any]]:
    """Trois axes jugés : cible de norme (plus est mieux, moins est mieux) et objectif OneTricks."""
    return [
        {"metric": "cs_10", "target": 60.0, "value": 64.0, "held": True, "reference": "norm"},
        {
            "metric": "deaths_before_14",
            "target": 2.0,
            "value": 3.0,
            "held": False,
            "reference": "norm",
        },
        {
            "metric": "cs_per_min",
            "target": 7.0,
            "value": 8.14,
            "held": True,
            "reference": "objective",
        },
    ]


def _game_cases(conn: sqlite3.Connection, keys: list[int], champions: list[list[Any]]) -> Iterable:
    full = match(1, keys)
    big = timeline(EVENTS, FRAMES)
    mini = timeline(MINI_EVENTS, MINI_FRAMES)
    rows = impact_rows(full, big)
    own = {
        "tl": big,
        "rows": rows,
        "rank": _rank(18),
        "prediction": [0.537, "wp-test"],
        "verdicts": _verdicts(),
        "findings": _findings(),
    }
    ended = "2026-12-08 20:25:00"  # fin de la partie 1 : 2 h 05 avant `now`
    known = champions[:9] + champions[10:]  # le participant 10 n'est pas connu de Data Dragon
    yield _case(
        "normale",
        "page",
        [_game(1, keys, CREATED, **own)],
        known,
        draft=0.35,
        now="2026-12-08 22:30:00",
    )
    assert ended
    yield _case(
        "defaite_sans_modele",
        "page",
        [_game(2, keys, CREATED, win=False, **{**own, "rank": _rank(-14)})],
        champions,
        model=False,
    )
    yield _case(
        "revue_remake",
        "page",
        [
            _game(
                3,
                keys,
                CREATED,
                raw=match(3, keys, remake=True, duration=210),
                duration_s=None,
                rank=_rank(0),
            )
        ],
        champions,
        review=True,
        now="2026-12-08 20:03:00",
    )
    yield _case(
        "version_autre",
        "page",
        [
            _game(
                4,
                keys,
                CREATED,
                **{
                    **own,
                    "rows": [[*row[:4], "wp-autre+c3"] for row in rows],
                    "rank": _rank(None, tier="MASTER", division=None, lp=120),
                },
            )
        ],
        champions,
        draft=-0.6,
    )
    yield _case(
        "sans_impact",
        "page",
        [_game(5, keys, CREATED, tl=mini, findings=_findings()[1:2])],
        champions,
    )
    yield _case("sans_timeline", "page", [_game(6, keys, CREATED)], champions)
    yield _case(
        "courbe_vide",
        "page",
        [
            _game(
                7,
                keys,
                CREATED,
                tl={"frames": []},
                rows=[[ME, 95_000, "death_solo", -0.031, "wp-x+c3"]],
            )
        ],
        champions,
    )
    yield _case(
        "poste_inconnu",
        "page",
        [
            _game(
                8,
                keys,
                CREATED,
                roles=False,
                tl=mini,
                rows=[[ME, 95_000, "death_solo", -0.031, "x"]],
            )
        ],
        [],
    )
    atakhan = timeline(
        (_kill(95_000, 8, ME), _monster(100_000, 1, "ATAKHAN")),
        MINI_FRAMES,
    )
    yield _case(
        "objectif_inconnu",
        "page",
        [
            _game(
                9,
                keys,
                CREATED,
                tl=atakhan,
                rows=[[ME, 95_000, "death_solo", -0.031, "wp-autre+c3"]],
            )
        ],
        champions,
    )
    yield _case("introuvable", "page", [], champions, game_id=99)


def _list_cases(champions: list[list[Any]], keys: list[int]) -> Iterable:
    rows = [[ME, 95_000, "death_solo", -0.031, "wp-x+c3"], [ME, 600_000, "kill", 0.0721, "wp-x+c3"]]
    days = lambda n: (_parse(CREATED) - timedelta(days=n)).strftime(FORMAT)  # noqa: E731
    games = [
        _game(11, keys, days(0), rank=_rank(18), rows=rows),
        _game(12, keys, days(1), win=False, rank=_rank(-14), rows=rows[:1]),
        _game(13, keys, days(2), rank=_rank(0), roles=False),
        _game(14, keys, days(3), rank=_rank(None), duration_s=None),
        _game(15, keys, days(4), raw={"gameId": 15}),  # brut illisible : passée
        _game(16, keys, days(5), queue=999, account=OTHER),  # le compte d'un autre
        _game(17, keys, days(6), queue=1700, win=False),
    ]
    yield _case("liste", "list", games, champions[:9] + champions[10:])
    yield _case("liste_vide", "list", [], champions)
    yield _case("liste_une", "list", games[:1], champions)


def cases(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `client_games` : voir l'en-tête du fichier."""
    champions = _champion_rows(conn)
    keys = [row[0] for row in champions[:10]]
    for case in _list_cases(champions, keys):
        yield case, list_of(case)
    for case in _game_cases(conn, keys, champions):
        yield case, page_of(case)


# --- Démo (`demo_views.py`) ---


def demo_database(database: Path) -> Path:
    """Une copie de la base de la démo avec les impacts de la dernière partie, sa photo de rang et sa
    prédiction : l'écran Parties montre les parties de `parity.db`, la page d'une partie sa revue.
    """
    prepared = database.with_name("demo-games.db")
    shutil.copyfile(database, prepared)
    conn = sqlite3.connect(prepared)
    for statement in DDL[5:7]:  # `game_impact` et la photo de rang n'y sont peut-être pas
        conn.execute(statement.replace("CREATE TABLE", "CREATE TABLE IF NOT EXISTS"))
    row = conn.execute(
        "SELECT raw_game, raw_timeline, puuid, game_creation_utc, duration_s FROM game_records "
        "WHERE game_id = ?",
        (DEMO_GAME,),
    ).fetchone()
    game, tl = json.loads(row[0]), json.loads(row[1])
    version = f"{fixture_model().version}+c{winprob_config.WINPROB_IMPACT_CONVENTION}"
    conn.execute("DELETE FROM game_impact WHERE game_id = ?", (DEMO_GAME,))
    conn.executemany(
        "INSERT INTO game_impact VALUES (?, ?, ?, ?, ?, ?)",
        [
            (DEMO_GAME, pid, ms, kind, delta, version)
            for pid, ms, kind, delta, _ in impact_rows(game, tl)
        ],
    )
    ended = _parse(row[3]) + timedelta(seconds=row[4] or 0)
    conn.execute("DELETE FROM rank_snapshots WHERE game_id = ?", (DEMO_GAME,))
    conn.execute(
        "INSERT INTO rank_snapshots (captured_utc, queue, tier, division, lp, lp_delta, game_id, puuid) "
        "VALUES (?, 'RANKED_SOLO_5x5', 'EMERALD', 'II', 44, -14, ?, ?)",
        (ended.strftime(FORMAT), DEMO_GAME, row[2]),
    )
    # La table des prédictions de la démo n'a que les identifiants : on lui ajoute ce que lit la page.
    for column in ("predicted_probability REAL", "model_version TEXT"):
        conn.execute(f"ALTER TABLE predictions ADD COLUMN {column}")
    conn.execute("DELETE FROM predictions WHERE game_id = ?", (DEMO_GAME,))
    conn.execute(
        "INSERT INTO predictions (game_id, predicted_probability, model_version) VALUES (?, 0.537, ?)",
        (DEMO_GAME, fixture_model().version),
    )
    conn.commit()
    conn.close()
    return prepared


def demo_commands(scene: str, database: Path, now: str) -> dict[str, Any]:
    """Les commandes de la scène, comme les routes `/parties`, `/parties/{id}` et `/postgame` : la liste des
    parties de la démo, la page de la dernière, sa revue."""
    prepared = demo_database(database)
    conn = sqlite3.connect(prepared)
    try:
        repo = CoachingRepository(SimpleNamespace(connection=conn))
        repo.account = repo.last_account()
        champions = _demo_champions(conn)
        instant = _parse(now)
        if scene == "parties":
            return {"games_view": review.games_view(repo, champions, instant)}
        page = review.game_page(
            repo,
            DEMO_GAME,
            champions,
            fixture_model(),
            instant,
            review=scene == "postgame",
            draft_of=lambda game, roles: recorded_draft(game, str(prepared), roles),
        )
        return {("postgame" if scene == "postgame" else "game_page"): shaped(page)}
    finally:
        conn.close()


def _demo_champions(conn: sqlite3.Connection) -> Champions:
    """Les champions de la base de la démo, hors ligne (comme le client)."""
    renamed = {62: "Wukong", 200: "Bel'Veth", 888: "Renata Glasc"}  # comme `demo_views`
    rows = conn.execute("SELECT id, key, name FROM champions ORDER BY id").fetchall()
    return Champions(
        SimpleNamespace(
            champions=lambda: [
                {"key": key, "id": ddragon, "name": renamed.get(key, name), "tags": []}
                for key, ddragon, name in rows
            ]
        )
    )
