"""Analyse du coach de gameplay (SPEC-19 phases 2 à 4, migration a4d2e9c7b813).

game_metrics, game_findings, coaching_goals, goal_verdicts, et lectures de
game_records et rank_snapshots. Hors de la façade `Database` (déjà longue) :
les modules de src/coaching/ instancient ce repository sur la base ouverte.
Sans try/except, comme game_records.py : les appelants sont best-effort.

SPEC-57 : le dépôt porte un compte (`account`, puuid). Les lectures de l'historique du joueur ne
rendent que ses parties (`(? IS NULL OR g.puuid = ?)`) ; `account=None` lit tous les comptes. Les
lectures d'une partie nommée et les écritures ne filtrent pas.
"""

import json
from typing import Dict, List, Optional, Sequence, Tuple

from ..config_winprob import winprob_config


class CoachingRepository:
    """Lectures et écritures de l'analyse des parties capturées."""

    def __init__(self, db, account: Optional[str] = None) -> None:
        self.db = db
        self.account = account

    @classmethod
    def played(cls, db, connected: Optional[str] = None) -> "CoachingRepository":
        """Le dépôt du compte joué (SPEC-57 §2) : `connected`, le compte connecté au client, à
        défaut le dernier vu en base (`last_account`)."""
        repo = cls(db)
        repo.account = connected or repo.last_account()
        return repo

    @property
    def _who(self) -> Tuple[Optional[str], Optional[str]]:
        """Les deux paramètres du filtre `(? IS NULL OR g.puuid = ?)`."""
        return (self.account, self.account)

    def _rows(self, sql: str, params: Sequence = ()) -> list:
        cursor = self.db.connection.cursor()
        cursor.execute(sql, tuple(params))
        return cursor.fetchall()

    def _write(self, sql: str, rows: Sequence[Sequence]) -> None:
        self.db.connection.cursor().executemany(sql, rows)
        self.db.connection.commit()

    # ---------- parties à analyser ----------

    def unanalyzed_games(self) -> List[dict]:
        """Parties capturées sans aucune ligne de métriques, de la plus ancienne à la plus récente."""
        rows = self._rows("""
            SELECT game_id, queue_id, game_creation_utc, duration_s, player_participant_id,
                   raw_game, raw_timeline, raw_eog, puuid
            FROM game_records
            WHERE game_id NOT IN (SELECT DISTINCT game_id FROM game_metrics)
            ORDER BY game_creation_utc
            """)
        keys = ("game_id", "queue_id", "created", "duration_s", "player_pid", "game", "timeline")
        return [dict(zip(keys + ("eog", "puuid"), row)) for row in rows]

    def has_stale_analysis(self, grid_version: int) -> bool:
        return bool(
            self._rows(
                "SELECT 1 FROM game_metrics WHERE is_player = 1 AND grid_version != ? LIMIT 1",
                (grid_version,),
            )
        )

    def clear_analysis(self) -> None:
        """Vide les tables recalculables ; les axes et leurs verdicts restent."""
        cursor = self.db.connection.cursor()
        cursor.execute("DELETE FROM game_findings")
        cursor.execute("DELETE FROM game_metrics")
        self.db.connection.commit()

    # ---------- références ----------

    def norm_values(
        self, role: str, metric: str, before_utc: str, window: int, puuid: Optional[str] = None
    ) -> List[float]:
        """Valeurs des autres joueurs du poste, sur les `window` parties précédentes du compte
        `puuid` (SPEC-57 : une partie est comparée aux lobbys de son compte ; None : tous)."""
        rows = self._rows(
            """
            SELECT m.value FROM game_metrics m
            WHERE m.is_player = 0 AND m.role = ? AND m.metric = ?
              AND m.game_id IN (
                  SELECT game_id FROM game_records
                  WHERE game_creation_utc < ? AND (? IS NULL OR puuid = ?)
                  ORDER BY game_creation_utc DESC LIMIT ?)
            """,
            (role, metric, before_utc, puuid, puuid, window),
        )
        return [row[0] for row in rows]

    def predicted_probability(self, game_id: int) -> Optional[float]:
        rows = self._rows(
            "SELECT predicted_probability FROM predictions WHERE game_id = ?", (game_id,)
        )
        return rows[0][0] if rows else None

    # ---------- écritures de l'analyse ----------

    def insert_metrics(self, rows: Sequence[Sequence]) -> None:
        """Lignes (game_id, participant_id, metric, is_player, role, champion_id, value,
        norm_mean, norm_sd, norm_n, z_norm, objective_value, objective_sd,
        objective_source, z_objective, grid_version)."""
        self._write(
            "INSERT OR REPLACE INTO game_metrics VALUES "
            "(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            rows,
        )

    def insert_findings(self, rows: Sequence[Sequence]) -> None:
        """Lignes (game_id, metric, polarity, z, reference, rank)."""
        self._write("INSERT OR REPLACE INTO game_findings VALUES (?, ?, ?, ?, ?, ?)", rows)

    # ---------- historique du joueur ----------

    def player_history(self, role: Optional[str] = None, limit: int = 1000) -> List[dict]:
        """Lignes du joueur, de la plus récente à la plus ancienne partie."""
        keys = (
            "game_id",
            "created",
            "role",
            "champion_id",
            "metric",
            "value",
            "norm_mean",
            "norm_n",
            "z_norm",
            "objective_value",
            "z_objective",
        )
        rows = self._rows(
            """
            SELECT m.game_id, g.game_creation_utc, m.role, m.champion_id, m.metric, m.value,
                   m.norm_mean, m.norm_n, m.z_norm, m.objective_value, m.z_objective
            FROM game_metrics m JOIN game_records g ON g.game_id = m.game_id
            WHERE m.is_player = 1 AND (? IS NULL OR m.role = ?)
              AND m.game_id IN (
                  SELECT DISTINCT m2.game_id FROM game_metrics m2
                  JOIN game_records g2 ON g2.game_id = m2.game_id
                  WHERE m2.is_player = 1 AND (? IS NULL OR m2.role = ?)
                    AND (? IS NULL OR g2.puuid = ?)
                  ORDER BY g2.game_creation_utc DESC LIMIT ?)
            ORDER BY g.game_creation_utc DESC
            """,
            (role, role, role, role) + self._who + (limit,),
        )
        return [dict(zip(keys, row)) for row in rows]

    def player_roles(self) -> Dict[str, int]:
        """Nombre de parties analysées par poste du joueur."""
        rows = self._rows(
            "SELECT m.role, COUNT(DISTINCT m.game_id) FROM game_metrics m "
            "JOIN game_records g ON g.game_id = m.game_id "
            "WHERE m.is_player = 1 AND m.role IS NOT NULL AND (? IS NULL OR g.puuid = ?) "
            "GROUP BY m.role",
            self._who,
        )
        return dict(rows)

    def last_account(self) -> Optional[str]:
        """Le compte de la partie capturée la plus récente, à défaut celui de la dernière photo de
        rang (SPEC-57 : « à défaut le dernier vu »)."""
        rows = self._rows(
            "SELECT puuid FROM game_records WHERE puuid IS NOT NULL "
            "ORDER BY game_creation_utc DESC LIMIT 1"
        )
        return rows[0][0] if rows else self.rank_account()

    def rank_account(self) -> Optional[str]:
        """Le puuid du compte de la photo la plus récente rattachée à un compte (SPEC-52)."""
        rows = self._rows(
            "SELECT puuid FROM rank_snapshots WHERE puuid IS NOT NULL ORDER BY id DESC LIMIT 1"
        )
        return rows[0][0] if rows else None

    def rank_history(self, puuid: Optional[str]) -> List[dict]:
        """Photos de classement complètes (V/D, variation de LP, partie) d'un compte, de la plus
        ancienne à la plus récente ; liste vide sans compte."""
        if puuid is None:
            return []
        keys = (
            "captured",
            "queue",
            "tier",
            "division",
            "lp",
            "wins",
            "losses",
            "lp_delta",
            "game_id",
        )
        rows = self._rows(
            "SELECT captured_utc, queue, tier, division, lp, wins, losses, lp_delta, game_id "
            "FROM rank_snapshots WHERE puuid = ? ORDER BY id",
            (puuid,),
        )
        return [dict(zip(keys, row)) for row in rows]

    def rank_snapshots(self, puuid: Optional[str]) -> List[tuple]:
        """(captured_utc, queue, tier, division, lp) d'un compte, de la plus ancienne à la plus
        récente ; liste vide sans compte."""
        if puuid is None:
            return []
        return self._rows(
            "SELECT captured_utc, queue, tier, division, lp FROM rank_snapshots "
            "WHERE puuid = ? ORDER BY id",
            (puuid,),
        )

    def capture_stats(self) -> Tuple[int, Optional[str]]:
        """(parties capturées, horodatage UTC de la dernière capture)."""
        count, latest = self._rows(
            "SELECT COUNT(*), MAX(captured_utc) FROM game_records WHERE (? IS NULL OR puuid = ?)",
            self._who,
        )[0]
        return count, latest

    def game_findings(self, game_id: int) -> List[dict]:
        """Constats d'une partie avec la valeur du joueur et ses références, négatifs d'abord."""
        keys = (
            "metric",
            "polarity",
            "z",
            "reference",
            "value",
            "norm_mean",
            "norm_n",
            "objective_value",
        )
        rows = self._rows(
            """
            SELECT f.metric, f.polarity, f.z, f.reference, m.value, m.norm_mean, m.norm_n,
                   m.objective_value
            FROM game_findings f
            JOIN game_metrics m ON m.game_id = f.game_id AND m.metric = f.metric AND m.is_player = 1
            WHERE f.game_id = ?
            ORDER BY CASE f.polarity WHEN 'negative' THEN 0 ELSE 1 END, f.rank
            """,
            (game_id,),
        )
        return [dict(zip(keys, row)) for row in rows]

    # ---------- parties capturées (client, SPEC-21 tâches 53 et 75) ----------

    _GAME_KEYS = ("game_id", "queue_id", "created", "duration_s", "pid", "game")

    def recent_games(self, limit: int) -> List[dict]:
        """Parties capturées, de la plus récente à la plus ancienne : le brut de la partie (`game`)
        mais pas sa timeline, dont seule la présence est indiquée (`has_timeline`)."""
        rows = self._rows(
            "SELECT game_id, queue_id, game_creation_utc, duration_s, player_participant_id, "
            "raw_game, raw_timeline IS NOT NULL FROM game_records "
            "WHERE (? IS NULL OR puuid = ?) ORDER BY game_creation_utc DESC LIMIT ?",
            self._who + (limit,),
        )
        return [
            dict(zip(self._GAME_KEYS + ("has_timeline",), row[:6] + (bool(row[6]),)))
            for row in rows
        ]

    def result_games(self, queue_ids: Sequence[int]) -> List[dict]:
        """Parties du compte du dépôt des files `queue_ids` (SPEC-57 §4.6), de la plus ancienne à la
        plus récente. `win` et le champion se lisent dans le brut comme `_last_games` ; une partie au
        brut illisible est ignorée. `gold_diff_15` est None si la métrique manque ; les deux ids de
        la prédiction liée (`game_id`) sont None si elle n'existe pas."""
        wanted = set(queue_ids)
        rows = self._rows(
            """
            SELECT g.game_id, g.queue_id, g.game_creation_utc, g.duration_s,
                   g.player_participant_id, g.raw_game, m.value,
                   p.recommended_champion_id, p.picked_champion_id
            FROM game_records g
            LEFT JOIN game_metrics m
              ON m.game_id = g.game_id AND m.is_player = 1 AND m.metric = ?
            LEFT JOIN predictions p ON p.game_id = g.game_id
            WHERE (? IS NULL OR g.puuid = ?)
            ORDER BY g.game_creation_utc, g.game_id
            """,
            ("gold_diff_15",) + self._who,
        )
        keys = (
            "game_id",
            "created",
            "duration_s",
            "win",
            "gold_diff_15",
            "champion_id",
            "recommended_champion_id",
            "picked_champion_id",
        )
        games = []
        for game_id, queue_id, created, duration_s, pid, raw, gold, recommended, picked in rows:
            if queue_id not in wanted:
                continue
            try:
                game = json.loads(raw)
                me = next(p for p in game["participants"] if p["participantId"] == pid)
                values = (
                    game_id,
                    created,
                    duration_s,
                    bool(me["stats"]["win"]),
                    gold,
                    me["championId"],
                    recommended,
                    picked,
                )
            except (KeyError, TypeError, ValueError, StopIteration):
                continue
            games.append(dict(zip(keys, values)))
        return games

    def game_record(self, game_id: int) -> Optional[dict]:
        """Une partie capturée avec son brut et sa timeline (None si absente), ou None si inconnue."""
        rows = self._rows(
            "SELECT game_id, queue_id, game_creation_utc, duration_s, player_participant_id, "
            "raw_game, raw_timeline FROM game_records WHERE game_id = ?",
            (game_id,),
        )
        return dict(zip(self._GAME_KEYS + ("timeline",), rows[0])) if rows else None

    def captured_game_ids(self) -> set:
        """Les identifiants de toutes les parties capturées (pour relier l'historique du LCU)."""
        return {
            row[0]
            for row in self._rows(
                "SELECT game_id FROM game_records WHERE (? IS NULL OR puuid = ?)", self._who
            )
        }

    def latest_game_id(self) -> Optional[int]:
        rows = self._rows(
            "SELECT game_id FROM game_records WHERE (? IS NULL OR puuid = ?) "
            "ORDER BY game_creation_utc DESC LIMIT 1",
            self._who,
        )
        return rows[0][0] if rows else None

    def game_roles(self, game_id: int) -> Dict[int, str]:
        """Poste de chaque participant de la partie analysée (vide si elle ne l'est pas)."""
        rows = self._rows(
            "SELECT DISTINCT participant_id, role FROM game_metrics "
            "WHERE game_id = ? AND role IS NOT NULL",
            (game_id,),
        )
        return dict(rows)

    def rank_after_game(self, game_id: int) -> Optional[dict]:
        """La photo de classement prise à la fin de la partie (variation de LP comprise), si elle existe."""
        keys = ("queue", "tier", "division", "lp", "lp_delta")
        rows = self._rows(
            "SELECT queue, tier, division, lp, lp_delta FROM rank_snapshots WHERE game_id = ?",
            (game_id,),
        )
        return dict(zip(keys, rows[0])) if rows else None

    def prediction(self, game_id: int) -> Optional[dict]:
        """La prédiction de draft rattachée à la partie : probabilité et version du modèle."""
        rows = self._rows(
            "SELECT predicted_probability, model_version FROM predictions WHERE game_id = ?",
            (game_id,),
        )
        return {"probability": rows[0][0], "model_version": rows[0][1]} if rows else None

    def game_verdicts(self, game_id: int) -> List[dict]:
        """Verdict de chaque axe jugé sur la partie : métrique, poste, cible, valeur et si l'axe est tenu."""
        keys = ("metric", "role", "target", "value", "held", "reference")
        rows = self._rows(
            "SELECT g.metric, g.role, g.target, v.value, v.held, g.reference FROM goal_verdicts v "
            "JOIN coaching_goals g ON g.id = v.goal_id WHERE v.game_id = ? ORDER BY g.id",
            (game_id,),
        )
        return [dict(zip(keys, row[:4] + (bool(row[4]), row[5]))) for row in rows]

    def labelled_versions(self) -> List[tuple]:
        """(version du modèle, prédictions dont l'issue est connue), de la plus fournie à la moins fournie."""
        return self._rows(
            "SELECT model_version, COUNT(*) FROM predictions WHERE outcome IS NOT NULL "
            "AND (? IS NULL OR puuid = ?) "
            "GROUP BY model_version ORDER BY COUNT(*) DESC, model_version",
            self._who,
        )

    # ---------- impact sur la win chance (SPEC-20) ----------

    def games_without_impact(self) -> List[dict]:
        """Parties capturées avec une timeline et sans impact, ou dont l'impact n'a pas la convention
        courante (`WINPROB_IMPACT_CONVENTION`), de la plus ancienne à la plus récente."""
        rows = self._rows(
            """
            SELECT game_id, player_participant_id, raw_game, raw_timeline, raw_eog FROM game_records
            WHERE raw_timeline IS NOT NULL
              AND (game_id NOT IN (SELECT DISTINCT game_id FROM game_impact)
                   OR game_id IN (SELECT DISTINCT game_id FROM game_impact
                                  WHERE model_version NOT LIKE ?))
            ORDER BY game_creation_utc
            """,
            (f"%+c{winprob_config.WINPROB_IMPACT_CONVENTION}",),
        )
        keys = ("game_id", "player_pid", "game", "timeline", "eog")
        return [dict(zip(keys, row)) for row in rows]

    def save_impact(self, game_id: int, model_version: str, rows: Sequence[dict]) -> None:
        """Remplace les impacts de la partie par ceux de `rows` (sortie de `winprob.impact`), rangés
        sous `model_version` suivi de la convention d'attribution courante (`+c3`)."""
        model_version = f"{model_version}+c{winprob_config.WINPROB_IMPACT_CONVENTION}"
        cursor = self.db.connection.cursor()
        cursor.execute("DELETE FROM game_impact WHERE game_id = ?", (game_id,))
        cursor.executemany(
            "INSERT INTO game_impact VALUES (?, ?, ?, ?, ?, ?)",
            [
                (
                    game_id,
                    r["participant_id"],
                    r["event_time_ms"],
                    r["event_type"],
                    r["delta_p"],
                    model_version,
                )
                for r in rows
            ],
        )
        self.db.connection.commit()

    def impact_rows(self, game_id: int, participant_id: Optional[int] = None) -> List[dict]:
        """Impacts d'une partie, dans l'ordre des événements (un participant au choix)."""
        keys = ("participant_id", "event_time_ms", "event_type", "delta_p", "model_version")
        rows = self._rows(
            "SELECT participant_id, event_time_ms, event_type, delta_p, model_version "
            "FROM game_impact WHERE game_id = ? AND (? IS NULL OR participant_id = ?) "
            "ORDER BY event_time_ms, participant_id",
            (game_id, participant_id, participant_id),
        )
        return [dict(zip(keys, row)) for row in rows]

    def player_champion_impacts(self, queue_ids: Sequence[int]) -> List[Tuple[int, float]]:
        """(championId, 100 × Σ ΔP du joueur) par partie capturée des files `queue_ids`, de la plus
        ancienne à la plus récente (SPEC-41 : maîtrise personnelle par champion). Les files sont
        filtrées ici : quelques centaines de parties, et une requête sans liste `IN` à construire.
        """
        rows = self._rows(
            """
            SELECT g.queue_id, m.champion_id, 100 * SUM(i.delta_p)
            FROM game_records g
            JOIN game_impact i
              ON i.game_id = g.game_id AND i.participant_id = g.player_participant_id
            JOIN (SELECT DISTINCT game_id, champion_id FROM game_metrics WHERE is_player = 1) m
              ON m.game_id = g.game_id
            WHERE (? IS NULL OR g.puuid = ?)
            GROUP BY g.game_id, m.champion_id
            ORDER BY g.game_creation_utc
            """,
            self._who,
        )
        wanted = set(queue_ids)
        return [(champion_id, points) for queue, champion_id, points in rows if queue in wanted]

    def player_impact(self, limit: int) -> List[dict]:
        """Impacts du joueur sur ses `limit` dernières parties avec impact, de la plus récente à la plus ancienne."""
        keys = ("game_id", "event_type", "delta_p")
        rows = self._rows(
            """
            SELECT i.game_id, i.event_type, i.delta_p
            FROM game_impact i JOIN game_records g
              ON g.game_id = i.game_id AND i.participant_id = g.player_participant_id
            WHERE i.game_id IN (
                SELECT DISTINCT i2.game_id FROM game_impact i2 JOIN game_records g2
                  ON g2.game_id = i2.game_id
                WHERE (? IS NULL OR g2.puuid = ?)
                ORDER BY g2.game_creation_utc DESC LIMIT ?)
            ORDER BY g.game_creation_utc DESC, i.event_time_ms
            """,
            self._who + (limit,),
        )
        return [dict(zip(keys, row)) for row in rows]

    # ---------- axes de travail ----------

    def goals(self, status: Optional[str] = "active") -> List[dict]:
        keys = (
            "id",
            "metric",
            "role",
            "target",
            "origin",
            "status",
            "started",
            "acquired",
            "reference",
        )
        rows = self._rows(
            "SELECT id, metric, role, target, origin, status, started_utc, acquired_utc, "
            "reference FROM coaching_goals WHERE (? IS NULL OR status = ?) ORDER BY id",
            (status, status),
        )
        return [dict(zip(keys, row)) for row in rows]

    def insert_goal(
        self, metric: str, role: str, target: float, origin: str, reference: str = "norm"
    ) -> None:
        self._write(
            "INSERT INTO coaching_goals (metric, role, target, origin, status, started_utc, "
            "reference) VALUES (?, ?, ?, ?, 'active', datetime('now'), ?)",
            [(metric, role, target, origin, reference)],
        )

    def set_goal_status(self, goal_id: int, status: str) -> None:
        self._write(
            "UPDATE coaching_goals SET status = ?, "
            "acquired_utc = CASE WHEN ? = 'acquired' THEN datetime('now') END WHERE id = ?",
            [(status, status, goal_id)],
        )

    def insert_verdict(self, goal_id: int, game_id: int, value: float, held: bool) -> None:
        self._write(
            "INSERT OR IGNORE INTO goal_verdicts VALUES (?, ?, ?, ?)",
            [(goal_id, game_id, value, int(held))],
        )

    def verdicts(self, goal_id: int, limit: int) -> List[bool]:
        """Verdicts de l'axe, du plus récent au plus ancien."""
        rows = self._rows(
            """
            SELECT v.held FROM goal_verdicts v JOIN game_records g ON g.game_id = v.game_id
            WHERE v.goal_id = ? AND (? IS NULL OR g.puuid = ?)
            ORDER BY g.game_creation_utc DESC LIMIT ?
            """,
            (goal_id,) + self._who + (limit,),
        )
        return [bool(row[0]) for row in rows]
