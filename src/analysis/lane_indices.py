"""Indices mesurés par poste sur `crawl.db` (SPEC-58 §4.3, tâche 292).

Pour chaque poste, trois écarts entre le champion bleu et le champion rouge : CS à 5 min, kills
échangés en lane avant 6 min, XP à 3 min. Un modèle additif apprend un effet par champion, rétréci
(somme / (n + K)). Son gain de MSE hors échantillon dit si l'indice vaut d'être affiché. Calcul hors
Live Coach, à l'étape 4d du pipeline.
"""

import json
import sqlite3
import zlib
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Dict, List, NamedTuple, Optional, Tuple

from ..coaching.metrics import ROLES, _events, _frame, is_remake, participant_roles
from ..config_constants import game_plan_config
from ..winprob.crawl import unpack
from ..winprob.state import BLUE, RED

# Clé de db_meta où le pipeline écrit le JSON des indices.
LANE_INDICES_META_KEY = "lane_indices"
METRICS = ("cs_5", "kills_6", "xp_3")

# Définition des métriques : image de la timeline (une par minute) et borne des kills (ms).
CS_FRAME = 5
XP_FRAME = 3
KILLS_CUTOFF_MS = 6 * 60_000


class _Row(NamedTuple):
    """Une partie et un poste : champions bleu et rouge, écarts bleu − rouge."""

    game_id: int
    blue: int
    red: int
    diffs: Dict[str, float]


def _stat(timeline: Optional[dict], minute: int, pid: int, field: str) -> float:
    """Valeur d'un champ de participantFrames pour `pid` à l'image `minute` (0 si absente)."""
    frame = (_frame(timeline, minute) or {}).get(str(pid)) or {}
    return float(frame.get(field) or 0)


def _lane_kills(timeline: Optional[dict], blue_pid: int, red_pid: int) -> float:
    """Kills entre les deux adversaires de lane avant 6:00 : +1 par kill bleu, −1 par kill rouge."""
    total = 0.0
    for event in _events(timeline, "CHAMPION_KILL"):
        if event.get("timestamp", 0) >= KILLS_CUTOFF_MS:
            continue
        pair = (event.get("killerId"), event.get("victimId"))
        if pair == (blue_pid, red_pid):
            total += 1
        elif pair == (red_pid, blue_pid):
            total -= 1
    return total


def lane_rows(game: dict, timeline: Optional[dict]) -> Dict[str, Tuple[int, int, Dict[str, float]]]:
    """Poste -> (championId bleu, championId rouge, écarts bleu − rouge).

    Postes par `metrics.participant_roles`. Exclut une partie remake, une timeline de moins de
    `LANE_INDEX_MIN_FRAMES` images, et un poste qui n'a pas exactement un joueur par équipe.
    cs_5 : minionsKilled à l'image 5 ; xp_3 : xp à l'image 3 ; kills_6 : kills échangés avant 6:00.
    """
    frames = (timeline or {}).get("frames") or []
    if is_remake(game) or len(frames) < game_plan_config.LANE_INDEX_MIN_FRAMES:
        return {}
    roles = participant_roles(game)
    rows: Dict[str, Tuple[int, int, Dict[str, float]]] = {}
    for lane in ROLES:
        blue = [
            p
            for p in game["participants"]
            if roles.get(p["participantId"]) == lane and p["teamId"] == BLUE
        ]
        red = [
            p
            for p in game["participants"]
            if roles.get(p["participantId"]) == lane and p["teamId"] == RED
        ]
        if len(blue) != 1 or len(red) != 1:
            continue
        b, r = blue[0]["participantId"], red[0]["participantId"]
        diffs = {
            "cs_5": _stat(timeline, CS_FRAME, b, "minionsKilled")
            - _stat(timeline, CS_FRAME, r, "minionsKilled"),
            "kills_6": _lane_kills(timeline, b, r),
            "xp_3": _stat(timeline, XP_FRAME, b, "xp") - _stat(timeline, XP_FRAME, r, "xp"),
        }
        rows[lane] = (blue[0]["championId"], red[0]["championId"], diffs)
    return rows


def _fit(rows: List[_Row]) -> Tuple[Dict[int, Dict[str, float]], Dict[int, int]]:
    """Somme des écarts vus du côté de chaque champion, et nombre de parties par champion."""
    sums: Dict[int, Dict[str, float]] = {}
    counts: Dict[int, int] = {}
    for row in rows:
        for champion, side in ((row.blue, 1.0), (row.red, -1.0)):
            counts[champion] = counts.get(champion, 0) + 1
            acc = sums.setdefault(champion, dict.fromkeys(METRICS, 0.0))
            for metric in METRICS:
                acc[metric] += side * row.diffs[metric]
    return sums, counts


def _effect(
    fit: Tuple[Dict[int, Dict[str, float]], Dict[int, int]], champion: int, metric: str
) -> float:
    """Effet rétréci d'un champion sur une métrique ; 0 si le champion n'est pas dans l'ajustement."""
    sums, counts = fit
    if champion not in counts:
        return 0.0
    return sums[champion][metric] / (counts[champion] + game_plan_config.LANE_INDEX_SHRINK_K)


