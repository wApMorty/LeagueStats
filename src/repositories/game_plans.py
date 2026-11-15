"""Plans de jeu par champion et par matchup (SPEC-58 §4.2), table `game_plans` (migration c4e9a1f7b2d3).

Une fiche champion porte `opponent = 0` ; une fiche matchup porte l'id de l'adversaire. Résoudre un
matchup complète la fiche matchup par la fiche champion, rubrique par rubrique.
"""

import sqlite3
from dataclasses import dataclass, field, replace
from datetime import datetime, timezone
from typing import Dict, FrozenSet, List, Optional, Sequence, Tuple

from ..config_constants import scraping_config

PRIOS: Tuple[str, ...] = ("moi", "lui", "egal")
PRIO_LABELS: Dict[str, str] = {"moi": "Moi", "lui": "Lui", "egal": "Égal"}
WAVE_PLANS: Tuple[str, ...] = ("crash_2", "crash_3", "crash_5", "slow_push", "freeze", "let_push")
WAVE_LABELS: Dict[str, str] = {
    "crash_2": "Crash vague 2",
    "crash_3": "Crash vague 3",
    "crash_5": "Crash vague 5",
    "slow_push": "Slow push",
    "freeze": "Freeze",
    "let_push": "Laisser pousser",
}
# Rubriques d'une fiche, dans l'ordre des colonnes. `identity` et `power_spikes` sont propres au champion.
CHAMPION_ONLY: Tuple[str, ...] = ("identity", "power_spikes")
FIELDS: Tuple[str, ...] = CHAMPION_ONLY + (
    "prio_1",
    "prio_2",
    "prio_3",
    "prio_note",
    "wave_plan",
    "wave_note",
    "threats",
    "mid_game",
    "source",
)


@dataclass
class GamePlan:
    """Une fiche ; `inherited` dit quelles rubriques viennent de la fiche champion (résolution seule)."""

    champion: int
    role: str
    opponent: int = 0
    identity: Optional[str] = None
    power_spikes: Optional[str] = None
    prio_1: Optional[str] = None
    prio_2: Optional[str] = None
    prio_3: Optional[str] = None
    prio_note: Optional[str] = None
    wave_plan: Optional[str] = None
    wave_note: Optional[str] = None
    threats: Optional[str] = None
    mid_game: Optional[str] = None
    source: Optional[str] = None
    inherited: FrozenSet[str] = field(default_factory=frozenset)


_COLUMNS = ("champion", "role", "opponent") + FIELDS
# SQL écrit en clair (jamais de f-string, .claude/rules/db.md) ; colonnes dans l'ordre de `_COLUMNS`.
_SELECT = (
    "SELECT champion, role, opponent, identity, power_spikes, prio_1, prio_2, prio_3, prio_note, "
    "wave_plan, wave_note, threats, mid_game, source FROM game_plans"
)
_UPSERT = (
    "INSERT INTO game_plans (champion, role, opponent, identity, power_spikes, prio_1, prio_2, "
    "prio_3, prio_note, wave_plan, wave_note, threats, mid_game, source, updated_utc) "
    "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) "
    "ON CONFLICT(champion, role, opponent) DO UPDATE SET identity = excluded.identity, "
    "power_spikes = excluded.power_spikes, prio_1 = excluded.prio_1, prio_2 = excluded.prio_2, "
    "prio_3 = excluded.prio_3, prio_note = excluded.prio_note, wave_plan = excluded.wave_plan, "
    "wave_note = excluded.wave_note, threats = excluded.threats, mid_game = excluded.mid_game, "
    "source = excluded.source, updated_utc = excluded.updated_utc"
)


def _row_to_plan(row: Sequence) -> GamePlan:
    return GamePlan(**dict(zip(_COLUMNS, row)))


