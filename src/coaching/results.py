"""Calculs de l'écran Résultats (SPEC-57 §4.6, tâche 288).

Module pur, sans accès base : les entrées sont les dictionnaires de
`CoachingRepository.result_games`, de la plus ancienne partie à la plus récente. Chaque partie
porte `game_id`, `created` (horodatage UTC), `duration_s`, `win`, `gold_diff_15`, `champion_id`,
`recommended_champion_id` et `picked_champion_id`. Toutes les bornes viennent de `coaching_config`.
"""

from datetime import datetime, timedelta, timezone
from typing import Dict, List, Sequence, Tuple

from ..config_coaching import coaching_config

Row = Tuple[str, int, int]  # (libellé, parties, victoires)


def _start(game: dict) -> datetime:
    """Début de la partie, en UTC."""
    return datetime.fromisoformat(game["created"][:19]).replace(tzinfo=timezone.utc)


def _end(game: dict) -> datetime:
    """Fin de la partie : début plus durée (0 si la durée est inconnue)."""
    return _start(game) + timedelta(seconds=game["duration_s"] or 0)


def _row(label: str, games: Sequence[dict]) -> Row:
    """Libellé, nombre de parties et de victoires d'un groupe."""
    return (label, len(games), sum(1 for g in games if g["win"]))


def sessions(games: Sequence[dict], gap_min: int) -> List[List[dict]]:
    """Découpe les parties en sessions : une pause de plus de `gap_min` minutes entre la fin d'une
    partie et le début de la suivante ouvre une nouvelle session."""
    result: List[List[dict]] = []
    gap = timedelta(minutes=gap_min)
    for game in games:
        if result and _start(game) - _end(result[-1][-1]) <= gap:
            result[-1].append(game)
        else:
            result.append([game])
    return result


def current_session(games: Sequence[dict], now: datetime, gap_min: int) -> Dict[str, int]:
    """Parties, victoires et défaites de la session en cours. Tout à zéro si la dernière partie
    s'est terminée il y a plus de `gap_min` minutes avant `now` (UTC, conscient du fuseau)."""
    if not games or now - _end(games[-1]) > timedelta(minutes=gap_min):
        return {"games": 0, "wins": 0, "losses": 0}
    session = sessions(games, gap_min)[-1]
    wins = sum(1 for g in session if g["win"])
    return {"games": len(session), "wins": wins, "losses": len(session) - wins}


def by_gold(games: Sequence[dict]) -> List[Row]:
    """Avance, équilibre et retard à 15 min, aux bornes `RESULTS_GOLD_BAND` (bornes incluses dans
    l'équilibre). Une partie sans `gold_diff_15` n'entre dans aucune ligne."""
    band = coaching_config.RESULTS_GOLD_BAND
    known = [g for g in games if g["gold_diff_15"] is not None]
    return [
        _row(f"Avance > {band}", [g for g in known if g["gold_diff_15"] > band]),
        _row(
            f"Entre −{band} et +{band}",
            [g for g in known if -band <= g["gold_diff_15"] <= band],
        ),
        _row(f"Retard > {band}", [g for g in known if g["gold_diff_15"] < -band]),
    ]


def by_duration(games: Sequence[dict]) -> List[Row]:
    """Parties courtes, moyennes et longues, aux bornes `RESULTS_DURATION_BOUNDS_MIN` (borne basse
    incluse, borne haute exclue). Une partie sans durée n'entre dans aucune ligne."""
    low, high = (m * 60 for m in coaching_config.RESULTS_DURATION_BOUNDS_MIN)
    timed = [g for g in games if g["duration_s"] is not None]
    return [
        _row(f"Moins de {low // 60} min", [g for g in timed if g["duration_s"] < low]),
        _row(
            f"{low // 60} à {high // 60} min",
            [g for g in timed if low <= g["duration_s"] < high],
        ),
        _row(f"{high // 60} min et plus", [g for g in timed if g["duration_s"] >= high]),
    ]


def by_session_rank(games: Sequence[dict]) -> List[Row]:
    """Parties selon leur rang dans leur session (sessions de `RESULTS_SESSION_GAP_MIN`) : 1 à
    `RESULTS_SESSION_RANKS[0]` - 1, à partir de `RESULTS_SESSION_RANKS[0]`, puis à partir de
    `RESULTS_SESSION_RANKS[1]` (ligne « dont », sous-ensemble de la précédente)."""
    first, late = coaching_config.RESULTS_SESSION_RANKS
    ranked = [
        (rank, game)
        for session in sessions(games, coaching_config.RESULTS_SESSION_GAP_MIN)
        for rank, game in enumerate(session, start=1)
    ]
    return [
        _row(f"Parties 1 à {first - 1}", [g for r, g in ranked if r < first]),
        _row(f"Parties {first} et suivantes", [g for r, g in ranked if r >= first]),
        _row(f"dont {late} et suivantes", [g for r, g in ranked if r >= late]),
    ]


def adherence(games: Sequence[dict]) -> Tuple[Tuple[int, int], Tuple[int, int]]:
    """((suivies, victoires), (non suivies, victoires)). Le conseil est suivi si mon pick est le
    n° 1 recommandé ; les parties sans l'un des deux ids sont ignorées."""
    paired = [
        g
        for g in games
        if g["recommended_champion_id"] is not None and g["picked_champion_id"] is not None
    ]
    followed = [g for g in paired if g["picked_champion_id"] == g["recommended_champion_id"]]
    others = [g for g in paired if g["picked_champion_id"] != g["recommended_champion_id"]]
    return (
        (len(followed), sum(1 for g in followed if g["win"])),
        (len(others), sum(1 for g in others if g["win"])),
    )
