"""Sonde `client_data` : l'écran Données du client (SPEC-68 §4, tâche 368 b).

`donnees_view` de `src/client/donnees.py` sur un état de run et un dernier passage écrits dans l'entrée,
à un instant fixe : au repos, en préparation, en cours (avec échecs, sans estimation), en recalcul, terminé
`ok`, `partial` et `failed`, jamais scrapé, pendant une draft ou une partie, avec un autre ELO. Aucune
lecture de `data/`. Un cas = une vue : l'entrée donne `snapshot` (la sortie de `UpdateJob.snapshot()`),
`last` (ce que le Python lit dans `db_meta` : fin du dernier scrape, statut, volumes, postes), la famille
de phase du client, l'instant et l'ELO choisi ; la sortie est la vue de `ls_domain::view::DataView`.

Le Python dit « Préparation : <détail> » ; le Rust ne connaît que deux détails (`champions`, `postes`), que
les cas reprennent à la lettre. Les postes de `last` suivent l'ordre des postes : le Rust ne les range pas
autrement. `rust/crates/ls-app/tests/parity_data.rs` rejoue les cas.

`data_json` ajoute à la vue du Python `tier` et `tiers` (ajoutés par la route `/donnees`) : c'est la forme
de `DataView`, et celle des données `demo/` (tâche 368 b) que `demo_views.py` tire du Python.
"""

from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Iterable, Optional

from src.client.db import read_only
from src.client.donnees import donnees_view, last_scrape_lanes
from src.config_client import client_config
from src.data_freshness import FreshnessInfo, get_freshness_info
from src.user_prefs import load_scrape_tier

FORMAT = "%Y-%m-%d %H:%M:%S"
NOW = "2026-12-12 15:00:00"
FINISHED = "2026-12-09 09:30:00"

LANES_OK = {
    "top": {"success": 85, "failed": 0, "total": 85, "duration_s": 908.4},
    "jungle": {"success": 69, "failed": 2, "total": 71, "duration_s": 150.0},
    "middle": {"success": 74, "failed": 0, "total": 74, "duration_s": 90.0},
    "bottom": {"success": 44, "failed": 1, "total": 45, "duration_s": 29.0},
    "support": {"success": 60, "failed": 0, "total": 60, "duration_s": 3600.0},
}


def snapshot(
    state: str = "idle",
    step: str = "idle",
    detail: str = "",
    lanes: Iterable[dict[str, Any]] = (),
    elapsed_s: float = 0.0,
    eta_s: Optional[float] = None,
    error: Optional[str] = None,
) -> dict[str, Any]:
    """Un état de run, de la forme de `UpdateJob.snapshot()`."""
    return {
        "state": state,
        "step": step,
        "detail": detail,
        "lanes": list(lanes),
        "started_at": 0.0,
        "elapsed_s": elapsed_s,
        "eta_s": eta_s,
        "error": error,
        "report": "",
    }


def lane(name: str, done: int, total: int, failed: int = 0, current: Iterable[str] = ()) -> dict:
    """La progression d'un poste ; `current` est trié, comme le fait `snapshot()`."""
    return {
        "lane": name,
        "done": done,
        "total": total,
        "failed": failed,
        "current": sorted(current),
    }


def data_json(view: dict[str, Any], tier: str) -> dict[str, Any]:
    """La vue telle que Rust la porte : `tier` et `tiers` de la route `/donnees` en plus."""
    return {
        **view,
        "tier": tier,
        "tiers": [list(item) for item in client_config.SCRAPE_TIERS.items()],
    }


def view_of(
    state: dict[str, Any],
    last: dict[str, Any],
    phase: str,
    now: str,
    tier: str = "master_plus",
) -> dict[str, Any]:
    """`donnees_view` sur les valeurs de l'entrée (le dernier passage vient de `last`)."""

    def utc(text: str) -> datetime:
        return datetime.strptime(text, FORMAT).replace(tzinfo=timezone.utc)

    freshness = FreshnessInfo(
        last_update=utc(last["finished"]) if last["finished"] else None,
        source="db_meta" if last["finished"] else "unknown",
        matchups_count=last["matchups"],
        synergies_count=last["synergies"],
        scrape_status=last["status"],
    )
    return data_json(donnees_view(state, freshness, last["lanes"], phase, utc(now)), tier)


def _last(status: str = "ok", lanes: Optional[dict] = None) -> dict[str, Any]:
    """Un dernier passage réussi, trois jours avant l'instant des cas."""
    return {
        "finished": FINISHED,
        "status": status,
        "matchups": 57153,
        "synergies": 49383,
        "lanes": LANES_OK if lanes is None else lanes,
    }


