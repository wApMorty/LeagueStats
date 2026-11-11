"""Accueil du coaching (SPEC-21 §4.4, §4.10, tâche 71 ; SPEC-57 §4.7, tâche 289) : le rang, l'écran
Résultats (session, dernières parties, tableaux, adhérence au conseil), puis les axes de travail.

Lecture de la base seulement ; fixer ou clore un axe passe par `goals.set_goal` et
`CoachingRepository.set_goal_status` sur la connexion d'écriture de `db.writable()` (route de
`app.py`). Les axes forment un fragment à part (`axes_view`) que le client recharge après chaque écriture.
"""

from datetime import datetime
from typing import Dict, List, Optional, Sequence, Tuple

from markupsafe import Markup

from ..coaching.goals import Proposal, next_proposal
from ..coaching.grid import GRID
from ..coaching.metrics import METRICS, format_value
from ..coaching.results import adherence, by_duration, by_gold, by_session_rank, current_session
from ..config_client import client_config
from ..config_constants import coaching_config
from ..repositories.coaching import CoachingRepository
from ..repositories.meta import db_revision, revision_alert
from .charts import SparkLine, sparkline
from .data import ago, default_role, parse_utc, plural, rank_view, scale_of
from .draft_view import ROLE_LABELS, Champions, signed
from .review import clock

# Taux de victoires d'une case affiché à partir de ce nombre de parties, « — » en dessous : la
# convention de `trends()` (deux moitiés de `MIN_TREND_SAMPLE` parties).
RESULTS_MIN_RATE_GAMES = 2 * coaching_config.MIN_TREND_SAMPLE

GOAL_HUES = (290, 230)  # violet puis bleu : un axe par couleur
ORIGINS = ("proposed", "player")
REFERENCES = ("norm", "objective")
ORIGIN_LABELS = {"proposed": "proposé par le coach", "player": "fixé par toi"}


def main_role(repo: CoachingRepository) -> Optional[str]:
    """Le poste le plus joué parmi les parties analysées, None sans partie analysée."""
    roles = repo.player_roles()
    return default_role(roles) if roles else None


def _goal_card(repo: CoachingRepository, goal: dict, index: int) -> dict:
    metric = METRICS[goal["metric"]]
    verdicts = repo.verdicts(
        goal["id"], coaching_config.GOAL_WINDOW
    )  # du plus récent au plus ancien
    judged = len(repo.verdicts(goal["id"], 10**6))
    marks = [bool(v) for v in reversed(verdicts)]
    marks += [None] * (coaching_config.GOAL_WINDOW - len(marks))  # pas encore jugées
    held = sum(verdicts)
    return {
        "id": goal["id"],
        "kind": "goal",
        "hue": GOAL_HUES[index % len(GOAL_HUES)],
        "tag": f"Axe {index + 1} · {ORIGIN_LABELS.get(goal['origin'], goal['origin'])}",
        "label": metric.label,
        "role": ROLE_LABELS.get(goal["role"], goal["role"]),
        "target": (
            "objectif OneTricks de ton champion"
            if goal["reference"] == "objective"
            else f"{'≥' if metric.sense > 0 else '≤'} {format_value(goal['metric'], goal['target'])}"
        ),
        "marks": marks,
        "hold": (
            f"Tenu {held} fois sur les {len(verdicts)} dernières · acquis à "
            f"{coaching_config.GOAL_HOLD} sur {coaching_config.GOAL_WINDOW}"
            if verdicts
            else "Pas encore jugé : le verdict tombe après ta prochaine partie à ce poste"
        ),
        "since": f"Actif depuis {plural(judged, 'partie')}" if judged else "Fixé, pas encore jugé",
    }


def _proposal_text(proposal: Proposal) -> str:
    label = METRICS[proposal.metric].label
    if proposal.net:
        return f"Le coach propose « {label} », ton schéma négatif le plus net."
    above = ", au-dessus de l'objectif : ta marge la plus faible" if proposal.gap >= 0 else ""
    return (
        f"Le coach propose « {label} » : {signed(proposal.gap, 2)} σ face à l'objectif OneTricks "
        f"sur tes {coaching_config.RECURRENCE_WINDOW} dernières parties{above}. "
        "Pas un défaut avéré."
    )