def _clean(plan: GamePlan) -> GamePlan:
    """Chaînes vides -> None, valeurs contrôlées ; `ValueError` sur un poste, une prio ou une vague inconnus."""
    values = {}
    for name in FIELDS:
        value = getattr(plan, name)
        if isinstance(value, str):
            value = value.strip() or None
        values[name] = value
    if plan.role not in scraping_config.LANES:
        raise ValueError(f"Poste inconnu : {plan.role!r}")
    for name in ("prio_1", "prio_2", "prio_3"):
        if values[name] is not None and values[name] not in PRIOS:
            raise ValueError(f"Prio inconnue : {values[name]!r}")
    if values["wave_plan"] is not None and values["wave_plan"] not in WAVE_PLANS:
        raise ValueError(f"Plan de vagues inconnu : {values['wave_plan']!r}")
    return replace(plan, opponent=int(plan.opponent or 0), inherited=frozenset(), **values)


def get_plan(
    conn: sqlite3.Connection, champion: int, role: str, opponent: int = 0
) -> Optional[GamePlan]:
    """La fiche (champion, poste, adversaire), None si elle n'existe pas."""
    row = conn.execute(
        _SELECT + " WHERE champion = ? AND role = ? AND opponent = ?",
        (champion, role, opponent),
    ).fetchone()
    return _row_to_plan(row) if row else None


def save_plan(conn: sqlite3.Connection, plan: GamePlan) -> None:
    """Crée ou remplace la fiche de même (champion, poste, adversaire) et valide la transaction.

    Raises:
        ValueError: poste, prio ou plan de vagues hors des valeurs admises.
    """
    plan = _clean(plan)
    now = datetime.now(timezone.utc).isoformat(timespec="seconds")
    conn.execute(_UPSERT, tuple(getattr(plan, name) for name in _COLUMNS) + (now,))
    conn.commit()


def delete_plan(conn: sqlite3.Connection, champion: int, role: str, opponent: int) -> None:
    """Supprime la fiche (champion, poste, adversaire) ; rien si elle n'existe pas."""
    conn.execute(
        "DELETE FROM game_plans WHERE champion = ? AND role = ? AND opponent = ?",
        (champion, role, opponent),
    )
    conn.commit()


def list_plans(conn: sqlite3.Connection, role: str, champions: Sequence[int]) -> List[GamePlan]:
    """Toutes les fiches (champion et matchups) des `champions` à ce poste, par champion puis adversaire."""
    wanted = set(champions)
    rows = conn.execute(_SELECT + " WHERE role = ? ORDER BY champion, opponent", (role,)).fetchall()
    return [plan for plan in map(_row_to_plan, rows) if plan.champion in wanted]


def resolve(
    conn: sqlite3.Connection, champion: int, role: str, opponent: Optional[int]
) -> Optional[GamePlan]:
    """La fiche à montrer : la fiche matchup complétée rubrique par rubrique par la fiche champion
    (`inherited` nomme les rubriques complétées), la fiche champion seule sans adversaire ou sans fiche
    matchup, None si aucune des deux n'existe. `identity` et `power_spikes` viennent toujours de la fiche
    champion."""
    base = get_plan(conn, champion, role)
    matchup = get_plan(conn, champion, role, opponent) if opponent else None
    if matchup is None:
        return base
    if base is None:
        return matchup
    values, inherited = {}, set()
    for name in FIELDS:
        own = None if name in CHAMPION_ONLY else getattr(matchup, name)
        if own is None and getattr(base, name) is not None:
            values[name] = getattr(base, name)
            inherited.add(name)
        else:
            values[name] = own
    return replace(matchup, inherited=frozenset(inherited), **values)


def champion_id(conn: sqlite3.Connection, name: Optional[str]) -> Optional[int]:
    """L'id d'un champion à partir de son nom ou de sa clé (`Chogath`, `monkeyking`), None si inconnu."""
    if not name:
        return None
    row = conn.execute(
        "SELECT id FROM champions WHERE name = ? COLLATE NOCASE OR key = ? COLLATE NOCASE LIMIT 1",
        (name, name),
    ).fetchone()
    return int(row[0]) if row else None
