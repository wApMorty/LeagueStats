"""UI for real-time draft coach (League Client integration)."""

from dataclasses import replace
from typing import Optional
from ..draft_monitor import DraftMonitor
from ..utils.console import clear_console
from .checks import print_revision_alert
from ..user_prefs import UserPrefs, load_user_prefs, save_user_prefs


def run_draft_coach(
    verbose: bool = False,
    auto_hover: bool = False,
    auto_accept_queue: bool = False,
    auto_ban_hover: bool = False,
    pool_name: Optional[str] = None,
) -> None:
    """
    Run the real-time draft coach.

    Args:
        verbose: Enable verbose logging
        auto_hover: Auto-hover recommended champions
        auto_accept_queue: Auto-accept queue
        auto_ban_hover: Auto-hover ban recommendations
        pool_name: Pool mémorisée (SPEC-06 D2) ; None = sélection interactive
    """
    clear_console()  # Clear console at start
    print("[INFO] Démarrage du Draft Coach en temps réel...")
    print("Assurez-vous que le client League of Legends est lancé et démarrez une partie !")
    if auto_hover:
        print("[AUTO-HOVER] Survol automatique des champions ACTIVÉ")
    if auto_accept_queue:
        print("[AUTO-ACCEPT] Acceptation automatique de la queue ACTIVÉE")
    if auto_ban_hover:
        print("[AUTO-BAN-HOVER] Survol automatique des bans ACTIVÉ")
    print("Appuyez sur Ctrl+C pour arrêter le suivi.\n")
    print_revision_alert()  # SPEC-57 : après le clear, sinon l'alerte de `check_database` s'efface

    monitor = None
    try:
        monitor = DraftMonitor(
            verbose=verbose,
            auto_select_pool=False,
            auto_hover=auto_hover,
            auto_accept_queue=auto_accept_queue,
            auto_ban_hover=auto_ban_hover,
            preselected_pool_name=pool_name,
        )
        # SPEC-08 §2.6b's startup outcome backfill runs inside
        # start_monitoring(), right after self.lcu.connect() succeeds and
        # before the poll loop starts -- not here, since the LCU isn't
        # connected yet at this point and connecting here too would just
        # duplicate that call (see DraftMonitor.start_monitoring).
        monitor.start_monitoring()
    except KeyboardInterrupt:
        print("\n[INFO] Draft Coach arrêté par l'utilisateur")
    except Exception as e:
        print(f"[ERREUR] Erreur du draft coach : {e}")
        if verbose:
            import traceback

            traceback.print_exc()
    finally:
        # SPEC-06 D2: mémorise les choix réellement utilisés (y compris la
        # pool retombée en secours si le nom mémorisé n'existait plus). SPEC-44 :
        # le pool de lancement, pas celui du dernier poste joué, et les pools
        # par poste du fichier sont gardés.
        if monitor is not None:
            save_user_prefs(
                replace(
                    load_user_prefs() or UserPrefs(),
                    auto_hover=auto_hover,
                    auto_accept_queue=auto_accept_queue,
                    auto_ban_hover=auto_ban_hover,
                    pool_name=monitor.launch_pool[0],
                )
            )
