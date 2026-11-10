"""add the account to game_records and predictions, and the adherence columns

Revision ID: f3a8c2d61e57
Revises: b52d1e7c9a40
Create Date: 2026-11-10

SPEC-57 tâche 283 — chaque partie et chaque prédiction portent leur compte ; chaque prédiction
pourra porter le conseil n° 1, mon pick et l'écart en points (journal d'adhérence, tâche 287).
L'historique est rattaché : partie → compte du joueur dans son brut ; prédiction liée → compte de sa
partie ; prédiction restante (orpheline) → compte principal, le plus fréquent des parties. Les colonnes
d'adhérence restent NULL (aucun historique). Autonome : n'importe rien de `src/`.
"""

import json
from typing import Dict, Sequence, Union

from alembic import op

# revision identifiers, used by Alembic.
revision: str = "f3a8c2d61e57"
down_revision: Union[str, Sequence[str], None] = "b52d1e7c9a40"
branch_labels: Union[str, Sequence[str], None] = None
depends_on: Union[str, Sequence[str], None] = None

# DDL écrit en clair (pas de f-string dans le SQL, .claude/rules/db.md).
ADD_PREDICTION_COLUMNS = (
    "ALTER TABLE predictions ADD COLUMN puuid TEXT",
    "ALTER TABLE predictions ADD COLUMN recommended_champion_id INTEGER",
    "ALTER TABLE predictions ADD COLUMN picked_champion_id INTEGER",
    "ALTER TABLE predictions ADD COLUMN adherence_gap_pts REAL",
)
DROP_PREDICTION_COLUMNS = (
    "ALTER TABLE predictions DROP COLUMN adherence_gap_pts",
    "ALTER TABLE predictions DROP COLUMN picked_champion_id",
    "ALTER TABLE predictions DROP COLUMN recommended_champion_id",
    "ALTER TABLE predictions DROP COLUMN puuid",
)


def _game_accounts(conn) -> Dict[int, str]:
    """game_id -> puuid du joueur, lu dans le brut de chaque partie capturée (copie de b52d1e7c9a40)."""
    accounts = {}
    rows = conn.exec_driver_sql(
        "SELECT game_id, player_participant_id, raw_game FROM game_records"
    ).fetchall()
    for game_id, participant_id, raw in rows:
        try:
            identities = json.loads(raw).get("participantIdentities") or []
        except (TypeError, ValueError, AttributeError):
            continue
        for identity in identities:
            puuid = (identity.get("player") or {}).get("puuid")
            if identity.get("participantId") == participant_id and puuid:
                accounts[game_id] = puuid
    return accounts


def upgrade() -> None:
    """Add the columns and indexes, attribute existing games and predictions."""
    op.execute("ALTER TABLE game_records ADD COLUMN puuid TEXT")
    op.execute("CREATE INDEX idx_game_records_puuid ON game_records(puuid, game_creation_utc)")
    for statement in ADD_PREDICTION_COLUMNS:
        op.execute(statement)
    op.execute("CREATE INDEX idx_predictions_puuid ON predictions(puuid)")

    conn = op.get_bind()
    accounts = _game_accounts(conn)
    if accounts:
        conn.exec_driver_sql(
            "UPDATE game_records SET puuid = ? WHERE game_id = ?",
            [(puuid, game_id) for game_id, puuid in accounts.items()],
        )
    games = conn.exec_driver_sql("SELECT COUNT(*) FROM game_records").scalar()
    conn.exec_driver_sql("""
        UPDATE predictions SET puuid = (
            SELECT g.puuid FROM game_records g WHERE g.game_id = predictions.game_id)
        WHERE game_id IS NOT NULL
        """)
    by_game = conn.exec_driver_sql(
        "SELECT COUNT(*) FROM predictions WHERE puuid IS NOT NULL"
    ).scalar()
    main = conn.exec_driver_sql(
        "SELECT puuid FROM game_records WHERE puuid IS NOT NULL "
        "GROUP BY puuid ORDER BY COUNT(*) DESC LIMIT 1"
    ).scalar()
    to_main = 0
    if main is not None:
        to_main = conn.exec_driver_sql(
            "SELECT COUNT(*) FROM predictions WHERE puuid IS NULL"
        ).scalar()
        conn.exec_driver_sql("UPDATE predictions SET puuid = ? WHERE puuid IS NULL", (main,))
    print(
        f"[DATA] game_records : {len(accounts)} rattachées, {games - len(accounts)} sans compte ; "
        f"predictions : {by_game} par partie, {to_main} au principal"
    )


def downgrade() -> None:
    """Drop the indexes then the columns.

    `ALTER TABLE … DROP COLUMN` (SQLite 3.35+, comme b52d1e7c9a40) plutôt que `batch_alter_table`,
    qui recréerait `predictions` et risquerait l'index unique partiel `idx_predictions_game_id`.
    """
    op.execute("DROP INDEX idx_predictions_puuid")
    for statement in DROP_PREDICTION_COLUMNS:
        op.execute(statement)
    op.execute("DROP INDEX idx_game_records_puuid")
    op.execute("ALTER TABLE game_records DROP COLUMN puuid")
