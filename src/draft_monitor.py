import time
import json
import os
import queue
import threading
from typing import Dict, List, Optional, Set, Tuple
from .lcu_client import LCUClient
from .assistant import Assistant
from .utils.console import clear_console
from .constants import TOP_SOLOQ_POOL
from .config_constants import analysis_config, draft_config
from .coaching.capture import GameCapture
from .coaching.post_game_watcher import PostGameWatcher
from .coaching.ranked import played_account
from .winprob.crawl import Crawler
from .winprob.scout import Scout
from .draft.state import ChampionAction, DraftState
from .draft import phases
from .draft import display
from .draft.memory_diagnostics import log_memory_usage
from .draft.tick_timer import TickTimer, open_journal
from .analysis.game_eval import GameEvaluator
from .analysis.exposure import Popularity, lane_popularity
from .analysis.mastery import MasteryTerm
from .analysis.shrink import shrink_is_measured
from .analysis.strategy import Strategy, WeightedEvaluator, all_strategies, find_strategy
from .draft.search import CandidatePool, DraftSearch
from .draft.state_parser import DraftStateParser
from .draft.automation import HoverAutomation
from .draft.pool_selection import PoolSelector
from .draft.ban_advice import BanAdvisor
from .draft.commands import CommandListener
from .draft.recommendations import DraftRecommender
from .draft.final_analysis import FinalDraftAnalyzer
from .draft.lifecycle import MonitorLifecycle
from .draft.phase_tracker import PhaseTracker, lcu_phase_reader
from .draft.loadout_import import LoadoutImporter
from .draft.reality_check import RealityCheck
from .draft.outcome_tracker import OutcomeTracker
from .user_prefs import load_strategies


