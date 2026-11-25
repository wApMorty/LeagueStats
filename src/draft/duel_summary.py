"""Duel OneTricks de la page déjà en cache (SPEC-59 §4.1) : lecture pure, aucune requête.

``matchupSummary`` de la page du duel, réduit par ``loadout._trim`` à ``selected`` (le duel contre
l'adversaire de ``?matchup=``) et à ses courbes minute par minute (``frame``). Les courbes donnent
des sommes et sommes des carrés par minute : moyenne ``F[m] / tF[m]``, variance
``F2[m] / tF[m] − moyenne²``.
"""

import math
from dataclasses import dataclass
from typing import Optional, Tuple

from ..config_constants import game_plan_config

# Métrique affichée -> (somme, somme des carrés) dans les courbes OneTricks.
_CURVES = (("gold", "gF", "gF2"), ("cs", "cF", "cF2"), ("xp", "eF", "eF2"))


@dataclass(frozen=True)
class DuelSummary:
    """Ce que les one-tricks de mon champion font contre mon vis-à-vis."""

    opponent: str  # id OneTricks de l'adversaire (« Darius »)
    games: int
    win_rate: float
    gold_diff_15: float
    fight_win_rate: Optional[float]  # combats en solo gagnés, None si absent
    # (minute, métrique "gold" | "cs" | "xp", moyenne, demi-intervalle à 95 %, parties à la minute)
    gaps: Tuple[Tuple[int, str, float, float, int], ...]
    solo_kills: int  # avant DUEL_SOLO_KILL_MINUTES
    solo_deaths: int
    by_duration: Tuple[Tuple[str, int, int], ...]  # (libellé, victoires, parties)


def _gaps(frame: dict) -> Tuple[Tuple[int, str, float, float, int], ...]:
    gaps = []
    for minute in game_plan_config.DUEL_GAP_MINUTES:
        n = int(frame["tF"][minute])
        if n <= 0:
            continue
        for metric, total, squares in _CURVES:
            mean = frame[total][minute] / n
            variance = max(frame[squares][minute] / n - mean**2, 0.0)
            gaps.append(
                (minute, metric, mean, game_plan_config.DUEL_Z * math.sqrt(variance / n), n)
            )
    return tuple(gaps)


def _by_duration(frame: dict) -> Tuple[Tuple[str, int, int], ...]:
    """Victoires et parties par tranche ; les tranches sans libellé s'ajoutent à la dernière."""
    labels = game_plan_config.DUEL_DURATION_LABELS
    wins, games = [0] * len(labels), [0] * len(labels)
    for index, (won, lost) in enumerate(zip(frame["wF"], frame["lF"], strict=True)):
        slot = min(index, len(labels) - 1)
        wins[slot] += int(won)
        games[slot] += int(won) + int(lost)
    return tuple(zip(labels, wins, games))


def read(page: Optional[dict]) -> Optional[DuelSummary]:
    """Résumé du duel d'une page réduite par ``_trim``.

    None si la page est None, sans ``matchupSummary``, marquée ``lowSample`` par OneTricks, ou si sa
    structure diffère. Ne lève jamais.
    """
    try:
        summary = page["matchupSummary"]
        selected, frame = summary["selected"], summary["frame"]
        if selected.get("lowSample"):
            return None
        kill_minutes = game_plan_config.DUEL_SOLO_KILL_MINUTES
        fight = selected.get("fightWR")
        return DuelSummary(
            opponent=str(selected["id"]),
            games=int(selected["games"]),
            win_rate=float(selected["wr"]),
            gold_diff_15=float(selected["gd15"]),
            fight_win_rate=float(fight) if fight is not None else None,
            gaps=_gaps(frame),
            solo_kills=int(sum(frame["skF"][:kill_minutes])),
            solo_deaths=int(sum(frame["sdF"][:kill_minutes])),
            by_duration=_by_duration(frame),
        )
    except (KeyError, TypeError, ValueError, IndexError, AttributeError, ZeroDivisionError):
        return None
