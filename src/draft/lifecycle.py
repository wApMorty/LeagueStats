"""Monitor loop orchestration: ready-check, draft-change, completion, reset.

Extracted from src/draft_monitor.py (SPEC-07 E10, lot 11, dernier lot) :
déplacement verbatim, aucun changement de comportement.

Back-reference to the monitor: this is the orchestrator, it touches
virtually every piece of monitor state (``_shown_ready_message`` created/
destroyed dynamically via hasattr/delattr, has_analyzed_final_draft,
has_done_initial_hover, last_gameflow_phase, ready_check_accepted_time,
player_champion, forced_roles, _last_prediction_id) and every other
component through the monitor's own facades — never through sibling
methods on this class — because tests/test_draft_monitor_display.py and
tests/test_draft_monitor_lifecycle.py patch several of those facades
directly on the monitor instance and expect this code to observe the
replacement (e.g. ``patch.object(monitor, "_handle_draft_change")`` then
``monitor._monitor_loop()``).
"""

import time
from typing import Callable, Optional, TypeVar

from ..analysis.mastery import MasteryTerm
from ..coaching.ranked import played_account
from ..config_constants import draft_config
from ..utils.console import clear_console
from ..winprob.scout import TOPIC as SCOUT_TOPIC
from .final_analysis import TOPIC as GAME_TOPIC
from .state import DraftState

T = TypeVar("T")


