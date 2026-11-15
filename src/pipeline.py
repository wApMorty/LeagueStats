"""Shared data pipeline: scrape -> completeness -> scores -> bans -> freshness (SPEC-01 A2).

Before this module existed, ``scripts/update_all.py`` and the in-app menu
(``src/ui/data_update_ui.py``) each reimplemented the same
scrape -> recalculate schema, but drifted apart: the menu never ran the
completeness gate, never wrote ``db_meta``, and never logged to file or
notified. ``run_pipeline()`` is now the single code path both call, so every
menu-triggered run gets the same safeguards as the nightly CLI run.

USAGE:
    from src.pipeline import run_pipeline

    result = run_pipeline()                          # full roster
    result = run_pipeline(champions=["Ahri", "Zed"])  # pool scope, no scrape reset elsewhere
    result = run_pipeline(recompute_only=True)        # scores/bans only, no scrape
"""

import json
import logging
import os
import sys
import threading
import traceback
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Dict, List, Optional

import psutil

from .analysis.blindability import compute_blindability
from .analysis.lane_indices import LANE_INDICES_META_KEY
from .analysis.lane_indices import compute as compute_lane_indices
from .analysis.pick_order import PICK_ORDER_META_KEY, pick_order, to_meta
from .analysis.shrink import refresh_shrink_k
from .config import config
from .config_constants import data_quality_config, scraping_config
from .constants import normalize_champion_name_for_url
from .data_quality import (
    CompletenessReport,
    DataCompletenessError,
    assert_completeness,
    check_completeness,
)
from .db import Database
from .db_backup import backup_database, purge_old_backups, restore_database
from .lane_discovery import discover_lanes_for_champions
from .multilane import group_champions_by_lane, scrape_all_multilane
from .notifications import Notifier
from .parallel_parser import ParallelParser
from .progress import PipelineCancelled, Progress, emit
from .user_prefs import load_scrape_tier
from .winprob.train import crawl_path as crawl_db_path

logger = logging.getLogger("update_all")

PROJECT_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_LOG_DIR = PROJECT_ROOT / "logs"
LOCK_FILE = PROJECT_ROOT / data_quality_config.UPDATE_LOCK_FILE


def _acquire_lock(path: Path) -> Optional[int]:
    """Take the update lock, or report the PID of the run holding it.

    Returns the PID of a live holder (nothing is written). Otherwise (no
    file, unreadable file, or a dead PID) writes our own PID and returns None.
    """
    try:
        holder = int(path.read_text().strip())
    except (OSError, ValueError):
        holder = None
    if holder is not None and psutil.pid_exists(holder):
        return holder
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(str(os.getpid()))
    return None


def _release_lock(path: Path) -> None:
    """Remove the update lock; a failure is logged, never raised."""
    try:
        path.unlink(missing_ok=True)
    except OSError as e:
        logger.warning("Could not remove update lock %s: %s", path, e)


def _setup_logging(log_dir: Optional[Path] = None) -> Path:
    """File + console logging, safe under pythonw.exe (no stdout).

    Args:
        log_dir: Directory to write ``update_all.log`` into. Defaults to
            ``DEFAULT_LOG_DIR`` (the real project ``logs/``); tests override
            this (directly or via the autouse fixture in ``conftest.py``) so
            the suite never pollutes production logs (SPEC-07 E6).
    """
    log_dir = log_dir or DEFAULT_LOG_DIR
    log_dir.mkdir(exist_ok=True)
    log_file = log_dir / "update_all.log"

    root = logging.getLogger()
    root.setLevel(logging.INFO)
    root.handlers.clear()

    file_handler = logging.FileHandler(log_file, mode="a", encoding="utf-8")
    file_handler.setFormatter(
        logging.Formatter(
            "[%(asctime)s] %(name)s - %(levelname)s: %(message)s", "%Y-%m-%d %H:%M:%S"
        )
    )
    root.addHandler(file_handler)

    if hasattr(sys, "stdout") and sys.stdout is not None:
        console = logging.StreamHandler(sys.stdout)
        console.setFormatter(logging.Formatter("%(levelname)s: %(message)s"))
        root.addHandler(console)

    # External libraries are extremely verbose
    logging.getLogger("selenium").setLevel(logging.WARNING)
    logging.getLogger("urllib3").setLevel(logging.WARNING)

    return log_file


