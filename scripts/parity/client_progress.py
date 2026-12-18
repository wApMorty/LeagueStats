"""Sonde `client_progress` : les écrans Rang, Progression et Calibration du client (SPEC-68 §4, tâche 372 b).

`rank_view`, `progression_view` et `calibration_view` de `src/client/data.py` (avec les graphiques de
`charts.py`, `trends` et `patterns` de `coaching/progression.py` et `diagnose` de
`draft/calibration_notice.py`). Un cas = une vue, discriminé par `op` :

- `rank` : `photos` (les photos de rang d'un compte, de la plus ancienne à la plus récente) ;
- `progression` : `roles` (parties analysées par poste), `history` (les lignes du poste affiché, de la plus
  récente à la plus ancienne) et `role` (le poste demandé, ou `None`) ;
- `calibration` : `rows` (les prédictions de chaque version, `[probabilité, issue ou None]`), `version`
  (demandée), `phase` (du client) et `current` (le réglage en vigueur : K et version).

Les données sont **fictives**, tirées d'un générateur à graine fixe. Les lectures de la base (comptes, versions,
photos) ne sont pas dans la sonde : `ls-db` et `ls-app::commands::progress` les testent.

Écarts de Rust, hors de la sonde : `proposal` et `brier_value` de la vue de calibration (la proposition est une
valeur de `ls-draft`, la vue ne la porte pas), et le message de l'application, qui perd sa phrase sur le
redémarrage du Live Coach (pas de console). Les clés absentes d'une carte de file vide valent `None`.
`ls-app/tests/parity_progress.rs` rejoue les cas.
"""

import random
import shutil
import sqlite3
from contextlib import contextmanager
from datetime import datetime, timedelta, timezone
from math import exp, log
from pathlib import Path
from types import SimpleNamespace
from typing import Any, Iterable, Iterator, Optional
from unittest import mock

from src.client import data
from src.client.db import read_only
from src.config_constants import AnalysisConfig, analysis_config
from src.repositories.coaching import CoachingRepository

FORMAT = "%Y-%m-%d %H:%M:%S"
ACCOUNT = "p0001"
SOLO, FLEX = "RANKED_SOLO_5x5", "RANKED_FLEX_SR"
# `calibration.json` est ignoré par git (le réglage de l'utilisateur) : la scène de l'écran Calibration
# s'appelle `calibrage`.
DEMO_VIEWS = {
    "rang": "rank_view",
    "progression": "progression_view",
    "calibrage": "calibration_view",
}
DEMO_SCENES = tuple(DEMO_VIEWS)
DEMO_ACCOUNT = "p0048"  # le compte de `parity.db`
DEMO_VERSION = "spec43-v1"
PREDICTIONS_DDL = (
    "CREATE TABLE predictions (game_id INTEGER, predicted_probability REAL, outcome INTEGER, "
    "model_version TEXT, puuid TEXT)"
)


def defaults() -> dict[str, Any]:
    """Le réglage du code : les K et la version de `AnalysisConfig`, sans `calibration.json`."""
    fresh = AnalysisConfig()
    return {
        "K_MATCHUP": fresh.K_MATCHUP,
        "K_SYNERGY": fresh.K_SYNERGY,
        "K_INTRINSIC": fresh.K_INTRINSIC,
        "MODEL_VERSION": fresh.MODEL_VERSION,
    }


@contextmanager
def pinned(current: Optional[dict[str, Any]] = None) -> Iterator[None]:
    """`analysis_config` au réglage `current` (celui du code par défaut), jamais celui de `calibration.json`."""
    with mock.patch.multiple(analysis_config, **(current or defaults())):
        yield


# --- Rang ---


def _photo(
    day: str,
    lp: int,
    *,
    queue: str = SOLO,
    tier: str = "EMERALD",
    division: Optional[str] = "II",
    record: Optional[tuple[int, int]] = None,
    delta: Optional[int] = None,
    game: Optional[int] = None,
) -> dict[str, Any]:
    wins, losses = record if record else (None, None)
    return {
        "captured": f"{day} 10:00:00",
        "queue": queue,
        "tier": tier,
        "division": division,
        "lp": lp,
        "wins": wins,
        "losses": losses,
        "lp_delta": delta,
        "game_id": game,
    }