class DraftMonitor:
    """Monitors League of Legends champion select and provides coaching."""

    def __init__(
        self,
        verbose: bool = False,
        auto_select_pool: bool = True,
        auto_hover: bool = False,
        auto_accept_queue: bool = False,
        auto_ban_hover: bool = False,
        preselected_pool_name: Optional[str] = None,
        console_input: bool = True,
        bus=None,
    ):
        # SPEC-21 tâche 72 : bus du client (None en mode console) et dernier snapshot de draft.
        self.bus = bus
        self.last_snapshot = None
        # SPEC-21 tâche 55 : lancé en fil par le client, le Live Coach n'écoute pas la console
        # (les commandes arrivent par `_command_queue`).
        self.console_input = console_input
        self.lcu = LCUClient(verbose=verbose)
        self.assistant = Assistant()
        self.last_draft_state = DraftState()
        self.champion_id_to_name: Dict[int, str] = {}  # Riot ID -> Display name
        # SPEC-04 B4 §7: loaded once at startup, never re-read per draft tick.
        self.lane_distributions: Dict[int, Dict[str, float]] = {}
        # SPEC-04 B5: manual role corrections (championId -> lane), applied on
        # top of infer_team_roles() every tick until the champion leaves the
        # draft. Commands ("r <champion> <lane>") arrive via a background
        # stdin thread and are drained on the main poll thread (_monitor_loop)
        # so LCU/db access stays single-threaded.
        self.forced_roles: Dict[int, str] = {}
        self._command_queue: "queue.Queue[str]" = queue.Queue()
        self._command_listener_thread: Optional[threading.Thread] = None
        self.is_monitoring = False
        self.verbose = verbose
        self.current_pool = TOP_SOLOQ_POOL  # Default pool
        self.pool_name = None  # Pool name for pre-calculated ban lookups
        self.pool_lane = None  # SPEC-04: lane jouée (poste assigné, sinon rôle du pool)
        # SPEC-44 : lane du rôle déclaré du pool, celle de ses bans précalculés.
        self.pool_declared_lane = None
        # SPEC-44 : pool choisi au lancement (nom, champions, lane), pool par défaut de secours.
        self.launch_pool = (None, list(self.current_pool), None)
        self.has_resolved_pool = False  # SPEC-44 : pool du poste chargé pour cette draft
        self.auto_select_pool = auto_select_pool
        # SPEC-06 D2: pool mémorisée d'une session précédente, réutilisée sans
        # re-poser la question si elle existe toujours.
        self.preselected_pool_name = preselected_pool_name
        self.auto_hover = auto_hover
        self.auto_accept_queue = auto_accept_queue
        self.auto_ban_hover = auto_ban_hover
        # SPEC-12 : moteur du Live Coach. Depuis SPEC-12, c'est le SEUL modèle
        # du Live Coach — le DraftScorer par delta qui vivait ici n'avait plus
        # d'appelant (supprimé avec le curseur synergie/matchup). Les autres
        # consommateurs du modèle par delta (tier lists, Tournament Coach)
        # passent par Assistant.draft_scorer, qui leur est propre.
        self.evaluator = GameEvaluator(self.assistant.db, verbose=verbose)
        # SPEC-13 : le shrink se mesure au passage du pipeline. Sans mesure en
        # base, GameEvaluator retombe sur CONFIDENCE_K — un modèle qui tourne
        # avec des poids connus pour faux. Le dire ici, une fois par session,
        # plutôt que de laisser l'utilisateur croire à tort que la mesure est
        # active (SPEC-09, ignorance visible).
        if not shrink_is_measured(self.assistant.db):
            print(
                "[SHRINK] Poids de confiance non mesurés en base : le modèle tourne sur "
                f"CONFIDENCE_K={analysis_config.CONFIDENCE_K}. "
                "Lancez `python scripts/update_all.py --recompute-only` "
                "depuis la racine du projet pour les calculer."
            )
        # SPEC-41 : ma maîtrise par champion, rechargée à chaque nouvelle draft (lifecycle).
        # SPEC-57 : le LCU n'est pas encore connecté ici (aucune requête), le dernier compte vu
        # en base sert ; chaque nouvelle draft relit le compte connecté (lifecycle).
        self.mastery = MasteryTerm.load(
            self.assistant.db, verbose, played_account(None, self.assistant.db)
        )
        self.search = DraftSearch(
            self.evaluator,
            CandidatePool(self.assistant.db, draft_config.SEARCH_TOP_N, verbose=verbose),
            verbose=verbose,
        )
        self.strategy: Strategy = find_strategy(None, ())
        # SPEC-55 : popularité par lane pour l'exposition, lue une fois par draft (lifecycle la vide).
        self._lane_popularity: Optional[Popularity] = None
        self._lane_popularity_read = False
        self.strategy_names: List[str] = []  # SPEC-46 : boutons du sélecteur de draft
        self.load_strategy()
        self.state_parser = DraftStateParser(self.lcu, self._get_display_name, verbose=verbose)
        self.hover = HoverAutomation(self)
        self.pool_selector = PoolSelector(self)
        self.ban_advisor = BanAdvisor(self)
        self.commands = CommandListener(self)
        self.recommender = DraftRecommender(self)
        self.final_analyzer = FinalDraftAnalyzer(self)
        self.tick_timer = TickTimer()  # SPEC-28 : sans journal avant start_monitoring()
        self._draft_episode = 0  # SPEC-28 : l'épisode de draft dont la boucle détient l'état
        self.lifecycle = MonitorLifecycle(self)
        # SPEC-25 : la phase gameflow vient du tracker (événements WebSocket + sondage de rattrapage).
        self.phase_tracker = PhaseTracker(lcu_phase_reader(), bus=bus)
        self.phase_tracker.subscribe(self.lifecycle.on_phase_change)
        self.outcome_tracker = OutcomeTracker(self)
        self.game_capture = GameCapture(self)  # SPEC-19
        # SPEC-25 : lit l'écran de fin et la notification de LP dès l'entrée en fin de partie.
        self.post_game_watcher = PostGameWatcher(self.phase_tracker, self.game_capture)
        self.phase_tracker.subscribe_events(self.game_capture.on_lcu_event)  # notification de LP
        self.crawler = Crawler(self)  # SPEC-20 : collecte de parties tierces
        self.scout = Scout(self, self.crawler)  # SPEC-33 : éclaireur des joueurs en partie
        self.loadout = LoadoutImporter(self)  # SPEC-15
        self.reality = RealityCheck(self)  # SPEC-27 : postes adverses vérifiés en partie
        self.last_recommendation = None  # Track last recommendation to avoid spam
        self.last_ban_recommendation = None  # Track last ban recommendation to avoid spam
        self.has_done_initial_hover = False  # Track if we've done the initial hover
        self.last_gameflow_phase = ""  # Track last gameflow phase
        self.has_analyzed_final_draft = False  # Track if we've already analyzed the final draft
        self.ready_check_accepted_time = 0  # Track when we accepted ready check
        self.player_champion = None  # Track the player's selected champion

        # SPEC-05 B7 §8-9: id of the last logged prediction row awaiting an
        # outcome, set by _calculate_final_scores and consumed by the manual
        # "outcome win"/"outcome loss" command. None = nothing to update.
        self._last_prediction_id: Optional[int] = None
        # SPEC-57 : dernier classement (championId, probabilité) calculé avant mon lock.
        self.adherence: Optional[List[Tuple[int, float]]] = None

        # Réglage de calibration proposé, en attente d'un « o »/« n » (voir
        # calibration_notice.build_proposal et CommandListener).
        self._pending_calibration = None

        # SPEC-08 §2.6a: last gameflow phase seen among
        # draft_config.OUTCOME_TRIGGER_PHASES (None outside them). Entering
        # the first of them opens the post-game window (outcome, SPEC-19
        # capture): the LCU history lags ~5 min behind the end of the game,
        # and "Play Again" leaves the end-of-game phases within seconds.
        self._last_outcome_trigger_phase: Optional[str] = None
        self._post_game_until = 0.0  # time.time() deadline, 0 = closed
        self._next_post_game_attempt = 0.0

        # Memory diagnostics: count poll-loop iterations to log RSS periodically.
        self._loop_count = 0

    def start_monitoring(self):
        """Start monitoring champion select."""
        print("[BOT] League Draft Coach - Démarrage...")

        if not self.lcu.connect():
            return False

        self.tick_timer.sink = open_journal()  # SPEC-28 : jamais ouvert par les tests
        self.phase_tracker.start()  # SPEC-25 : dès la connexion, avant le rattrapage et le choix de pool
        self.post_game_watcher.start()

        # SPEC-08 §2.6b: catch up on outcomes for games played while the app
        # was closed, before entering the poll loop -- the LCU is connected
        # at this point, which the startup path in src/ui/draft_coach_ui.py
        # (named by the spec) cannot guarantee without connecting a second
        # time. Best-effort: never raises, never blocks startup.
        self._resolve_pending_outcomes(limit=draft_config.OUTCOME_BACKFILL_LIMIT)
        self.game_capture.on_startup()  # SPEC-19: same catch-up, same guarantees
        self.crawler.seed()
        self.crawler.start()  # SPEC-20 : fil à part, la draft n'attend jamais la collecte
        self.scout.serve()  # SPEC-33 : fil coordinateur, inactif hors partie

        # Load champion ID mappings
        self._load_champion_mappings()
        self._load_lane_distributions()

        self.pool_selector.select_at_launch()

        # Clear console before starting monitoring loop
        clear_console()

        self.is_monitoring = True
        print("[WATCH] Surveillance du champion select...")
        print("   (Démarrez une partie pour voir les recommandations de draft)")
        if self.auto_accept_queue:
            print("   [AUTO-ACCEPT] Acceptation automatique de la queue ACTIVÉE")
        if self.auto_ban_hover:
            print("   [AUTO-BAN-HOVER] Survol automatique des bans ACTIVÉ")
        if self.console_input:
            print(
                "   Tapez 'r <champion> <lane>' + Entrée pour forcer un rôle (ex. r Pantheon support)"
            )
            print(
                "   Tapez 'outcome win' ou 'outcome loss' + Entrée après la partie pour logger le résultat"
            )
            print(
                "   Tapez 'bilan' pour le bilan du coach de gameplay, 'axe <métrique>' pour fixer un axe"
            )
            print("   (Ctrl+C pour arrêter)")

        self._start_command_listener()

        # Log a baseline RSS measurement at startup for diagnostics.
        self._log_memory_usage(force=True)

        try:
            while self.is_monitoring:
                self._monitor_loop()
                self._loop_count += 1
                self._log_memory_usage()
                time.sleep(draft_config.POLL_INTERVAL)  # Check draft state periodically
        except KeyboardInterrupt:
            print("\n[STOP] Arrêt du draft monitor...")
        finally:
            self.cleanup()

    def stop_monitoring(self):
        """Stop monitoring."""
        self.is_monitoring = False

    def _log_memory_usage(self, force: bool = False) -> None:
        """Record the process RSS to logs/draft_monitor_memory.log periodically."""
        log_memory_usage(self._loop_count, force=force)

    def draft_pending(self) -> bool:
        """Le client est en champ select (SPEC-28) : le travail d'arrière-plan doit céder la main.
        Lit le tracker, aucune requête ; tracker muet : faux."""
        return self.phase_tracker.kind == "draft"

    def _monitor_loop(self):
        """Main monitoring loop."""
        self.lifecycle.monitor_loop()

    def _handle_ready_check(self):
        """Handle ready check (queue found) and auto-accept if enabled."""
        self.lifecycle.handle_ready_check()

    def _handle_auto_ban_hover(self, state: DraftState):
        """Handle auto-ban-hover when it's our turn to ban."""
        self.ban_advisor.handle_auto_ban_hover(state)

    def _is_draft_complete(self, state: DraftState) -> bool:
        """Check if the draft is complete (all 10 champions locked)."""
        return phases.is_draft_complete(state)

    def _analyze_complete_draft(self, state: DraftState):
        """Analyze the complete draft immediately when all champions are locked."""
        self.lifecycle.analyze_complete_draft(state)

    def _reset_for_next_game(self):
        """Reset state for the next game."""
        self.lifecycle.reset_for_next_game()

    def _load_champion_mappings(self):
        """Load champion mappings from database (now using Riot IDs)."""
        try:
            # Use the centralized database method
            self.champion_id_to_name = self.assistant.db.get_all_champion_names()

            if self.verbose:
                print(
                    f"[DATA] Loaded {len(self.champion_id_to_name)} champion mappings from database"
                )

        except Exception as e:
            if self.verbose:
                print(f"[WARNING] Error loading champion mappings: {e}")

    def _load_lane_distributions(self):
        """Load the lane likelihood matrix for role inference (SPEC-04 B4).

        Loaded once here, not re-read from the DB on every draft tick — see
        SPEC-04 §7 (120 permutations per team are negligible; a DB round
        trip every second is not).
        """
        try:
            self.lane_distributions = self.assistant.db.get_all_champion_lane_distributions()
            if self.verbose:
                print(
                    f"[DATA] Loaded lane distributions for {len(self.lane_distributions)} champions"
                )
        except Exception as e:
            if self.verbose:
                print(f"[WARNING] Error loading lane distributions: {e}")

    def _start_command_listener(self) -> None:
        """Background stdin reader for role corrections (SPEC-04 B5)."""
        self.commands.start()

    def _apply_pending_commands(self, state: DraftState) -> bool:
        """Drain queued commands: role corrections (SPEC-04 B5) and manual
        outcome logging (SPEC-05 B7 §9)."""
        return self.commands.apply_pending(state)

    def _handle_correction_command(self, line: str, state: DraftState) -> bool:
        """Parse and apply one 'r <champion> <lane>' correction command."""
        return self.commands.handle_correction_command(line, state)

    def _handle_outcome_command(self, line: str) -> None:
        """Parse and apply one 'outcome win'/'outcome loss' command (SPEC-05 B7 §9)."""
        self.commands.handle_outcome_command(line)

    def _resolve_pending_outcomes(self, limit: Optional[int] = None) -> int:
        """Labellise les prédictions en attente depuis l'historique LCU (SPEC-08)."""
        return self.outcome_tracker.resolve_pending(limit)

    def _get_display_name(self, champion_id: int) -> str:
        """Get display name for champion ID."""
        return self.champion_id_to_name.get(champion_id, f"Champion{champion_id}")

    def _parse_draft_state(self, champ_select_data: Dict) -> DraftState:
        """Parse champion select data into DraftState."""
        state, player_champion = self.state_parser.parse(
            champ_select_data, self.forced_roles, self.lane_distributions
        )
        if player_champion is not None:
            self.player_champion = player_champion
        return state

    def _has_draft_changed(self, current_state: DraftState) -> bool:
        """Check if draft state has changed significantly."""
        return phases.has_draft_changed(current_state, self.last_draft_state)

    def _handle_draft_change(self, state: DraftState):
        """Handle draft state change and provide recommendations."""
        self.lifecycle.handle_draft_change(state)

    def _format_role_tag(self, champion_id: int, state: DraftState) -> str:
        """Role annotation for one champion in the draft display (SPEC-04 B5)."""
        return display.format_role_tag(champion_id, state)

    def _display_draft_state(self, state: DraftState):
        """Display current draft state in terminal."""
        display.display_draft_state(state, self._get_display_name, self._should_show_bans)

    def set_strategy(self, strategy: Strategy) -> None:
        """Applique `strategy` au classement ; `self.evaluator` reste le modèle calibré (SPEC-46)."""
        self.strategy = strategy
        self.search.evaluator = (
            self.evaluator
            if strategy.is_calibrated
            else WeightedEvaluator(self.evaluator, strategy)
        )

    def lane_popularity(self) -> Optional[Popularity]:
        """Popularité par lane de l'exposition (SPEC-55), lue une fois par draft.

        None si la lecture échoue : best-effort, jamais d'exception, et l'échec est gardé pour ne
        l'annoncer qu'une fois.
        """
        if not self._lane_popularity_read:
            self._lane_popularity_read = True
            try:
                self._lane_popularity = lane_popularity(self.assistant.db)
            except Exception as error:  # pylint: disable=broad-exception-caught
                print(f"[ALERTE] Popularité des lanes indisponible ({error})")
                self._lane_popularity = None
        return self._lane_popularity

    def forget_lane_popularity(self) -> None:
        """Relit la popularité à la prochaine draft : une mise à jour des données est prise en compte."""
        self._lane_popularity = None
        self._lane_popularity_read = False

    def load_strategy(self) -> None:
        """La stratégie active et les noms du sélecteur, lus dans les préférences (SPEC-46)."""
        active, custom = load_strategies()
        self.strategy_names = [strategy.name for strategy in all_strategies(custom)]
        self.set_strategy(find_strategy(active, custom))

    def _provide_recommendations(self, state: DraftState):
        """Provide coaching recommendations based on current draft."""
        self.recommender.provide(state)

    def _is_player_turn(self, state: DraftState) -> bool:
        """Check if it's the local player's turn to pick."""
        return phases.is_player_turn(state)

    def _is_player_ban_turn(self, state: DraftState) -> bool:
        """Check if it's the local player's turn to ban."""
        return phases.is_player_ban_turn(state, self.verbose)

    def _enemy_picks_changed(self, state: DraftState) -> bool:
        """Check if enemy team composition has changed."""
        return phases.enemy_picks_changed(state, self.last_draft_state)

    def _is_ban_phase(self, state: DraftState) -> bool:
        """
        Check if we are currently in an active ban phase.

        This method checks multiple conditions:
        1. We have 0 picks (ban phase is before any picks)
        2. We haven't reached the maximum number of bans yet

        Returns:
            True if currently in an active ban phase, False otherwise
        """
        return phases.is_ban_phase(state, self.verbose)

    def _should_show_bans(self, state: DraftState) -> bool:
        """
        Determine if bans should be displayed based on the current draft phase.

        Ban phase is considered active until enemy bans are revealed.
        Once enemy bans appear, we know ban phase is complete.

        Returns:
            True if bans should be shown, False otherwise
        """
        return phases.should_show_bans(state)

    def _auto_hover_champion(self, champion_name: str, reason: str = "", action_type: str = "pick"):
        """Automatically hover the recommended champion ; True si le client l'a accepté."""
        return self.hover.auto_hover_champion(champion_name, reason, action_type)

    def _do_initial_hover(self):
        """Do initial hover with the best champion from the pool when entering champion select."""
        self.hover.do_initial_hover()

    def _get_best_champion_from_pool(self) -> str:
        """Get the best champion from current pool using tier list analysis."""
        return self.hover.get_best_champion_from_pool()

    def _show_ban_recommendations_draft(self):
        """Show ban recommendations for current pool during draft."""
        self.ban_advisor.show_ban_recommendations_draft()

    def _select_champion_pool_by_name(self, pool_name: str) -> List[str]:
        """Charge une pool mémorisée par son nom, sans re-poser la question.

        Retombe sur la sélection interactive si la pool a été supprimée ou
        renommée depuis la dernière session (SPEC-06 D2).
        """
        return self.pool_selector.select_by_name(pool_name)

    def _select_champion_pool_interactive(self) -> List[str]:
        """Interactive pool selection with custom pools support."""
        return self.pool_selector.select_interactive()

    def _calculate_final_scores(
        self,
        ally_picks: List[int],
        enemy_picks: List[int],
        ally_lanes: Optional[Dict[int, str]] = None,
    ):
        """Calculate individual scores for each champion at end of draft."""
        self.final_analyzer.analyze(ally_picks, enemy_picks, ally_lanes)

    def cleanup(self):
        """Clean up resources."""
        self.phase_tracker.stop()
        self.post_game_watcher.stop()
        self.crawler.stop()
        self.scout.shutdown()
        if self.lcu:
            self.lcu.disconnect()
        if self.assistant:
            # Clear cache to free memory
            self.assistant.clear_cache()
            self.assistant.close()
        print("[PICK] Nettoyage terminé")


def main():
    """Main entry point for draft monitoring."""
    monitor = DraftMonitor()
    monitor.start_monitoring()


if __name__ == "__main__":
    main()
