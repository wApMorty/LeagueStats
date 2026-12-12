"""Sonde `client_home` : l'accueil du client (SPEC-67 §4.2, tâche 361 b).

`home_view` de `src/client/home.py` sur une copie en mémoire de `parity.db` (les 40 parties personnelles
analysées par `analyze_pending`, plus les tables des axes, des rangs et des prédictions), à un instant
fixe. Un cas = une base : l'entrée dit quelles parties garder, quels axes, verdicts, photos de rang et
prédictions y ajouter, quels champions Data Dragon connaît l'écran, et l'instant ; la sortie est la vue.
`rust/crates/ls-app/tests/parity_home.rs` reconstruit la même base et compare les JSON.

Les puuid sont ceux, déjà anonymisés, de `parity.db` (`p0048`, `p0006`) ; `p9999` n'a aucune partie.

La carte de rang de la vue Python porte tout ce que lit l'écran Rang ; l'accueil n'en lit que six
champs. `home_json` les garde seuls : c'est la forme de `ls_domain::view::HomeView`, et celle que les
données `demo/` (tâche 366) tirent du Python.
"""

import sqlite3
from datetime import datetime, timedelta, timezone
from types import SimpleNamespace
from typing import Any, Iterable

from src.client.draft_view import Champions
from src.client.home import home_view
from src.coaching import findings as co_findings
from src.coaching import grid as co_grid
from src.repositories.coaching import CoachingRepository

RANK_FIELDS = ("name", "hue", "tier", "lp", "note", "spark")
FORMAT = "%Y-%m-%d %H:%M:%S"
MAIN = "p0048"  # le compte aux 35 parties
SECOND = "p0006"  # le compte de la dernière partie : 5 parties
EMPTY = "p9999"  # un compte sans partie


def home_json(view: dict[str, Any]) -> dict[str, Any]:
    """La vue de l'accueil telle que Rust la porte : la carte de rang réduite à `RANK_FIELDS`."""
    rank = view["rank"]
    if rank is None:
        return view
    reduced = {key: rank[key] for key in RANK_FIELDS}
    if reduced["spark"] is not None:
        reduced["spark"] = str(
            reduced["spark"]
        )  # `Markup` est une `str` ; le JSON n'en veut qu'une
    return {**view, "rank": reduced}


def _memory(
    conn: sqlite3.Connection, ddl: tuple[str, ...], merged: str | None, games: bool
) -> sqlite3.Connection:
    """`parity.db` en mémoire avec les tables du coach ; toutes les parties au compte `merged` s'il est
    donné, aucune sans `games`. `captured_utc` n'existe pas dans `parity.db` : la capture vaut la
    création."""
    memory = sqlite3.connect(":memory:")
    conn.backup(memory)
    for statement in ddl:
        memory.execute(statement)
    memory.execute("ALTER TABLE game_records ADD COLUMN captured_utc TEXT")
    memory.execute("UPDATE game_records SET captured_utc = game_creation_utc")
    if merged:
        memory.execute("UPDATE game_records SET puuid = ?", (merged,))
    if not games:
        memory.execute("DELETE FROM game_records")
    return memory


def _analyze(memory: sqlite3.Connection, table, skip_modulus: int | None) -> None:
    """`analyze_pending` avec les objectifs synthétiques de `table` (aucun si `table` est None, ni pour
    un champion multiple de `skip_modulus`)."""

    def objective(champion_id: int, role: str) -> dict[str, co_grid.Reference]:
        if table is None or champion_id % skip_modulus == 0:
            return {}
        return {m: co_grid.Reference(v[0], v[1], v[2], v[3]) for m, v in table[role].items()}

    co_findings.analyze_pending(SimpleNamespace(connection=memory), objective)


def _end(row: tuple[Any, ...]) -> datetime:
    """Fin de la partie `(création, durée)` : son début plus sa durée."""
    return datetime.strptime(row[0], FORMAT) + timedelta(seconds=row[1] or 0)


