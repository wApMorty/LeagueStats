"""add the game_plans table (plans de jeu par champion et par matchup)

Revision ID: c4e9a1f7b2d3
Revises: f3a8c2d61e57
Create Date: 2026-11-15

SPEC-58 tâche 291 — une fiche par (champion, poste) avec `opponent = 0`, une fiche par (champion,
adversaire, poste) sinon. Identifiants : `champions.id`, qui vaut le `championId` de Riot. Pas de clé
étrangère : `opponent = 0` ne référence aucun champion. Autonome : n'importe rien de `src/`.
"""

from typing import Sequence, Union

from alembic import op

# revision identifiers, used by Alembic.
revision: str = "c4e9a1f7b2d3"
down_revision: Union[str, Sequence[str], None] = "f3a8c2d61e57"
branch_labels: Union[str, Sequence[str], None] = None
depends_on: Union[str, Sequence[str], None] = None

# DDL écrit en clair (pas de f-string dans le SQL, .claude/rules/db.md). Réutilisé par les tests
# (`tests/support_game_plans.py`) : une seule source du schéma.
CREATE_GAME_PLANS = """
CREATE TABLE game_plans (
    id INTEGER PRIMARY KEY,
    champion INTEGER NOT NULL,
    role TEXT NOT NULL,
    opponent INTEGER NOT NULL DEFAULT 0,
    identity TEXT,
    power_spikes TEXT,
    prio_1 TEXT CHECK (prio_1 IN ('moi', 'lui', 'egal')),
    prio_2 TEXT CHECK (prio_2 IN ('moi', 'lui', 'egal')),
    prio_3 TEXT CHECK (prio_3 IN ('moi', 'lui', 'egal')),
    prio_note TEXT,
    wave_plan TEXT CHECK (wave_plan IN
        ('crash_2', 'crash_3', 'crash_5', 'slow_push', 'freeze', 'let_push')),
    wave_note TEXT,
    threats TEXT,
    mid_game TEXT,
    source TEXT,
    updated_utc TEXT NOT NULL,
    UNIQUE (champion, role, opponent)
)
"""


def upgrade() -> None:
    """Create game_plans."""
    op.execute(CREATE_GAME_PLANS)


def downgrade() -> None:
    """Drop game_plans."""
    op.execute("DROP TABLE game_plans")