def axes_view(repo: CoachingRepository, notice: Optional[str] = None) -> dict:
    """Les places d'axe : les axes actifs, puis les places libres avec la proposition du coach.

    `notice` : le message de la dernière écriture (« déjà un axe actif »…), affiché au-dessus.
    """
    role = main_role(repo)
    goals = repo.goals()
    cards: List[dict] = [_goal_card(repo, goal, i) for i, goal in enumerate(goals)]
    taken = {goal["metric"] for goal in goals}
    proposal = next_proposal(repo, role) if role else None
    options = [
        {"metric": m, "label": METRICS[m].label}
        for m in (GRID[role] if role else ())
        if m not in taken
    ]
    for slot in range(len(goals), coaching_config.MAX_ACTIVE_GOALS):
        first = slot == len(goals)
        cards.append(
            {
                "kind": "free",
                "hue": GOAL_HUES[slot % len(GOAL_HUES)],
                "proposal": (
                    {
                        "metric": proposal.metric,
                        "reference": proposal.reference,
                        "text": _proposal_text(proposal),
                    }
                    if proposal and first
                    else None
                ),
            }
        )
    active = len(goals)
    return {
        "role": role,
        "role_label": ROLE_LABELS.get(role),
        "cards": cards,
        "options": options,
        "note": (
            f"{plural(active, 'axe')} actif{'s' if active > 1 else ''} sur "
            f"{coaching_config.MAX_ACTIVE_GOALS}"
            + (
                " · clos-en un pour en fixer un autre"
                if active >= coaching_config.MAX_ACTIVE_GOALS
                else ""
            )
        ),
        "notice": notice,
        "minimum": coaching_config.MIN_TREND_SAMPLE,
    }


def _rank_card(history: List[dict]) -> Optional[dict]:
    """La carte de rang de la colonne : la file solo/duo, à défaut la flexible ; None sans photo."""
    view = rank_view(history)
    card = next((c for c in view["cards"] if not c["empty"]), None)
    if card is None:
        return None
    photos = [s for s in history if s["queue"] == card["key"]]
    since = parse_utc(photos[-1]["captured"])
    recent = [
        scale_of(p)
        for p in photos
        if (since - parse_utc(p["captured"])).days < client_config.RANK_DELTA_DAYS
    ]
    spark = (
        Markup(
            sparkline(
                [SparkLine(recent, color="oklch(0.8 0.1 165)", width=1.8)],
                size=client_config.RANK_SPARK_SIZE,
                uid="spark-accueil",
                title=f"Rang sur {client_config.RANK_DELTA_DAYS} jours",
                trace_ms=1800,
                delay_ms=500,
            )
        )
        if len(recent) >= client_config.RANK_MIN_PHOTOS
        else None
    )
    return {**card, "spark": spark}


def _cell(label: str, games: int, wins: int) -> dict:
    """Une ligne de tableau : bilan victoires–défaites, taux de victoires de la ligne (« — » sous
    `RESULTS_MIN_RATE_GAMES` parties) et part des victoires pour la barre (0 sans partie)."""
    losses = games - wins
    reliable = games >= RESULTS_MIN_RATE_GAMES
    rate = round(100 * wins / games) if games else 0
    hint = f"{plural(games, 'partie')} : {wins} V, {losses} D"
    if not reliable:
        hint += f" · taux affiché à partir de {RESULTS_MIN_RATE_GAMES} parties"
    return {
        "label": label,
        "games": games,
        "record": f"{wins}–{losses}",
        "rate": f"{rate} %" if reliable else "—",
        "win_pct": rate,
        "reliable": reliable,
        "hint": hint,
    }


def _table(title: str, rows: Sequence[Tuple[str, int, int]]) -> dict:
    """Un tableau de l'écran Résultats : une ligne par case, chacune avec son propre bilan (les taux
    ne se somment pas : chacun est celui de sa ligne)."""
    return {"title": title, "rows": [_cell(label, games, wins) for label, games, wins in rows]}