NEVER = {"finished": None, "status": None, "matchups": 0, "synergies": 0, "lanes": {}}
PLAN = [
    lane("top", 38, 85, 1, ["Ahri", "Aatrox"]),
    lane("jungle", 3, 71, 2, ["Elise"]),
    lane("middle", 0, 74),
]


def cases(_conn: object) -> Iterable[tuple[Any, ...]]:
    """Sonde `client_data` : voir l'en-tête du fichier."""
    scenarios: list[dict[str, Any]] = [
        {"name": "repos", "snapshot": snapshot(), "last": _last()},
        {"name": "jamais_scrape", "snapshot": snapshot(), "last": NEVER},
        {
            "name": "preparation_champions",
            "snapshot": snapshot("running", "preparation", "champions", elapsed_s=20.0),
            "last": _last(),
        },
        {
            "name": "preparation_postes",
            "snapshot": snapshot("running", "preparation", "postes", elapsed_s=75.0),
            "last": _last(),
        },
        {
            "name": "en_cours_avec_echecs",
            "snapshot": snapshot("running", "start", lanes=PLAN, elapsed_s=700.0, eta_s=1290.0),
            "last": _last("partial"),
        },
        {
            "name": "en_cours_sans_estimation",
            "snapshot": snapshot("running", "plan", lanes=PLAN[:1], elapsed_s=12.0),
            "last": _last(),
        },
        {
            "name": "recalcul",
            "snapshot": snapshot(
                "running",
                "recalcul",
                lanes=[lane("top", 85, 85), lane("middle", 74, 74, 3)],
                elapsed_s=1500.0,
            ),
            "last": _last(),
        },
        {
            "name": "termine_ok",
            "snapshot": snapshot("ok", "recalcul", lanes=PLAN[:1], elapsed_s=1450.0),
            "last": _last(),
        },
        {
            "name": "termine_partiel",
            "snapshot": snapshot("partial", "recalcul", lanes=PLAN[:2], elapsed_s=2.0),
            "last": _last("partial"),
        },
        {
            "name": "echec_arret",
            "snapshot": snapshot(
                "failed", "start", lanes=PLAN, elapsed_s=330.0, error="arrêt demandé"
            ),
            "last": _last(),
        },
        {
            "name": "echec_sans_motif",
            "snapshot": snapshot("failed", "plan", lanes=PLAN, elapsed_s=330.0),
            "last": NEVER,
        },
        {"name": "pendant_une_draft", "snapshot": snapshot(), "last": _last(), "phase": "draft"},
        {"name": "pendant_une_partie", "snapshot": snapshot(), "last": _last(), "phase": "game"},
        {
            "name": "autre_elo",
            "snapshot": snapshot(),
            "last": _last(),
            "tier": "diamond_plus",
        },
        {
            "name": "pendant_un_run_en_draft",
            "snapshot": snapshot("running", "start", lanes=PLAN[:1], elapsed_s=100.0),
            "last": _last(),
            "phase": "draft",
        },
    ]
    for scenario in scenarios:
        phase = scenario.get("phase", "idle")
        tier = scenario.get("tier", "master_plus")
        case_input = {
            "name": scenario["name"],
            "snapshot": scenario["snapshot"],
            "last": scenario["last"],
            "phase": phase,
            "now": NOW,
            "tier": tier,
        }
        yield case_input, view_of(scenario["snapshot"], scenario["last"], phase, NOW, tier)


# Les scènes de la démo (`demo_views.py`) : l'état du run que montre chacune. Le dernier passage est celui
# de `db_meta` dans la copie de `parity.db`.
DEMO_RUNS = {
    "donnees": snapshot(),
    "donnees-en-cours": snapshot("running", "start", lanes=PLAN, elapsed_s=700.0, eta_s=1290.0),
}


class StubJob:
    """Remplace `UpdateJob` dans la démo servie par le Python : un état figé, aucun lancement."""

    def __init__(self, state: dict[str, Any]) -> None:
        self._state = state

    @property
    def running(self) -> bool:
        """Le run figé tourne-t-il ?"""
        return self._state["state"] == "running"

    def snapshot(self) -> dict[str, Any]:
        """L'état figé."""
        return self._state

    def start(self) -> Optional[str]:
        """Refuse tout lancement."""
        return "Démo : aucune mise à jour"

    def cancel(self, _timeout: float) -> bool:
        """Rien à arrêter."""
        return True


def demo_commands(scene: str, database: Path, now: str) -> dict[str, Any]:
    """Les commandes de la scène : `donnees_view` sur la base de la démo, comme la route `/donnees`."""
    with read_only(str(database)) as db:
        lanes = last_scrape_lanes(db.connection)
    when = datetime.strptime(now, FORMAT).replace(tzinfo=timezone.utc)
    view = donnees_view(DEMO_RUNS[scene], get_freshness_info(str(database)), lanes, "idle", when)
    return {"data_status": data_json(view, load_scrape_tier())}
