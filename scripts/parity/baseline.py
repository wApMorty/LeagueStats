"""Mesures de référence de la migration Rust (SPEC-61 §4.7) : chronos du monitor en Markdown.

Lit en lecture seule `logs/draft_monitor_ticks.log*` (écrit par `src/draft/tick_timer.py`) et
imprime un tableau Markdown : nombre de drafts, délai « draft vue », tours lents par phase, et
pour chaque étape son nombre d'apparitions, sa médiane et son max. Les chronos manuels (démarrage,
pipeline) sont ajoutés à la main dans `docs/migration/BASELINE.md`.
"""

import re
import statistics
import sys
from collections import Counter
from pathlib import Path
from typing import Any, Dict, Iterable, List, Optional

LOG_DIR = Path(__file__).resolve().parents[2] / "logs"
LOG_GLOB = "draft_monitor_ticks.log*"

_NUM = r"\d+(?:\.\d+)?"
# Phase vide (`phase=`) quand le client ne répond pas ; aucun ` | ` quand aucune étape n'est lente.
_TOUR_RE = re.compile(rf"tour (?P<total>{_NUM}) s phase=(?P<phase>\S*)(?: \| (?P<steps>.*))?$")
EMPTY_PHASE = "(vide)"
_DRAFT_RE = re.compile(rf"draft vue (?P<wait>{_NUM}) s après l'entrée en champ select")
_STEP_RE = re.compile(rf"^(?P<name>\S+) (?P<dur>{_NUM})$")


def parse(lines: Iterable[str]) -> Dict[str, Any]:
    """Extrait les délais de draft, les tours lents par phase et les durées par étape.

    Accepte les deux formes de ligne (tour lent, draft vue), avec ou sans horodatage en tête ;
    toute autre ligne est ignorée."""
    draft_waits: List[float] = []
    slow_by_phase: Counter = Counter()
    steps: Dict[str, List[float]] = {}
    for raw in lines:
        line = raw.rstrip("\r\n")
        draft = _DRAFT_RE.search(line)
        if draft:
            draft_waits.append(float(draft.group("wait")))
            continue
        tour = _TOUR_RE.search(line)
        if not tour:
            continue
        slow_by_phase[tour.group("phase") or EMPTY_PHASE] += 1
        for part in (tour.group("steps") or "").split(" | "):
            step = _STEP_RE.match(part.strip())
            if step:
                steps.setdefault(step.group("name"), []).append(float(step.group("dur")))
    return {"draft_waits": draft_waits, "slow_by_phase": slow_by_phase, "steps": steps}


def _p90(values: List[float]) -> float:
    """90e centile ; une seule valeur renvoie cette valeur (quantiles exige deux points)."""
    if len(values) < 2:
        return values[0]
    return statistics.quantiles(values, n=10)[8]


def _table(headers: List[str], rows: List[List[str]]) -> List[str]:
    """Tableau Markdown à partir d'en-têtes et de lignes déjà formatées."""
    out = [
        "| " + " | ".join(headers) + " |",
        "|" + "|".join("---" for _ in headers) + "|",
    ]
    out += ["| " + " | ".join(row) + " |" for row in rows]
    return out


def render(data: Dict[str, Any], log_files: Optional[List[str]] = None) -> str:
    """Tableau Markdown des mesures extraites par `parse`."""
    waits: List[float] = data["draft_waits"]
    slow: Counter = data["slow_by_phase"]
    steps: Dict[str, List[float]] = data["steps"]
    out: List[str] = []
    if log_files is not None:
        out += [f"Fichiers lus : {', '.join(log_files)}", ""]
    if waits:
        out += _table(
            ["Drafts", "Médiane (s)", "p90 (s)", "Max (s)"],
            [
                [
                    str(len(waits)),
                    f"{statistics.median(waits):.2f}",
                    f"{_p90(waits):.2f}",
                    f"{max(waits):.2f}",
                ]
            ],
        )
    else:
        out.append("Aucune ligne « draft vue ».")
    out.append("")
    out += _table(
        ["Phase", "Tours lents"],
        [[phase, str(count)] for phase, count in sorted(slow.items())] or [["-", "0"]],
    )
    out.append("")
    out += _table(
        ["Étape", "Apparitions", "Médiane (s)", "Max (s)"],
        [
            [name, str(len(durs)), f"{statistics.median(durs):.2f}", f"{max(durs):.2f}"]
            for name, durs in sorted(steps.items())
        ]
        or [["-", "0", "-", "-"]],
    )
    return "\n".join(out)