def _session_text(games: List[dict], now: datetime) -> str:
    """La session en cours : ses parties et ses V/D, ou l'absence de session."""
    session = current_session(games, now, coaching_config.RESULTS_SESSION_GAP_MIN)
    if not session["games"]:
        return "Pas de session en cours"
    return (
        f"Session en cours : {plural(session['games'], 'partie')} · {session['wins']} V · "
        f"{session['losses']} D"
    )


def _adherence_table(games: List[dict]) -> dict:
    """Le quatrième tableau : parties où le conseil n° 1 a été suivi, et celles où il ne l'a pas
    été (même forme que les trois autres, pour tenir sur la même rangée)."""
    (followed, followed_wins), (others, others_wins) = adherence(games)
    return _table(
        "Conseil n° 1", [("Suivi", followed, followed_wins), ("Non suivi", others, others_wins)]
    )


def _last_games(games: List[dict], champions: Champions) -> dict:
    """Les `RESULTS_LAST_GAMES` dernières parties, la plus récente d'abord : champion, issue, durée."""
    recent = games[::-1][: coaching_config.RESULTS_LAST_GAMES]
    wins = sum(1 for g in recent if g["win"])
    return {
        "title": (
            f"{plural(len(recent), 'dernière')} parties · {wins} V · {len(recent) - wins} D"
            if recent
            else "Aucune partie"
        ),
        "games": [
            {
                "href": f"/parties/{g['game_id']}",
                "champion": champions.name(g["champion_id"]),
                "portrait": champions.image(g["champion_id"]),
                "win": g["win"],
                "outcome": "Victoire" if g["win"] else "Défaite",
                "duration": clock(g["duration_s"] or 0),
            }
            for g in recent
        ],
    }


def _results_view(games: List[dict], champions: Champions, now: datetime) -> dict:
    """L'écran Résultats du compte : session, dernières parties, trois tableaux, adhérence."""
    return {
        "session": _session_text(games, now),
        "last": _last_games(games, champions),
        "tables": [
            _table("Or à 15 min", by_gold(games)),
            _table("Durée", by_duration(games)),
            _table("Rang en session", by_session_rank(games)),
        ],
        "adherence": _adherence_table(games),
        "rate_min": RESULTS_MIN_RATE_GAMES,
    }


def home_view(
    repo: CoachingRepository,
    champions: Champions,
    now: datetime,
    notice: Optional[str] = None,
) -> dict:
    """L'accueil du coaching du compte du dépôt : rang, Résultats, puis axes. La carte Rang est la
    sienne (sinon celle de la dernière photo)."""
    role = main_role(repo)
    count, latest = repo.capture_stats()
    history = repo.rank_history(repo.account or repo.rank_account())
    games = repo.result_games(coaching_config.RESULTS_QUEUE_IDS)
    alert = revision_alert(db_revision(repo.db))  # SPEC-57 §4.4 : même texte que le démarrage
    status = (
        f"{plural(count, 'partie')} capturée{'s' if count > 1 else ''} · dernière "
        f"{ago(parse_utc(latest), now)}"
        if count
        else "Aucune partie capturée"
    )
    return {
        "kicker": f"Coaching · rôle principal {ROLE_LABELS[role]}" if role else "Coaching",
        "status": f"{status} · {alert.removeprefix('[ALERTE] ')}" if alert else status,
        "fresh": bool(count),
        "rank": _rank_card(history),
        **_results_view(games, champions, now),
        "axes": axes_view(repo, notice),
    }


def empty_home() -> Dict[str, object]:
    """L'accueil d'une base non migrée : aucune table, rien à lire. Mêmes clés que `home_view`."""
    return {
        "kicker": "Coaching",
        "status": "Base non migrée : lance `python -m alembic upgrade head`",
        "fresh": False,
        "rank": None,
        "session": "Pas de session en cours",
        "last": {"games": [], "title": "Aucune partie"},
        "tables": [],
        "adherence": None,
        "rate_min": RESULTS_MIN_RATE_GAMES,
        "axes": None,
    }