@dataclass
class PipelineResult:
    """Outcome of a run_pipeline() call."""

    status: str  # "ok", "partial" (SPEC-01 A4: a few champions incomplete) or "failed"
    scores_count: int = 0
    ban_results: Dict[str, int] = field(default_factory=dict)
    scrape_stats: Optional[dict] = None
    matchups_count: int = 0
    synergies_count: int = 0
    duration_min: float = 0.0
    report: str = ""
    error: Optional[str] = None
    completeness_warnings: List[str] = field(default_factory=list)


def _format_report(stats: dict, scores: int, bans: dict, duration_min: float) -> str:
    """Notification body summarizing a scrape + recompute run."""
    lanes_summary = (
        ", ".join(f"{lane}: {s['success']}/{s['total']}" for lane, s in stats["matchups"].items())
        or "-"
    )
    lines = [
        f"Pages: {stats['success']}/{stats['total']} ok ({stats['failed']} échecs)",
        f"Matchups par lane — {lanes_summary}",
        f"Scores recalculés: {scores} champions",
        f"Pools de bans: {sum(1 for c in bans.values() if c > 0)}/{len(bans)}",
        f"Durée: {duration_min:.1f} min",
    ]
    if stats["discovery_failures"]:
        lines.append(
            f"⚠️ Découverte lanes en échec ({len(stats['discovery_failures'])}): "
            + ", ".join(stats["discovery_failures"][:5])
        )
    if stats.get("synergies_missing"):
        lines.append(
            f"⚠️ Synergies manquantes ({len(stats['synergies_missing'])}): "
            + ", ".join(stats["synergies_missing"][:5])
        )
    return "\n".join(lines)


def _format_recompute_report(scores: int, bans: dict, duration_min: float) -> str:
    """Notification body for a --recompute-only run (no scrape stats available)."""
    lines = [
        "Mode: recalcul seul (pas de scrape)",
        f"Scores recalculés: {scores} champions",
        f"Pools de bans: {sum(1 for c in bans.values() if c > 0)}/{len(bans)}",
        f"Durée: {duration_min:.1f} min",
    ]
    return "\n".join(lines)


def _repair_incomplete_champions(
    db: Database,
    report: CompletenessReport,
    patch: str,
    workers: Optional[int],
) -> Dict[str, dict]:
    """Targeted re-scrape of the champions flagged as warnings (SPEC-01 A4).

    Reuses scripts/repair_data.py's MATCHUPS/SYNERGIES targets and
    repair_parallel() instead of a full re-scrape: only the specific
    (champion, lane) pages that came back short are re-fetched. Never
    raises — a failed repair must leave the pipeline at "partial", not
    turn it into a "failed" run (see module docstring / A4 in SPEC-01).
    """
    from scripts.repair_data import MATCHUPS, SYNERGIES, repair_parallel

    max_workers = workers or scraping_config.DEFAULT_MAX_WORKERS
    results: Dict[str, dict] = {}
    for target, incomplete in (
        (MATCHUPS, report.incomplete_matchup_champions),
        (SYNERGIES, report.incomplete_synergy_champions),
    ):
        if not incomplete:
            continue
        logger.warning(
            "Targeted repair: %d %s champion(s) below threshold: %s",
            len(incomplete),
            target.name,
            ", ".join(incomplete),
        )
        try:
            lane_distributions: Dict[str, dict] = {}
            lane_map = discover_lanes_for_champions(
                incomplete,
                patch,
                normalize_champion_name_for_url,
                distributions_out=lane_distributions,
            )
            for champion, distribution in lane_distributions.items():
                champion_id = db.get_champion_id(champion)
                if champion_id is not None:
                    db.save_champion_lane_distribution(champion_id, distribution)
            groups = group_champions_by_lane(lane_map)
            results[target.name] = repair_parallel(
                target, db, groups, patch, max_workers, target.default_headless, logger
            )
            logger.info("Targeted %s repair result: %s", target.name, results[target.name])
        except Exception as e:  # never let a repair failure escalate to "failed"
            logger.error("Targeted %s repair failed, staying partial: %s", target.name, e)
            results[target.name] = {"error": str(e)}
    return results


