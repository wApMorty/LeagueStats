"""Background stdin command listener (manual role corrections + outcome logging).

Extracted from src/draft_monitor.py (SPEC-07 E10, lot 10) : déplacement
verbatim, aucun changement de comportement.

Back-reference to the monitor: the listener thread's loop condition
(``while self.m.is_monitoring``) must observe the monitor's live flag, not a
copy captured at construction time — otherwise the thread would never start
if ``is_monitoring`` was still False when this component was built (R6).
``_command_queue``/``_command_listener_thread`` stay attributes on the
monitor itself (tests read/write them directly on the instance).
"""

import queue
import threading
from typing import Optional

from ..analysis.strategy import all_strategies, find_strategy
from ..coaching.goals import set_goal
from ..coaching.report import review
from ..config_constants import scraping_config
from ..repositories.coaching import CoachingRepository
from ..user_prefs import load_strategies
from . import calibration_notice
from .state import DraftState


class CommandListener:
    """Drain manual `r <champion> <lane>` and `outcome win|loss` commands."""

    def __init__(self, monitor) -> None:
        self.m = monitor

    def start(self) -> None:
        """Background stdin reader for role corrections (SPEC-04 B5).

        A daemon thread blocking on input() so the poll loop never blocks on
        the terminal; apply_pending() drains the queue from the main thread
        every tick, keeping LCU/db access single-threaded.
        """
        if self.m._command_listener_thread is not None or not self.m.console_input:
            return

        def _listen() -> None:
            while self.m.is_monitoring:
                try:
                    line = input()
                except (EOFError, RuntimeError):
                    return
                if line.strip():
                    self.m._command_queue.put(line)

        self.m._command_listener_thread = threading.Thread(target=_listen, daemon=True)
        self.m._command_listener_thread.start()

    def apply_pending(self, state: DraftState) -> bool:
        """Drain queued commands: role corrections (SPEC-04 B5) and manual
        outcome logging (SPEC-05 B7 §9).

        Returns True if at least one command was applied, so the caller can
        force a redisplay even when the draft itself hasn't changed.
        """
        applied = False
        while True:
            try:
                line = self.m._command_queue.get_nowait()
            except queue.Empty:
                break
            stripped = line.strip()
            if getattr(self.m, "_pending_calibration", None) and stripped.lower() in ("o", "n"):
                self.handle_calibration_answer(stripped.lower() == "o")
                continue
            if stripped.lower() in ("loadout manual", "loadout auto"):
                self.m.loadout.set_manual(stripped.lower().endswith("manual"))  # SPEC-21
                continue
            if stripped.lower().startswith("outcome"):
                # Never affects the draft display, so it doesn't set `applied`.
                self.handle_outcome_command(stripped)
                continue
            if stripped.lower().startswith("pool "):
                applied = self.handle_pool_command(stripped[5:].strip(), state) or applied
                continue
            if stripped.lower().startswith("strategy "):
                applied = self.handle_strategy_command(stripped[9:].strip()) or applied
                continue
            if stripped.lower().split()[:1] in (["bilan"], ["axe"]):
                self.handle_coaching_command(stripped)  # SPEC-19, hors draft
                continue
            if self.handle_correction_command(line, state):
                applied = True
        return applied

    def handle_pool_command(self, name: str, state: Optional[DraftState] = None) -> bool:
        """Recharge le pool `name` et chauffe son cache (`pool <nom>`, déposé par l'écran Pool).

        En draft, la lane jouée reste le poste assigné de `state` (SPEC-44) ; sans poste, c'est la
        lane du rôle du pool. Best-effort : un pool disparu ou une erreur laisse le pool courant.
        """
        try:
            from ..pool_manager import PoolManager, pool_role_to_lane

            pool = PoolManager().get_pool(name)
            if pool is None:
                print(f"[ALERTE] Pool '{name}' introuvable, pool courant conservé")
                return False
            self.m.current_pool = list(pool.champions)
            self.m.pool_name = pool.name
            self.m.pool_declared_lane = pool_role_to_lane(pool.role)
            position = state.ally_positions.get(state.local_player_cell_id) if state else None
            self.m.pool_lane = position or self.m.pool_declared_lane
            self.m.assistant.warm_cache(self.m.current_pool)
            print(f"[OK] Pool rechargé : {pool.name} ({pool.size()} champions)")
            return True
        except Exception as e:  # pylint: disable=broad-exception-caught
            print(f"[ALERTE] Rechargement du pool '{name}' impossible : {e}")
            return False

    def handle_strategy_command(self, name: str) -> bool:
        """Applique la stratégie `name` (`strategy <nom>`, déposé par le client, SPEC-46) ; True si elle
        l'est, pour que le classement soit recalculé. Best-effort : un nom inconnu ou une erreur laisse
        la stratégie courante."""
        try:
            _, custom = load_strategies()
            known = all_strategies(custom)
            if name.casefold() not in {strategy.name.casefold() for strategy in known}:
                print(f"[ALERTE] Stratégie '{name}' introuvable, stratégie courante conservée")
                return False
            self.m.strategy_names = [strategy.name for strategy in known]
            self.m.set_strategy(find_strategy(name, custom))
            print(f"[OK] Stratégie active : {self.m.strategy.name}")
            return True
        except Exception as e:  # pylint: disable=broad-exception-caught
            print(f"[ALERTE] Changement de stratégie impossible : {e}")
            return False

    def handle_correction_command(self, line: str, state: DraftState) -> bool:
        """Parse and apply one 'r <champion> <lane>' correction command."""
        parts = line.strip().split()
        if len(parts) != 3 or parts[0].lower() != "r":
            print(f"[ROLE] Commande non reconnue : '{line}'. Format attendu : r <champion> <lane>")
            return False

        _, champion_input, lane_input = parts
        lane = lane_input.lower()
        if lane not in scraping_config.LANES:
            print(
                f"[ROLE] Lane inconnue : '{lane_input}'. "
                f"Valeurs valides : {', '.join(scraping_config.LANES)}"
            )
            return False

        name_to_id = {
            name.lower(): champ_id for champ_id, name in self.m.champion_id_to_name.items()
        }
        champion_id = name_to_id.get(champion_input.lower())
        if champion_id is None:
            print(f"[ROLE] Champion inconnu : '{champion_input}'")
            return False

        if champion_id not in state.ally_picks and champion_id not in state.enemy_picks:
            print(f"[ROLE] {champion_input} n'est pas dans le draft en cours")
            return False

        self.m.forced_roles[champion_id] = lane
        state.inferred_roles[champion_id] = lane
        state.role_confidence[champion_id] = 1.0
        state.role_source[champion_id] = "user"
        print(f"[ROLE] {self.m._get_display_name(champion_id)} forcé sur {lane}")
        return True

    def handle_outcome_command(self, line: str) -> None:
        """Parse and apply one 'outcome win'/'outcome loss' command (SPEC-05
        B7 §9): journalise le résultat réel de la partie sur la dernière
        prédiction en attente, pour la calibration (scripts/calibrate_model.py).

        Manual command by design (not a gameflow/EndOfGame hook, per SPEC-05:
        untestable against a real LCU client without speculating on its
        behavior). Best-effort: never raises, never blocks the draft loop.
        """
        parts = line.split()
        if len(parts) != 2 or parts[1].lower() not in ("win", "loss"):
            print(f"[OUTCOME] Commande non reconnue : '{line}'. Format attendu : outcome win|loss")
            return

        if self.m._last_prediction_id is None:
            print("[OUTCOME] Aucune prédiction à mettre à jour pour cette partie")
            return

        outcome = 1 if parts[1].lower() == "win" else 0
        try:
            updated = self.m.assistant.db.update_prediction_outcome(
                self.m._last_prediction_id, outcome
            )
            if updated:
                print(
                    f"[OUTCOME] Prédiction #{self.m._last_prediction_id} enregistrée comme {parts[1].lower()}"
                )
            else:
                print(
                    f"[OUTCOME] Aucune prédiction trouvée pour l'id #{self.m._last_prediction_id}"
                )
        except Exception as e:
            print(f"[WARNING] Échec de la mise à jour du résultat de la prédiction: {e}")

        # One outcome update per game, whether it succeeded or not.
        self.m._last_prediction_id = None

    def handle_calibration_answer(self, accepted: bool) -> None:
        """Réponse `o`/`n` à la proposition de calibration (voir
        calibration_notice.build_proposal) : `o` écrit calibration.json et
        change MODEL_VERSION, `n` la jette (elle sera reproposée au prochain
        diagnostic si elle tient toujours)."""
        proposal, self.m._pending_calibration = self.m._pending_calibration, None
        if not accepted:
            print("[CALIBRATE] Réglage refusé, rien n'est modifié")
        elif calibration_notice.apply_proposal(proposal):
            print(
                f"[CALIBRATE] Réglage appliqué (calibration.json) : K_MATCHUP "
                f"{proposal.k_matchup:.2f}, K_SYNERGY {proposal.k_synergy:.2f}, "
                f"K_INTRINSIC {proposal.k_intrinsic:.2f}, "
                f"MODEL_VERSION {proposal.model_version!r}"
            )
        else:
            print("[CALIBRATE] Écriture de calibration.json impossible, rien n'est modifié")

    def handle_coaching_command(self, line: str) -> None:
        """'bilan' ou 'axe <métrique>' (coach de gameplay, SPEC-19 §7.3-7.4).

        L'axe porte sur le poste le plus joué. Best-effort : ne lève jamais.
        """
        parts = line.split()
        try:
            db = self.m.assistant.db
            if parts[0].lower() == "bilan":
                print("\n".join(review(db)))
                return
            if len(parts) != 2:
                print("[AXE] Format attendu : axe <métrique>, ex. axe deaths_before_14")
                return
            repo = CoachingRepository.played(db)  # SPEC-57 : le dernier compte vu, comme le bilan
            roles = repo.player_roles()
            if not roles:
                print("[AXE] Aucune partie analysée pour l'instant")
                return
            print(set_goal(repo, parts[1], max(roles, key=roles.get)))
        except Exception as e:
            print(f"[WARNING] Commande du coach de gameplay impossible : {e}")