class MonitorLifecycle:
    """Drive one poll-loop tick and the draft-completion/reset transitions."""

    def __init__(self, monitor) -> None:
        self.m = monitor
        self._exit_ticks = 0  # sondages « hors champ select » consécutifs
        self._phase = ""  # phase vue au tour courant, pour le journal des tours
        # SPEC-33 : forme de la session gameflow journalisée une fois.
        self._scout_keys_logged = False

    def monitor_loop(self) -> None:
        """Main monitoring loop : un tour, chronométré étape par étape (SPEC-28)."""
        timer = self.m.tick_timer
        self._phase = ""
        try:
            self._tick(timer)
        finally:
            timer.end_tick(self._phase)

    def _tick(self, timer) -> None:
        try:
            # Une seule lecture de phase par tour, et aucune quand le tracker la connaît (SPEC-25)
            gameflow = timer.run("phase", self.gameflow)
            phase = (gameflow or {}).get("phase", "")
            self._phase = phase

            # Check for ready check (queue found) and auto-accept if enabled
            if self.m.auto_accept_queue and phase == "ReadyCheck":
                timer.run("ready_check", self.m._handle_ready_check)

            if phase != "ChampSelect":
                self._exit_ticks += 1
                if self._exit_ticks >= draft_config.CHAMP_SELECT_EXIT_TICKS:
                    self.m.recommender.clear()  # SPEC-21 : l'écran de draft se vide
                # Show ready message when leaving champion select if we had a draft
                if self.m.last_draft_state.phase and (
                    self.m.last_draft_state.ally_picks or self.m.last_draft_state.enemy_picks
                ):
                    # Only show the message once when leaving champion select
                    if not hasattr(self.m, "_shown_ready_message"):
                        print("\n[INFO] Champion select quitté - La partie démarre !")

                        # Show ready message for next game
                        print("\n" + "=" * 60)
                        print("[READY] En attente de la prochaine partie...")
                        if self.m.auto_accept_queue:
                            print("   Auto-accept activé pour la prochaine queue")
                        print("   (Relancez une recherche de partie !)")
                        print("=" * 60)

                        self.m._shown_ready_message = True

                # Check if we've completely left the game flow and should reset
                if gameflow:
                    current_phase = gameflow.get("phase", "")
                    # Reset when we're back in lobby or matchmaking
                    if current_phase in ["Lobby", "Matchmaking", "None", ""]:
                        if self.m.has_analyzed_final_draft:  # Only reset if we had analyzed a draft
                            if self.m.verbose:
                                print(
                                    f"[DEBUG] Gameflow phase: {current_phase} - Resetting for next game"
                                )
                            self.m._reset_for_next_game()
                        self.m._last_outcome_trigger_phase = None
                    elif current_phase in draft_config.OUTCOME_TRIGGER_PHASES:
                        # The game just ended: open the post-game window
                        # once, on the first end-of-game phase entered.
                        if self.m._last_outcome_trigger_phase is None:
                            self.m._post_game_until = (
                                time.time() + draft_config.POST_GAME_RETRY_WINDOW
                            )
                            self.m._next_post_game_attempt = 0.0
                            # SPEC-20 : avancement, une fois par partie
                            self._background("crawler_report", self.m.crawler.report)
                        self.m._last_outcome_trigger_phase = current_phase
                    else:
                        self.m._last_outcome_trigger_phase = None

                self.retry_post_game()  # la collecte SPEC-20 a son propre fil (`Crawler.start`)
                if phase == "InProgress":  # SPEC-27 : jamais d'exception, voir RealityCheck.step
                    timer.run("reality_check", self.m.reality.step)
                    timer.run("scout", self.launch_scout)  # SPEC-33, best-effort
                return

            self._exit_ticks = 0
            self._rearm_for_new_draft(timer)
            # Get current champion select data
            champ_select_data = timer.run("champ_select", self.m.lcu.get_champion_select_session)
            if not champ_select_data:
                return
            timer.run("draft", lambda: self._handle_champ_select(champ_select_data))

        except Exception as e:
            if self.m.verbose:
                print(f"[WARNING] Monitor error: {e}")

    def launch_scout(self) -> None:
        """En partie : arme l'éclaireur avec les dix joueurs de la session gameflow, une fois par partie
        (SPEC-33 §4.4). Session absente ou incomplète : rien, réessai au tour suivant. Ne lève jamais.
        """
        try:
            scout = self.m.scout
            if scout.armed:
                return
            data = (self.m.lcu.get_gameflow_session() or {}).get("gameData") or {}
            # Forme jamais vérifiée avant SPEC-33 : journalisée à la première session lue.
            if data and not self._scout_keys_logged:
                self._scout_keys_logged = True
                first = next(iter(data.get("teamOne") or []), {})
                print(
                    f"[INFO] Éclaireur : gameData {sorted(data)}, "
                    f"teamOne[0] {sorted(first) if isinstance(first, dict) else type(first).__name__}"
                )
            players = [
                {"puuid": p.get("puuid"), "champion_id": p.get("championId"), "team": team}
                for key, team in (("teamOne", 100), ("teamTwo", 200))
                for p in data.get(key) or []
                if isinstance(p, dict)
            ]
            if len(players) == 10 and all(p["puuid"] for p in players):
                scout.start(players)
        except Exception as error:  # pylint: disable=broad-exception-caught
            if self.m.verbose:
                print(f"[WARNING] Éclaireur : lancement impossible ({error})")

    def _rearm_for_new_draft(self, timer) -> None:
        """Nouvelle draft (esquive, ou partie finie sans que la boucle ait vu `Lobby` ni
        `Matchmaking`) : l'état de la précédente ne doit pas la rendre muette (SPEC-28)."""
        tracker = self.m.phase_tracker
        episode = tracker.draft_episode
        if episode == self.m._draft_episode:
            return
        self.m._draft_episode = episode
        self._reload_mastery()
        self._reload_strategy()
        self._forget_lane_popularity()
        self.m._reset_for_next_game()
        timer.draft_seen(tracker.since())

    def _reload_mastery(self) -> None:
        """Ma maîtrise avec la dernière partie capturée (SPEC-41). Best-effort : en cas d'erreur, le
        terme précédent reste en place et la draft continue."""
        try:
            db = self.m.assistant.db
            self.m.mastery = MasteryTerm.read(db, played_account(self.m.lcu, db))  # SPEC-57
        except Exception as error:  # pylint: disable=broad-exception-caught
            if self.m.verbose:
                print(f"[ALERTE] Maîtrise personnelle non rechargée ({error})")

    def _reload_strategy(self) -> None:
        """La stratégie active et ses poids, modifiés depuis la dernière draft (SPEC-46). Best-effort :
        en cas d'erreur, la stratégie précédente reste en place et la draft continue."""
        try:
            self.m.load_strategy()
        except Exception as error:  # pylint: disable=broad-exception-caught
            if self.m.verbose:
                print(f"[ALERTE] Stratégie non rechargée ({error})")

    def _forget_lane_popularity(self) -> None:
        """La popularité des lanes de la draft précédente (SPEC-55) : une mise à jour des données entre
        deux drafts est prise en compte. Best-effort."""
        try:
            self.m.forget_lane_popularity()
        except Exception:  # pylint: disable=broad-exception-caught
            pass

    def _handle_champ_select(self, champ_select_data: dict) -> None:
        """Traite une session de champ select : recommandations, runes, analyse finale."""
        # Parse draft state
        current_state = self.m._parse_draft_state(champ_select_data)

        # SPEC-04 B5: apply any queued "r <champion> <lane>" corrections —
        # forces a redisplay even when the draft itself hasn't changed.
        commands_applied = self.m._apply_pending_commands(current_state)

        # SPEC-44 : le pool du poste assigné, au premier tick de la draft, après les commandes (une
        # commande `pool` déposée entre deux drafts ne l'emporte pas ; celles des ticks suivants, si).
        if not self.m.has_resolved_pool:
            self.m.has_resolved_pool = True
            self.m.pool_selector.select_for_position(
                current_state.ally_positions.get(current_state.local_player_cell_id)
            )

        # Check for changes and provide recommendations (only if draft not complete)
        if self.m._has_draft_changed(current_state) or commands_applied:
            # Only show draft updates if we haven't completed the analysis yet
            if not self.m.has_analyzed_final_draft:
                self.m._handle_draft_change(current_state)
            self.m.last_draft_state = current_state
        else:
            self.m.recommender.refresh(current_state)  # survols et tour (SPEC-21)

        # SPEC-15: runes/items/sorts pushed at lock-in, refined at the duel.
        self.m.loadout.on_tick(champ_select_data, current_state)

        # Check if draft is complete and analyze if needed
        if self.m._is_draft_complete(current_state) and not self.m.has_analyzed_final_draft:
            self.m._analyze_complete_draft(current_state)

    def gameflow(self) -> Optional[dict]:
        """`{"phase": ...}` du tracker ; sans phase confirmée, la session gameflow lue au LCU."""
        phase = self.m.phase_tracker.phase
        if phase is not None:
            return {"phase": phase}
        return self.m.lcu.get_gameflow_session()

    def on_phase_change(self, _old, _new, kind: str) -> None:
        """Entrée en fin de partie (fil du tracker) : la fenêtre d'après-partie s'ouvre même si la
        boucle, trop lente, n'a jamais vu la phase. Seulement des affectations : pas de base ici."""
        now = time.time()
        if kind == "post" and now >= self.m._post_game_until:
            self.m._post_game_until = now + draft_config.POST_GAME_RETRY_WINDOW
            self.m._next_post_game_attempt = 0.0

    def retry_post_game(self) -> None:
        """One post-game pass every POST_GAME_RETRY_INTERVAL seconds while the
        window is open: outcome resolution (SPEC-08) and capture (SPEC-19).

        The window survives the Lobby reset and runs to its end: the history
        lags ~5 min, while the end-of-game screen and the LP notification the
        capture needs vanish at the next draft. Idle passes cost a few local
        LCU reads and print nothing.
        """
        now = time.time()
        if now >= self.m._post_game_until or now < self.m._next_post_game_attempt:
            return
        self.m._next_post_game_attempt = now + draft_config.POST_GAME_RETRY_INTERVAL
        self._background("resolve_outcomes", self.m._resolve_pending_outcomes)
        self._background("post_game", self.m.game_capture.on_post_game)
        # SPEC-20 : les joueurs de la partie passent en tête de file
        self._background("crawler_seed", self.m.crawler.seed)

    def _background(self, name: str, work: Callable[[], T]) -> T:
        """Travail d'arrière-plan chronométré qui cède la main à la draft (SPEC-28) : dès que le tracker
        dit `draft`, ses requêtes LCU rendent `None` au lieu de patienter jusqu'au timeout."""
        lcu = self.m.lcu
        lcu.yield_if = self.m.draft_pending
        try:
            return self.m.tick_timer.run(name, work)
        finally:
            lcu.yield_if = None

    def handle_ready_check(self) -> None:
        """Handle ready check (queue found) and auto-accept if enabled."""
        try:
            # Get current gameflow phase to avoid spam
            gameflow = self.gameflow()
            if not gameflow:
                return

            current_phase = gameflow.get("phase", "")
            current_time = time.time()

            # Check if we've entered ready check for the first time or after a failed attempt
            if current_phase == "ReadyCheck":
                # Reset ready check acceptance if we haven't accepted recently
                # This handles cases where ready check failed and we're in a new one
                cooldown = draft_config.READY_CHECK_COOLDOWN * 2.5  # 5 seconds default
                if self.m.last_gameflow_phase != "ReadyCheck" or (
                    self.m.ready_check_accepted_time > 0
                    and current_time - self.m.ready_check_accepted_time > cooldown
                ):
                    print("\n" + "=" * 60)
                    print("[QUEUE] PARTIE TROUVÉE !")
                    print("=" * 60)

                    # Get ready check details if available
                    ready_check = self.m.lcu.get_ready_check_state()
                    if ready_check and self.m.verbose:
                        timer = ready_check.get("timer", 0)
                        print(f"[DEBUG] Ready check timer: {timer}s")

                    # Auto-accept the queue
                    if self.m.lcu.accept_ready_check():
                        print("[OK] [AUTO-ACCEPT] Queue acceptée automatiquement !")
                        self.m.ready_check_accepted_time = current_time
                    else:
                        print("[ALERTE] [AUTO-ACCEPT] Échec de l'acceptation de la queue")

                    print("En attente des autres joueurs...")
                    print("=" * 60)

            # Handle transitions out of ready check
            elif self.m.last_gameflow_phase == "ReadyCheck" and current_phase != "ReadyCheck":
                if current_phase == "ChampSelect":
                    print(
                        "[OK] [SUCCESS] Tous les joueurs ont accepté - Entrée en champion select !"
                    )
                elif current_phase in ["Lobby", "Matchmaking"]:
                    print("[ALERTE] [FAILED] Échec du ready check - Un joueur n'a pas accepté")
                    print("[RETRY] Retour en file d'attente...")
                    # Reset ready check timer to allow new detection
                    self.m.ready_check_accepted_time = 0

            # Update last phase
            self.m.last_gameflow_phase = current_phase

        except Exception as e:
            if self.m.verbose:
                print(f"[WARNING] Error handling ready check: {e}")

    def analyze_complete_draft(self, state: DraftState) -> None:
        """Analyze the complete draft immediately when all champions are locked."""
        try:
            ally_picks = state.ally_picks
            enemy_picks = state.enemy_picks

            if len(ally_picks) >= 5 and len(enemy_picks) >= 5:
                print("\n" + "=" * 80)
                print("[DRAFT TERMINÉ] Tous les champions verrouillés - Analyse finale !")
                print("=" * 80)

                self.m._calculate_final_scores(
                    ally_picks, enemy_picks, ally_lanes=state.inferred_roles
                )

                # Mark analysis as done
                self.m.has_analyzed_final_draft = True

        except Exception as e:
            print(f"[ERREUR] Échec de l'analyse du draft complet: {e}")
            if self.m.verbose:
                import traceback

                traceback.print_exc()

    def reset_for_next_game(self) -> None:
        """Reset state for the next game.

        No console clear here: this runs on "Play Again" and used to wipe the
        end-of-game output. The next draft clears the console itself.
        """
        self.m.last_draft_state = DraftState()
        self.m.has_done_initial_hover = False
        self.m.has_resolved_pool = False  # SPEC-44
        self.m.has_analyzed_final_draft = False
        self.m.last_recommendation = None
        self.m.last_ban_recommendation = None
        self.m.last_gameflow_phase = ""
        self.m.ready_check_accepted_time = 0
        self.m.player_champion = None
        self.m.forced_roles = {}  # SPEC-04 B5: corrections don't carry to the next game
        self.m._last_prediction_id = None  # SPEC-05 B7: predictions don't carry to the next game
        self.m.adherence = None  # SPEC-57 : le classement retenu ne survit pas à la draft
        self.m._last_outcome_trigger_phase = None  # SPEC-08: re-arm the transition detector
        self.m.loadout.reset()  # SPEC-15: a new draft imports again
        self.m.reality.reset()  # SPEC-27: la vérification de la partie précédente ne survit pas
        # SPEC-24 tâche 106 : l'analyse de la draft précédente ne survit pas à la partie suivante.
        try:
            bus = getattr(self.m, "bus", None)
            if bus is not None:
                bus.publish(GAME_TOPIC, None)
            # SPEC-33 : rien n'est soumis pendant la draft suivante. Arrêt avant la remise à zéro du
            # sujet : un tour du coordinateur en cours ne republie plus après le `None`.
            self.m.scout.stop()
            if bus is not None:
                bus.publish(SCOUT_TOPIC, None)
        except Exception:  # pylint: disable=broad-exception-caught
            pass

        # Reset ready message flag
        if hasattr(self.m, "_shown_ready_message"):
            delattr(self.m, "_shown_ready_message")

        if self.m.verbose:
            print("[DEBUG] State reset for next game")

    def handle_draft_change(self, state: DraftState) -> None:
        """Handle draft state change and provide recommendations."""
        # Clear console on draft updates to prevent infinite scroll
        # BUT don't clear during ban phase to keep ban recommendations visible
        should_clear = True

        # Don't clear during active ban phase - keep ban recommendations visible
        if self.m._is_ban_phase(state):
            should_clear = False
            if self.m.verbose:
                print(
                    f"[DEBUG] Ban phase active - skipping console clear to preserve ban recommendations"
                )

        # Only clear on phase transitions, not during same phase
        if should_clear and self.m.last_draft_state.phase == state.phase:
            # Same phase - only clear if there's a significant change (new pick)
            picks_changed = len(state.ally_picks) != len(self.m.last_draft_state.ally_picks) or len(
                state.enemy_picks
            ) != len(self.m.last_draft_state.enemy_picks)
            if not picks_changed:
                should_clear = False

        if should_clear:
            clear_console()

        print("\n" + "=" * 80)
        print(f"[INFO] MISE À JOUR DU DRAFT - Phase : {state.phase}")
        if self.m.verbose:
            print(
                f"[DEBUG] Current actor: {state.current_actor}, Local player: {state.local_player_cell_id}"
            )
            print(
                f"[DEBUG] Enemy picks: {len(state.enemy_picks)}, Ally picks: {len(state.ally_picks)}"
            )
            print(f"[DEBUG] Enemy bans: {len(state.enemy_bans)}, Ally bans: {len(state.ally_bans)}")
        print("=" * 80)

        # Do initial hover when first entering champion select
        if self.m.auto_hover and not self.m.has_done_initial_hover and state.phase:
            self.m._do_initial_hover()
            self.m.has_done_initial_hover = True

        # Reset last recommendation if enemy composition changed for fresh hover decisions
        if self.m._enemy_picks_changed(state):
            self.m.last_recommendation = None

        # Display current draft state
        self.m._display_draft_state(state)

        # Provide coaching recommendations
        self.m._provide_recommendations(state)