def _champions(memory: sqlite3.Connection) -> list[list[Any]]:
    """Les champions joués, `[clé, id Data Dragon, nom]`, dont deux renommés (le nom affiché n'est pas
    l'id) ; le premier est absent : « Champion N », sans portrait."""
    played = sorted(
        {
            row[0]
            for row in memory.execute(
                "SELECT champion_id FROM game_metrics WHERE is_player = 1 AND champion_id IS NOT NULL"
            )
        }
    )
    names = {
        key: (ddragon, name)
        for key, ddragon, name in memory.execute("SELECT id, key, name FROM champions")
    }
    renamed = {62: "Wukong", 200: "Bel'Veth", 888: "Renata Glasc"}
    return [[key, names[key][0], renamed.get(key, names[key][1])] for key in played[1:]]


def _snapshots(
    account: str,
    count: int,
    *,
    queue: str = "RANKED_SOLO_5x5",
    first: str = "2026-11-20 10:00:00",
    tier: str = "EMERALD",
    division: str | None = "II",
    lp: int = 40,
    step: int = 17,
) -> list[list[Any]]:
    """`count` photos d'un compte, une tous les deux jours à partir de `first`, la LP montant de `step`."""
    start = datetime.strptime(first, FORMAT)
    return [
        [
            (start + timedelta(days=2 * i)).strftime(FORMAT),
            queue,
            tier,
            division,
            lp + step * i,
            account,
        ]
        for i in range(count)
    ]