def rank_of(case: dict[str, Any]) -> dict[str, Any]:
    """`rank_view` des photos du cas ; les clés d'une carte vide valent `None`."""
    view = data.rank_view(case["photos"])
    empty = {"tier": None, "lp": None, "stats": None, "note": None}
    cards = [{**empty, **card} for card in view["cards"]]
    return {**view, "cards": cards}


def _rank_cases() -> Iterable[dict[str, Any]]:
    rising = [
        _photo("2026-11-15", 40, record=(30, 24)),
        _photo("2026-11-18", 58, record=(31, 24), delta=18, game=101),
        _photo("2026-11-18", 58, record=(31, 24)),  # une photo de démarrage : un plateau
        _photo("2026-11-18", 58, record=(31, 24)),
        _photo("2026-11-21", 44, record=(31, 25), delta=-14, game=102),
        _photo("2026-11-25", 63, record=(32, 25), delta=19, game=103),
        _photo("2026-11-30", 81, record=(33, 25), delta=18, game=104),
        _photo("2026-12-02", 0, division="I", record=(34, 25), delta=19, game=105),
        _photo("2026-12-06", 17, division="I", record=(35, 25), delta=17, game=106),
        _photo("2026-12-10", 17, division="I", record=(35, 25)),
    ]
    flex = [
        _photo("2026-11-20", 12, queue=FLEX, tier="DIAMOND", division="IV", record=(5, 5)),
        _photo("2026-12-01", 30, queue=FLEX, tier="DIAMOND", division="IV", record=(7, 5)),
        _photo("2026-12-09", 22, queue=FLEX, tier="DIAMOND", division="IV", record=(7, 6)),
    ]
    long_run = [
        _photo(
            (datetime(2026, 10, 1) + timedelta(days=3 * i)).strftime("%Y-%m-%d"),
            (17 * i) % 100,
            division=("IV", "III", "II", "I")[min(i // 6, 3)],
            record=(i + 10, i + 8),
            delta=(i % 7) * 5 - 12 if i % 4 else None,
            game=200 + i,
        )
        for i in range(24)
    ]
    master = [
        _photo(
            "2026-12-01",
            20,
            tier="MASTER",
            division=None,
            record=(60, 50),
            delta=14,
            game=1,
        ),
        _photo(
            "2026-12-04",
            120,
            tier="MASTER",
            division=None,
            record=(64, 50),
            delta=22,
            game=2,
        ),
        _photo(
            "2026-12-08",
            20,
            tier="GRANDMASTER",
            division=None,
            record=(0, 0),
            delta=-9,
            game=3,
        ),
    ]
    yield {"label": "vide", "photos": []}
    yield {"label": "une_photo", "photos": rising[:1]}
    yield {
        "label": "normale",
        "photos": sorted(rising + flex, key=lambda p: p["captured"]),
    }
    yield {"label": "flexible_seule", "photos": flex}
    yield {"label": "sur_trente_jours", "photos": long_run}
    yield {"label": "maitre_et_au_dela", "photos": master}
    yield {
        "label": "sans_victoires_ni_variation",
        "photos": [
            _photo("2026-12-01", 10, tier="GOLD", division="III"),
            _photo("2026-12-05", 55, tier="GOLD", division="III"),
        ],
    }
    yield {
        "label": "meme_instant",
        "photos": [
            _photo("2026-12-05", 40, record=(3, 1), delta=10, game=1),
            _photo("2026-12-05", 40, record=(3, 1), delta=10, game=2),
        ],
    }


# --- Progression ---


def _line(
    game: int,
    metric: str,
    value: float,
    *,
    norm: Optional[float] = None,
    n: Optional[int] = 30,
    z: Optional[float] = None,
    objective: Optional[float] = None,
    z_objective: Optional[float] = None,
) -> dict[str, Any]:
    return {
        "game_id": game,
        "metric": metric,
        "value": round(value, 3),
        "norm_mean": norm,
        "norm_n": n if norm is not None else None,
        "z_norm": None if z is None else round(z, 3),
        "objective_value": objective,
        "z_objective": None if z_objective is None else round(z_objective, 3),
    }


def _top_history(games: int) -> list[dict[str, Any]]:
    """Le haut de la grille d'un joueur qui progresse en CS, recule en morts précoces et pique en or."""
    rng = random.Random(7)
    rows = []
    for i in range(games):  # 0 : la plus récente
        game = 1000 - i
        reliable = 30 if i < 16 else 9  # les plus anciennes ont une norme en construction
        cs = 62 - 0.6 * i + rng.uniform(-2, 2)
        rows.append(
            _line(
                game,
                "cs_10",
                cs,
                norm=52.0,
                n=reliable,
                z=(cs - 52) / 6,
                objective=60.0,
            )
            | {"z_objective": round((cs - 60) / 5, 3)}
        )
        gold = rng.gauss(0, 300)
        rows.append(_line(game, "gold_diff_15", gold, norm=0.0, n=reliable, z=gold / 350))
        deaths = 3.0 if i < 7 else 1.0
        rows.append(
            _line(
                game,
                "deaths_before_14",
                deaths,
                norm=1.5,
                n=reliable,
                z=(1.5 - deaths) / 1.0,
            )
        )
        solo = float(rng.randint(0, 2))
        rows.append(_line(game, "solo_deaths", solo, norm=0.9, n=reliable, z=(0.9 - solo) / 0.8))
        if i < 3:  # trop peu de lignes pour un verdict
            rows.append(_line(game, "damage_per_min", 640 + 10 * i, norm=600.0, z=0.4))
    return rows


def _flat_history(role_metrics: Iterable[str], games: int, *, norm: bool = True) -> list[dict]:
    """Des valeurs constantes (aucun écart à comparer) ; sans norme si `norm` est faux."""
    rows = []
    for i in range(games):
        for metric in role_metrics:
            rows.append(
                _line(
                    500 - i,
                    metric,
                    4.0,
                    norm=3.0 if norm else None,
                    z=0.5 if norm else None,
                )
            )
    return rows


def _varied_history(metrics: Iterable[str], games: int, seed: int) -> list[dict]:
    rng = random.Random(seed)
    rows = []
    for i in range(games):
        for metric in metrics:
            value = 5 + rng.uniform(-1, 1) * (1 + i / 4)
            rows.append(_line(900 - i, metric, value, norm=5.0, z=(value - 5) / 1.2))
    return rows


def progression_of(case: dict[str, Any]) -> dict[str, Any]:
    """`progression_view` du cas."""
    return data.progression_view(case["roles"], case["history"], case["role"])


def _progression_cases() -> Iterable[dict[str, Any]]:
    yield {
        "label": "normale_top",
        "roles": {"top": 22, "jungle": 4, "middle": 1},
        "history": _top_history(22),
        "role": None,
    }
    yield {
        "label": "peu_de_parties",
        "roles": {"middle": 3},
        "history": _varied_history(["cs_10", "gold_diff_15", "solo_deaths"], 3, 1),
        "role": "middle",
    }
    yield {
        "label": "entre_deux_seuils",
        "roles": {"jungle": 7, "top": 2},
        "history": _varied_history(["cs_10", "deaths_per_10", "kill_participation"], 7, 2),
        "role": "jungle",
    }
    yield {
        "label": "ecart_nul",
        "roles": {"support": 10},
        "history": _flat_history(["deaths_per_10", "vision_per_min"], 10),
        "role": "support",
    }
    yield {
        "label": "sans_norme",
        "roles": {"bottom": 6},
        "history": _flat_history(["cs_10"], 6, norm=False),
        "role": "bottom",
    }
    yield {"label": "sans_partie", "roles": {}, "history": [], "role": "bottom"}
    yield {
        "label": "poste_inconnu",
        "roles": {"jungle": 3, "support": 9},
        "history": _varied_history(["deaths_per_10", "vision_per_min"], 9, 3),
        "role": "nulle part",
    }


# --- Calibration ---


def _predictions(count: int, seed: int, spread: float) -> list[list[Any]]:
    """`count` prédictions dont l'issue suit `sigmoid(spread · logit(p))` : `spread` > 1, un modèle trop
    prudent ; < 1, trop confiant ; 1, calibré."""
    rng = random.Random(seed)
    rows = []
    for _ in range(count):
        p = round(rng.uniform(0.15, 0.85), 4)
        truth = 1 / (1 + exp(-spread * log(p / (1 - p))))
        rows.append([p, int(rng.random() < truth)])
    return rows


def _repo(case: dict[str, Any]) -> CoachingRepository:
    conn = sqlite3.connect(":memory:")
    conn.execute(PREDICTIONS_DDL)
    for version, rows in case["rows"].items():
        conn.executemany(
            "INSERT INTO predictions VALUES (NULL, ?, ?, ?, ?)",
            [(p, outcome, version, ACCOUNT) for p, outcome in rows],
        )
    conn.execute(
        "INSERT INTO predictions VALUES (NULL, 0.5, 1, 'autre', 'p0002')"
    )  # un autre compte
    conn.commit()
    return CoachingRepository(SimpleNamespace(connection=conn), ACCOUNT)


def calibration_of(case: dict[str, Any]) -> dict[str, Any]:
    """`calibration_view` du cas, sous son réglage en vigueur ; sans la proposition ni `brier_value`."""
    with pinned(case["current"]):
        view = data.calibration_view(_repo(case), case["version"], case["phase"])
    return {k: v for k, v in view.items() if k not in ("proposal", "brier_value")}


def _calibration_cases() -> Iterable[dict[str, Any]]:
    current = defaults()
    applied = {
        **current,
        "K_MATCHUP": 0.72,
        "K_SYNERGY": 1.55,
        "MODEL_VERSION": "spec43-v1+cal1",
    }
    base = {"version": None, "phase": "closed", "current": current}
    cautious = _predictions(130, 11, 1.8)  # trop prudent : un facteur net
    yield {"label": "vide", "rows": {}, **base}
    yield {
        "label": "sous_le_seuil",
        "rows": {
            "spec43-v1": _predictions(29, 1, 1.0),
            "wp-ancien": _predictions(12, 2, 1.0),
        },
        **base,
    }
    yield {
        "label": "diagnostic_sans_proposition",
        "rows": {"spec43-v1": _predictions(60, 3, 1.0)},
        **base,
    }
    yield {"label": "proposition", "rows": {"spec43-v1": cautious}, **base}
    yield {
        "label": "pendant_la_draft",
        "rows": {"spec43-v1": cautious},
        **{**base, "phase": "draft"},
    }
    yield {
        "label": "pendant_la_partie",
        "rows": {"spec43-v1": cautious},
        **{**base, "phase": "game"},
    }
    yield {
        "label": "autre_version_demandee",
        "rows": {"spec43-v1": cautious, "wp-ancien": _predictions(45, 4, 0.6)},
        **{**base, "version": "wp-ancien"},
    }
    yield {
        "label": "version_inconnue_demandee",
        "rows": {"spec43-v1": cautious, "wp-ancien": _predictions(45, 4, 0.6)},
        **{**base, "version": "nulle-part"},
    }
    yield {
        "label": "courante_sans_issue",
        "rows": {
            "wp-ancien": _predictions(45, 4, 0.6),
            "wp-autre": _predictions(40, 5, 1.2),
        },
        **base,
    }
    yield {
        "label": "reglage_applique",
        "rows": {"spec43-v1+cal1": _predictions(110, 6, 0.55)},
        "version": None,
        "phase": "closed",
        "current": applied,
    }
    # Des prédictions sans issue ne comptent pas.
    yield {
        "label": "sans_issue_ignorees",
        "rows": {"spec43-v1": _predictions(35, 8, 1.0) + [[0.5, None]] * 5},
        **base,
    }


# --- Les cas ---


def cases(_conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `client_progress` : voir l'en-tête du fichier."""
    for case in _rank_cases():
        yield {"op": "rank", **case}, rank_of(case)
    for case in _progression_cases():
        yield {"op": "progression", **case}, progression_of(case)
    for case in _calibration_cases():
        yield {"op": "calibration", **case}, calibration_of(case)


# --- Démo (`demo_views.py`) ---


def _demo_ranks() -> list[tuple]:
    """Les photos de rang de la démo : solo sur un mois, flexible sur trois photos (`rank_snapshots`)."""
    start = datetime(2026, 11, 8, 10, tzinfo=timezone.utc)
    rng = random.Random(21)
    rows, lp, wins, losses = [], 24, 40, 33
    for i in range(18):
        win = rng.random() < 0.58
        delta = rng.randint(16, 21) if win else -rng.randint(12, 17)
        lp = max(0, min(99, lp + delta))
        wins, losses = wins + win, losses + (not win)
        when = (start + timedelta(days=1.6 * i)).strftime(FORMAT)
        rows.append((when, SOLO, "EMERALD", "II", lp, wins, losses, delta, 7000 + i))
        if i % 5 == 2:  # une photo de démarrage du Live Coach, sans partie
            rows.append((when, SOLO, "EMERALD", "II", lp, wins, losses, None, None))
    for i, lp_flex in enumerate((12, 31, 22)):
        when = (start + timedelta(days=9 * i + 1)).strftime(FORMAT)
        rows.append((when, FLEX, "DIAMOND", "IV", lp_flex, 6 + i, 5 + i // 2, None, None))
    return sorted(rows, key=lambda row: row[0])


def demo_database(database: Path) -> Path:
    """Une copie de la base de la démo avec des photos de rang et des prédictions fictives : l'écran Rang
    montre un mois de parties classées, l'écran Calibration les prédictions de la version courante.
    """
    prepared = database.with_name("demo-progress.db")
    shutil.copyfile(database, prepared)
    conn = sqlite3.connect(prepared)
    conn.execute("DELETE FROM rank_snapshots")
    conn.executemany(
        "INSERT INTO rank_snapshots (captured_utc, queue, tier, division, lp, wins, losses, "
        "lp_delta, game_id, puuid) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        [(*row, DEMO_ACCOUNT) for row in _demo_ranks()],
    )
    conn.execute("DROP TABLE IF EXISTS predictions")
    conn.execute(PREDICTIONS_DDL)
    conn.executemany(
        "INSERT INTO predictions VALUES (NULL, ?, ?, ?, ?)",
        [(p, outcome, DEMO_VERSION, DEMO_ACCOUNT) for p, outcome in _predictions(140, 31, 1.5)],
    )
    conn.commit()
    conn.close()
    return prepared


def demo_commands(scene: str, database: Path, _now: str) -> dict[str, Any]:
    """La commande de la scène, comme la route `/rang`, `/progression` ou `/calibration` : la vue de la démo,
    du compte de la dernière partie capturée."""
    prepared = demo_database(database)
    with pinned(), read_only(str(prepared)) as db:
        repo = CoachingRepository(db)
        repo.account = repo.last_account()
        roles = repo.player_roles()
        shown = data.default_role(roles)
        calibration = data.calibration_view(repo, None, "closed")
        views = {
            "rank_view": rank_of({"photos": repo.rank_history(repo.account)}),
            "progression_view": data.progression_view(roles, repo.player_history(shown), shown),
            "calibration_view": {
                k: v for k, v in calibration.items() if k not in ("proposal", "brier_value")
            },
        }
    return {DEMO_VIEWS[scene]: views[DEMO_VIEWS[scene]]}