def _gain(
    fit: Tuple[Dict[int, Dict[str, float]], Dict[int, int]], test: List[_Row], metric: str
) -> float:
    """Gain de MSE hors échantillon contre la prédiction nulle ; 0 sans test ou sans écart."""
    if not test:
        return 0.0
    mse0 = sum(row.diffs[metric] ** 2 for row in test) / len(test)
    if mse0 == 0:
        return 0.0
    mse = 0.0
    for row in test:
        predicted = _effect(fit, row.blue, metric) - _effect(fit, row.red, metric)
        mse += (row.diffs[metric] - predicted) ** 2
    return 1 - (mse / len(test)) / mse0


def _publish(fit: Tuple[Dict[int, Dict[str, float]], Dict[int, int]]) -> Dict[str, Dict[str, list]]:
    """Effets publiés : championId (str) -> métrique -> [effet, n]."""
    _, counts = fit
    return {
        str(champion): {
            metric: [_effect(fit, champion, metric), counts[champion]] for metric in METRICS
        }
        for champion in counts
    }


def compute(crawl_path: Path) -> Dict[str, Any]:
    """Mesure les indices de chaque poste sur les parties lues de `crawl_games`.

    Apprend les effets sur les `game_id` pairs, mesure le gain sur les impairs, puis publie les effets
    appris sur toutes les parties. Une ligne illisible est sautée.

    Returns:
        {"computed_utc", "games": {poste: n}, "gain": {poste: {métrique: gain}},
         "effects": {poste: {championId: {métrique: [effet, n]}}}}.

    Raises:
        FileNotFoundError: si `crawl_path` n'existe pas.
    """
    path = Path(crawl_path)
    if not path.exists():
        raise FileNotFoundError(f"crawl.db absent : {path}")
    records: Dict[str, List[_Row]] = {lane: [] for lane in ROLES}
    conn = sqlite3.connect(f"{path.resolve().as_uri()}?mode=ro", uri=True)
    try:
        for game_id, raw in conn.execute(
            "SELECT game_id, raw FROM crawl_games WHERE length(raw) > 0"
        ):
            try:
                data = unpack(raw)
                rows = lane_rows(data["game"], data["timeline"])
            except (ValueError, KeyError, TypeError, zlib.error):
                continue
            for lane, (blue, red, diffs) in rows.items():
                records[lane].append(_Row(game_id, blue, red, diffs))
    finally:
        conn.close()

    games: Dict[str, int] = {}
    gain: Dict[str, Dict[str, float]] = {}
    effects: Dict[str, Dict[str, Dict[str, list]]] = {}
    for lane in ROLES:
        rows = records[lane]
        train = [row for row in rows if row.game_id % 2 == 0]
        test = [row for row in rows if row.game_id % 2 == 1]
        fitted = _fit(train)
        games[lane] = len(rows)
        gain[lane] = {metric: _gain(fitted, test, metric) for metric in METRICS}
        effects[lane] = _publish(_fit(rows))
    return {
        "computed_utc": datetime.now(timezone.utc).isoformat(),
        "games": games,
        "gain": gain,
        "effects": effects,
    }


def expected(
    indices: Dict[str, Any], role: str, champion: int, opponent: int
) -> List[Dict[str, Any]]:
    """Indices à afficher pour `champion` contre `opponent` au poste `role`.

    Une entrée par métrique dont le gain atteint `LANE_INDEX_MIN_GAIN`, dans l'ordre de `METRICS` :
    {"metric", "label", "value" (effet(moi) − effet(lui)), "n_me", "n_them"}. Liste vide si le poste
    ou l'un des deux champions n'a pas d'effet.
    """
    effects = ((indices.get("effects") or {}).get(role)) or {}
    gains = ((indices.get("gain") or {}).get(role)) or {}
    mine = effects.get(str(champion))
    theirs = effects.get(str(opponent))
    if not mine or not theirs:
        return []
    out: List[Dict[str, Any]] = []
    for metric in METRICS:
        if gains.get(metric, 0.0) < game_plan_config.LANE_INDEX_MIN_GAIN:
            continue
        out.append(
            {
                "metric": metric,
                "label": game_plan_config.LANE_INDEX_LABELS[metric],
                "value": mine[metric][0] - theirs[metric][0],
                "n_me": mine[metric][1],
                "n_them": theirs[metric][1],
            }
        )
    return out


def load_indices(conn: sqlite3.Connection) -> Dict[str, Any]:
    """Indices publiés dans `db_meta`, ou `{}` si la clé est absente, la table manquante ou le JSON
    illisible."""
    try:
        row = conn.execute(
            "SELECT value FROM db_meta WHERE key = ?", (LANE_INDICES_META_KEY,)
        ).fetchone()
    except sqlite3.Error:
        return {}
    if not row:
        return {}
    try:
        data = json.loads(row[0])
    except (TypeError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}