def cases(
    conn: sqlite3.Connection,
    ddl: tuple[str, ...],
    objectives: dict[str, dict[str, list[Any]]],
    skip_modulus: int,
) -> Iterable[tuple[Any, ...]]:
    """Sonde `client_home` : voir l'en-tête du fichier."""
    top = list(co_grid.GRID["top"])
    scenarios: list[dict[str, Any]] = [
        {  # deux axes actifs (axes pleins), l'un jugé, l'autre pas ; session en cours ; deux files
            "name": "axes_pleins",
            "goals": [
                [1, top[0], "top", 14.5, "player", "active", "norm"],
                [2, top[3], "top", 1.2, "proposed", "active", "objective"],
                [3, top[1], "top", 100.0, "player", "dropped", "norm"],
            ],
            "verdicts": {1: [True, False, True, True, True, False, True]},
            "snapshots": _snapshots(MAIN, 6)
            + _snapshots(MAIN, 3, queue="RANKED_FLEX_SR", tier="GOLD", division="IV", lp=10),
            "predictions": True,
            "after_min": 40,
        },
        {  # un axe, une place libre avec la proposition du coach, le message d'une écriture
            "name": "un_axe",
            "goals": [[1, top[2], "top", 120.0, "proposed", "active", "norm"]],
            "verdicts": {1: [True, True, False]},
            "snapshots": _snapshots(MAIN, 3),
            "notice": "Axe clos",
            "after_min": 40,
        },
        {
            "name": "sans_axe",
            "goals": [],
            "snapshots": _snapshots(MAIN, 4),
            "after_min": 3 * 24 * 60,
        },
        {  # aucun objectif : pas de proposition, la raison s'affiche
            "name": "sans_proposition",
            "goals": [],
            "objectives": None,
            "snapshots": _snapshots(MAIN, 2),
            "after_min": 100,
        },
        {  # aucune partie : le compte vient de la photo de rang, la file flexible seule
            "name": "aucune_partie",
            "games": False,
            "goals": [],
            "snapshots": _snapshots(
                EMPTY,
                3,
                queue="RANKED_FLEX_SR",
                tier="SILVER",
                division="I",
                lp=70,
                step=-9,
            ),
            "now": "2026-12-11 09:00:00",
        },
        {
            "name": "sans_photo",
            "goals": [],
            "snapshots": [],
            "after_min": 12 * 24 * 60 + 5,
        },
        {
            "name": "une_photo",
            "goals": [],
            "snapshots": _snapshots(MAIN, 1),
            "after_min": 90,
        },
        {  # Maître : pas de division ; la photo la plus ancienne est hors des 30 jours
            "name": "maitre",
            "goals": [],
            "snapshots": _snapshots(
                MAIN,
                1,
                first="2026-10-01 08:00:00",
                tier="DIAMOND",
                division="I",
                lp=95,
            )
            + _snapshots(
                MAIN,
                3,
                first="2026-11-25 08:00:00",
                tier="MASTER",
                division=None,
                lp=140,
                step=-30,
            ),
            "after_min": 5,
        },
        {  # deux comptes : le dernier vu n'a que cinq parties, les tableaux restent minces
            "name": "deux_comptes",
            "merged": None,
            "goals": [],
            "snapshots": _snapshots(MAIN, 3)
            + _snapshots(SECOND, 4, tier="PLATINUM", division="III"),
            "predictions": True,
            "after_min": 61,
        },
    ]
    for scenario in scenarios:
        merged = scenario.get("merged", MAIN)
        table = scenario.get("objectives", objectives)
        memory = _memory(conn, ddl, merged, scenario.get("games", True))
        _analyze(memory, table, skip_modulus)
        rows = memory.execute(
            "SELECT game_id, game_creation_utc, duration_s, puuid FROM game_records "
            "ORDER BY game_creation_utc, game_id"
        ).fetchall()
        last = max((_end(row[1:3]) for row in rows), default=None)
        now = (
            scenario["now"]
            if "now" in scenario
            else (last + timedelta(minutes=scenario["after_min"])).strftime(FORMAT)
        )
        account = rows[-1][3] if rows else None
        mine = [row[0] for row in rows if row[3] == account]
        goals = scenario["goals"]
        memory.executemany(
            "INSERT INTO coaching_goals (id, metric, role, target, origin, status, started_utc, reference) "
            "VALUES (?, ?, ?, ?, ?, ?, '2026-12-01 10:00:00', ?)",
            goals,
        )
        verdicts = [
            [goal_id, game_id, 1.5 + index, int(held)]
            for goal_id, helds in scenario.get("verdicts", {}).items()
            for index, (game_id, held) in enumerate(zip(mine[-len(helds) :], helds))
        ]
        memory.executemany("INSERT INTO goal_verdicts VALUES (?, ?, ?, ?)", verdicts)
        snapshots = scenario["snapshots"]
        memory.executemany(
            "INSERT INTO rank_snapshots (captured_utc, queue, tier, division, lp, puuid) VALUES (?, ?, ?, ?, ?, ?)",
            snapshots,
        )
        predictions = (
            [
                [game_id, champion, champion if index % 3 else champion + 1]
                for index, (game_id, champion) in enumerate(
                    memory.execute(
                        "SELECT game_id, champion_id FROM game_metrics WHERE is_player = 1 "
                        "GROUP BY game_id ORDER BY game_id"
                    )
                )
                if index % 5 != 4
            ]
            if scenario.get("predictions")
            else []
        )
        memory.executemany("INSERT INTO predictions VALUES (?, ?, ?)", predictions)
        champions = _champions(memory)
        assets = SimpleNamespace(
            champions=lambda champions=champions: [
                {"key": key, "id": ddragon, "name": name, "tags": []}
                for key, ddragon, name in champions
            ]
        )
        repo = CoachingRepository.played(SimpleNamespace(connection=memory), None)
        view = home_view(
            repo,
            Champions(assets),
            datetime.strptime(now, FORMAT).replace(tzinfo=timezone.utc),
            scenario.get("notice"),
        )
        case_input = {
            "name": scenario["name"],
            "merged_puuid": merged,
            "objectives": table,
            "skip_modulus": skip_modulus,
            "games": scenario.get("games", True),
            "goals": goals,
            "verdicts": verdicts,
            "snapshots": snapshots,
            "predictions": predictions,
            "champions": champions,
            "now": now,
            "notice": scenario.get("notice"),
        }
        yield case_input, home_json(view), {"float_abs": 1e-9}