FIXTURES = Path(__file__).resolve().parents[2] / "tests" / "fixtures" / "parity"
# Draft du bench de la phase 3 (SPEC-64 §4.8), même liste que `rust/crates/ls-model/tests/bench.rs`.
BENCH_ALLIES = [
    ("Aatrox", "top"),
    ("Vi", "jungle"),
    ("Ahri", "middle"),
    ("Jinx", "bottom"),
    ("Thresh", "support"),
]
BENCH_ENEMIES = [
    ("Darius", "top"),
    ("Graves", "jungle"),
    ("Yasuo", "middle"),
    ("Ezreal", "bottom"),
    ("Lulu", "support"),
]
LOAD_RUNS, EVAL_RUNS = 5, 1000


def model_timings() -> Dict[str, Any]:
    """Chronos du modèle sur les fixtures de parité (lecture seule) : chargement de l'évaluateur,
    évaluation d'une draft complète (médianes, en s) et entraînement sur `crawl_parity.db`."""
    import contextlib
    import io
    import sqlite3
    import time

    from scripts.parity.dump import _memory_database
    from src.analysis.game_eval import GameEvaluator
    from src.config_constants import scraping_config
    from src.winprob import train

    source = sqlite3.connect(f"file:{(FIXTURES / 'parity.db').as_posix()}?mode=ro", uri=True)
    db = _memory_database(source)
    loads = []
    for _ in range(LOAD_RUNS):
        start = time.perf_counter()
        evaluator = GameEvaluator(db)
        evaluator.warm(scraping_config.LANES)
        loads.append(time.perf_counter() - start)
    evals, logit = [], 0.0
    for _ in range(EVAL_RUNS):
        start = time.perf_counter()
        logit = evaluator.team_logit(BENCH_ALLIES, BENCH_ENEMIES)
        evals.append(time.perf_counter() - start)
    start = time.perf_counter()
    with contextlib.redirect_stdout(io.StringIO()):
        train.report(FIXTURES / "crawl_parity.db")
    training = time.perf_counter() - start
    return {
        "load_s": statistics.median(loads),
        "eval_s": statistics.median(evals),
        "logit": logit,
        "train_s": training,
    }


def main() -> int:
    """Lit les journaux du monitor (lecture seule) et imprime le tableau Markdown ; avec `--model`,
    imprime les chronos du modèle (SPEC-64 §4.8)."""
    if "--model" in sys.argv[1:]:
        t = model_timings()
        print(f"[DATA] chargement de l'évaluateur : {t['load_s'] * 1000:.1f} ms")
        print(f"[DATA] évaluation d'une draft : {t['eval_s'] * 1e6:.1f} µs, logit {t['logit']:.6f}")
        print(f"[DATA] entraînement sur crawl_parity.db : {t['train_s']:.1f} s")
        return 0
    files = sorted(LOG_DIR.glob(LOG_GLOB)) if LOG_DIR.is_dir() else []
    if not files:
        print(f"[ERREUR] Aucun fichier {LOG_GLOB} dans {LOG_DIR}")
        return 1
    lines: List[str] = []
    for path in files:
        with path.open(encoding="utf-8", errors="replace") as handle:
            lines.extend(handle.readlines())
    print(render(parse(lines), [path.name for path in files]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