def _format_partial_summary(report: CompletenessReport, repair_results: Dict[str, dict]) -> str:
    """Notification snippet summarizing warnings and the targeted repair attempt."""
    lines = ["", "[PARTIEL] " + report.summary()]
    for target_name, outcome in repair_results.items():
        if "error" in outcome:
            lines.append(f"Réparation {target_name} échouée: {outcome['error']}")
        else:
            lines.append(
                f"Réparation {target_name}: {outcome['success']}/{outcome['total']} champion(s)"
            )
    return "\n".join(lines)


def run_pipeline(
    champions: Optional[List[str]] = None,
    include_matchups: bool = True,
    include_synergies: bool = True,
    workers: Optional[int] = None,
    patch: Optional[str] = None,
    recompute_only: bool = False,
    skip_completeness: bool = False,
    progress: Optional[Progress] = None,
    stop: Optional[threading.Event] = None,
) -> PipelineResult:
    """Scrape (optional) -> completeness gate -> scores -> bans -> db_meta.

    This is the single pipeline shared by ``scripts/update_all.py`` (CLI,
    full roster, scheduled) and the in-app menu (interactive, full roster or
    a restricted pool) — see SPEC-01 A2.

    Args:
        champions: Restrict the scrape to these champions (a "pool"). ``None``
            (default) refreshes the whole roster from the Riot API and runs
            the whole-database completeness gate. A restricted list scopes
            the scrape and skips that gate, since it would always fail
            against champions outside the pool.
        include_matchups: Scrape matchups.
        include_synergies: Scrape synergies.
        workers: Parallel Selenium workers (default: scraping_config).
        patch: LoLalytics patch parameter (default: config.CURRENT_PATCH).
        recompute_only: Skip scrape and completeness check; only recalculate
            scores/bans from data already in the database.
        skip_completeness: Skip the volumetric check (diagnostic only).
        progress: Callback d'événements de progression (SPEC-37), relayé au
            scrape ; une exception qu'il lève est ignorée.
        stop: Event d'arrêt (SPEC-37). Posé pendant le scrape, le run se
            termine en ``status="failed"`` (``error="Interrompu"``) et la base
            est restaurée depuis la sauvegarde pré-scrape.

    Returns:
        PipelineResult with the run's outcome. Never raises: failures are
        captured in ``status="failed"`` / ``error``.
    """
    log_file = _setup_logging()
    notifier = Notifier()
    resolved_patch = patch or config.CURRENT_PATCH
    # ELO choisi sur l'écran Données, lu par les URLs du scrape, de la découverte et de la réparation.
    config.LOLALYTICS_TIER = load_scrape_tier()

    logger.info("=" * 80)
    logger.info(
        "Pipeline starting — champions=%s, patch=%s, tier=%s, matchups=%s, synergies=%s, "
        "recompute_only=%s (log: %s)",
        "all" if champions is None else f"{len(champions)} (pool)",
        resolved_patch,
        config.LOLALYTICS_TIER,
        include_matchups,
        include_synergies,
        recompute_only,
        log_file,
    )
    start_time = datetime.now()

    # SPEC-37 §2 : un seul run à la fois (console ou client). Le verrou est
    # levé en dernier dans le finally ; un échec avant le try le lève ici.
    try:
        holder = _acquire_lock(LOCK_FILE)
    except OSError as e:
        logger.error("Verrou %s impossible à poser : %s", LOCK_FILE, e)
        return PipelineResult(status="failed", error=f"Verrou de mise à jour impossible : {e}")
    if holder is not None:
        logger.error("Mise à jour déjà en cours (PID %d), verrou %s", holder, LOCK_FILE)
        return PipelineResult(status="failed", error=f"Mise à jour déjà en cours (PID {holder})")
    try:
        db = Database(config.DATABASE_PATH)
        db.connect()
    except BaseException:
        _release_lock(LOCK_FILE)
        raise
    parser = None
    assistant = None
    stats = None
    completeness_report: Optional[CompletenessReport] = None
    repair_results: Dict[str, dict] = {}
    backup_path: Optional[Path] = None
    try:
        if recompute_only:
            logger.info("recompute-only: scrape and completeness check skipped")
        else:
            # ── 0. Pre-scrape backup (SPEC-01 A5) ────────────────────────────
            # scrape_all_multilane() DROPs matchups/synergies before ~45 min
            # of scraping; snapshot the file now so a crash or interruption
            # in that window restores instead of destroying the data (the
            # exact mechanism behind the 2026-06-01 incident: 40 753 -> 16 179
            # matchups).
            emit(progress, {"step": "preparation", "detail": "Sauvegarde"})
            backup_path = backup_database(config.DATABASE_PATH)

            # ── 1. Scrape (multi-lane, tagged) ───────────────────────────────
            parser = ParallelParser(
                max_workers=workers or scraping_config.DEFAULT_MAX_WORKERS,
                patch_version=resolved_patch,
                headless=scraping_config.HEADLESS,
            )
            stats = scrape_all_multilane(
                db,
                parser,
                normalize_champion_name_for_url,
                champions=champions,
                include_matchups=include_matchups,
                include_synergies=include_synergies,
                progress=progress,
                stop=stop,
            )
            parser.close()
            parser = None

            # ── Freshness metadata, written as soon as the scrape itself is
            # done — even if the completeness gate below fails (SPEC-01 A3).
            # Otherwise a blocked run leaves no trace that a scrape happened.
            cursor = db.connection.cursor()
            cursor.execute("SELECT COUNT(*) FROM matchups")
            matchups_count = cursor.fetchone()[0]
            cursor.execute("SELECT COUNT(*) FROM synergies")
            synergies_count = cursor.fetchone()[0]
            scrape_time_iso = datetime.now(timezone.utc).isoformat()
            db.set_meta("last_scrape_utc", scrape_time_iso)
            db.set_meta("last_update_utc", scrape_time_iso)  # compat: pre-A3 readers
            db.set_meta("last_update_patch", str(resolved_patch))
            db.set_meta("matchups_count", str(matchups_count))
            db.set_meta("synergies_count", str(synergies_count))
            lanes = {
                label: {
                    "success": r.get("success", 0),
                    "failed": r.get("failed", 0),
                    "total": r.get("total", 0),
                    "duration_s": round(r.get("duration", 0.0), 1),
                }
                for label, r in (stats["matchups"] or stats["synergies"]).items()
            }
            db.set_meta("last_scrape_lanes", json.dumps(lanes))

            # ── 2. Completeness gate (before recalculating anything) ────────
            if skip_completeness:
                logger.warning("Completeness check SKIPPED (--skip-completeness)")
            elif champions is not None:
                logger.info(
                    "Pool-scoped run (%d champion(s)): whole-roster completeness " "check skipped",
                    len(champions),
                )
            else:
                completeness_report = assert_completeness(db, include_synergies=include_synergies)

        # ── 3 & 4. Scores + ban recommendations (SQLite only) ───────────────
        from .assistant import Assistant

        emit(progress, {"step": "recalcul"})
        assistant = Assistant(Database(config.DATABASE_PATH), verbose=False)
        scores_count = assistant.calculate_global_scores()
        logger.info("champion_scores recalculated: %d (champion, lane) rows", scores_count)

        ban_results = assistant.precalculate_all_custom_pool_bans()
        logger.info(
            "pool_ban_recommendations recalculated: %d pools, %d recommendations",
            len(ban_results),
            sum(ban_results.values()),
        )
        assistant.close()
        assistant = None

        # SPEC-09 E4: written unconditionally right after the recompute that
        # actually happened, in BOTH paths — a full scrape also recalculates
        # champion_scores/pool_ban_recommendations (steps 3-4 above) but this
        # used to be written only under recompute_only, leaving the metadata
        # stuck on a stale date (observed: 2026-08-28 while the last scrape
        # was 2026-09-03 and bans had been recomputed 2026-09-04). No reader
        # depends on this key today (data_freshness.py reads last_scrape_utc
        # instead), so there was no user-visible impact yet — but the value
        # was wrong and would mislead the first screen that displays it.
        db.set_meta("last_recompute_utc", datetime.now(timezone.utc).isoformat())

        # SPEC-13 : le shrink des tables de paires se mesure sur les données,
        # pas dans config_constants.py — la variance du signal dépend de la
        # méta, donc le K aussi. Recalculé ici pour rester synchrone avec la
        # table qui vient d'être rafraîchie ; une table sans signal mesurable
        # laisse sa clé inchangée plutôt que d'écrire une valeur inventée.
        shrink_k = refresh_shrink_k(db)
        for table, value in shrink_k.items():
            logger.info("shrink K recalculé: %s -> %.0f", table, value)

        # ── 4b. Targeted repair for warning-only gaps (SPEC-01 A4) ──────────
        if completeness_report is not None and completeness_report.warnings:
            emit(progress, {"step": "reparation"})
            repair_results = _repair_incomplete_champions(
                db, completeness_report, resolved_patch, workers
            )
            # Re-grade after the repair: a successful one clears the warnings,
            # so the run is "ok" (2026-09-24: Ahri repaired 1/1, run stuck "partial").
            completeness_report = check_completeness(db, include_synergies=include_synergies)

        # ── 4c. Ordre de pick conseillé (SPEC-53 §4.1) ──────────────────────
        # Après la réparation : les matrices lues ici sont les données définitives.
        # Best-effort : une exception ne fait pas échouer le pipeline et n'écrit pas la clé.
        try:
            blindability = compute_blindability(db.connection)
            line = pick_order(blindability["matchups"], blindability["synergies"])
            if line:
                db.set_meta(PICK_ORDER_META_KEY, to_meta(line))
                logger.info("pick_order recalculé: %d picks", len(line))
        except Exception as e:  # pylint: disable=broad-exception-caught
            logger.warning("pick_order non recalculé: %s", e)

        # ── 4d. Indices mesurés par poste (SPEC-58 §4.3) ─────────────────────
        # Best-effort comme 4c : crawl.db absent, étape sautée ; une exception n'écrit pas la clé.
        try:
            indices = compute_lane_indices(crawl_db_path())
            db.set_meta(LANE_INDICES_META_KEY, json.dumps(indices))
            logger.info(
                "lane_indices recalculé: %d parties top, gain cs_5 top %+.1f %%",
                indices["games"]["top"],
                indices["gain"]["top"]["cs_5"] * 100,
            )
        except FileNotFoundError as e:
            logger.info("lane_indices non recalculé: %s", e)
        except Exception as e:  # pylint: disable=broad-exception-caught
            logger.warning("lane_indices non recalculé: %s", e)

        # ── 5. Freshness metadata ────────────────────────────────────────────
        if recompute_only:
            cursor = db.connection.cursor()
            cursor.execute("SELECT COUNT(*) FROM matchups")
            matchups_count = cursor.fetchone()[0]
            cursor.execute("SELECT COUNT(*) FROM synergies")
            synergies_count = cursor.fetchone()[0]
            db.set_meta("last_update_patch", str(resolved_patch))
            db.set_meta("matchups_count", str(matchups_count))
            db.set_meta("synergies_count", str(synergies_count))
        else:
            # matchups_count/synergies_count/last_scrape_utc were already
            # written right after the scrape, above.
            is_partial = completeness_report is not None and bool(completeness_report.warnings)
            db.set_meta("last_scrape_status", "partial" if is_partial else "ok")
            if not is_partial:
                # Only a run with no completeness warnings counts as "fully
                # successful" (SPEC-01 A4) — a partial run did complete, but
                # last_full_success_utc must stay reserved for a clean run.
                db.set_meta("last_full_success_utc", datetime.now(timezone.utc).isoformat())

        # ── 6. Success/partial notification ──────────────────────────────────
        duration_min = (datetime.now() - start_time).total_seconds() / 60
        if recompute_only:
            report = _format_recompute_report(scores_count, ban_results, duration_min)
            status = "ok"
        else:
            report = _format_report(stats, scores_count, ban_results, duration_min)
            if completeness_report is not None and completeness_report.warnings:
                status = "partial"
                report += "\n" + _format_partial_summary(completeness_report, repair_results)
            else:
                status = "ok"
        logger.info("Pipeline completed with status=%s in %.1f min", status, duration_min)
        logger.info("\n%s", report)
        notifier.notify_success(
            "LeagueStats — BD mise à jour" + (" (partiel)" if status == "partial" else ""),
            report,
        )

        # ── 7. Backup retention (SPEC-01 A5) ─────────────────────────────────
        # A successful ("ok" or "partial") run keeps its pre-scrape backup —
        # only purge old ones beyond the retention window.
        if backup_path is not None:
            purge_old_backups(config.DATABASE_PATH, data_quality_config.BACKUP_RETENTION)

        logger.info("=" * 80)

        return PipelineResult(
            status=status,
            scores_count=scores_count,
            ban_results=ban_results,
            scrape_stats=stats,
            matchups_count=matchups_count,
            synergies_count=synergies_count,
            duration_min=duration_min,
            report=report,
            completeness_warnings=list(completeness_report.warnings) if completeness_report else [],
        )

    except DataCompletenessError as e:
        logger.error("COMPLETENESS CHECK FAILED:\n%s", e)
        if not recompute_only:
            db.set_meta("last_scrape_status", "failed")
        restore_note = ""
        if backup_path is not None:
            restore_database(backup_path, config.DATABASE_PATH)
            restore_note = f"\nBase restaurée depuis {backup_path.name} (SPEC-01 A5)."
        notifier.notify_failure(
            "LeagueStats — Données incomplètes",
            f"Le scrape a terminé mais la volumétrie est insuffisante.\n{e}\n"
            f"Voir {log_file} et docs/runbook_scraping.md{restore_note}",
        )
        return PipelineResult(status="failed", error=str(e))

    except (KeyboardInterrupt, PipelineCancelled) as e:
        # Ctrl+C mid-scrape is the scenario A5 exists for: the tables have
        # already been dropped, restore what backup_database() saved before
        # that instead of leaving the base half-scraped (SPEC-01 A5). An
        # arrêt demandé (SPEC-37, fermeture du client) takes the same path.
        cancelled = isinstance(e, PipelineCancelled)
        if cancelled:
            logger.error("Pipeline interrompu (arrêt demandé)")
            reason = "Pipeline interrompu (arrêt demandé)"
        else:
            logger.error("Pipeline interrupted by user (Ctrl+C)")
            reason = "Pipeline interrompu par l'utilisateur (Ctrl+C)"
        restore_note = ""
        if backup_path is not None:
            restore_database(backup_path, config.DATABASE_PATH)
            restore_note = f"\nBase restaurée depuis {backup_path.name} (SPEC-01 A5)."
        elif not recompute_only and stats is not None:
            db.set_meta("last_scrape_status", "failed")
        notifier.notify_failure(
            "LeagueStats — Interrompu",
            f"{reason}.\nVoir {log_file}{restore_note}",
        )
        if cancelled:
            return PipelineResult(status="failed", error="Interrompu")
        return PipelineResult(status="failed", error="Interrupted by user (KeyboardInterrupt)")

    except Exception as e:
        logger.error("Pipeline FAILED: %s", e)
        logger.error(traceback.format_exc())
        if not recompute_only and stats is not None:
            db.set_meta("last_scrape_status", "failed")
        restore_note = ""
        if backup_path is not None:
            restore_database(backup_path, config.DATABASE_PATH)
            restore_note = f"\nBase restaurée depuis {backup_path.name} (SPEC-01 A5)."
        notifier.notify_failure(
            "LeagueStats — Échec mise à jour",
            f"{type(e).__name__}: {e}\nVoir {log_file}{restore_note}",
        )
        return PipelineResult(status="failed", error=f"{type(e).__name__}: {e}")

    finally:
        for resource, label in ((parser, "parser"), (assistant, "assistant"), (db, "db")):
            if resource is not None:
                try:
                    resource.close()
                except Exception as e:
                    logger.warning("Cleanup of %s failed: %s", label, e)
        _release_lock(LOCK_FILE)
