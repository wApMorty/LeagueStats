"""Écran Plans de jeu du client (SPEC-58 §4.5, tâche 293) : fiches par champion et par matchup.

`plan_view` est une vue pure, réutilisée par la draft (tâche 294) et l'écran En partie (tâche 295).
Les routes lisent et écrivent la base par `read_only` / `writable` ; une table absente (base en retard
sur le code) donne un message, jamais une erreur. `render` et `form_fields` viennent de `app.state`
(définis par `create_app`).
"""

import sqlite3
from html import escape
from typing import Any, Dict, List, Mapping, Optional, Sequence

import anyio
from fastapi import APIRouter, Request
from fastapi.responses import HTMLResponse

from ..analysis.lane_indices import expected, load_indices
from ..config_constants import game_plan_config, scraping_config
from ..repositories.game_plans import (
    FIELDS,
    PRIO_LABELS,
    PRIOS,
    WAVE_LABELS,
    WAVE_PLANS,
    GamePlan,
    champion_id,
    delete_plan,
    get_plan,
    list_plans,
    resolve,
    save_plan,
)
from ..user_prefs import load_meta_lane
from ..utils.display import format_games_count
from .db import read_only, writable
from .draft_view import fr, signed
from .pools import ROLE_LABELS, role_pool

router = APIRouter()

# Textes d'interface (pas des réglages) : libellés des rubriques, options des selects, message de base en retard.
STALE_NOTICE = "Base en retard : python -m alembic upgrade head"
RUBRIC_LABELS: Dict[str, str] = {
    "identity": "Identité et repères",
    "power_spikes": "Pics de puissance",
    "prio_1": "Prio niveau 1",
    "prio_2": "Prio niveau 2",
    "prio_3": "Prio niveau 3",
    "prio_note": "Note de prio",
    "wave_plan": "Plan de vagues",
    "wave_note": "Note de vagues",
    "threats": "Menaces et fenêtres",
    "mid_game": "Mid game",
    "source": "Source",
}
PRIO_FIELDS = ("prio_1", "prio_2", "prio_3")
PRIO_OPTIONS = [("", "—")] + [(prio, PRIO_LABELS[prio]) for prio in PRIOS]
WAVE_OPTIONS = [("", "—")] + [(wave, WAVE_LABELS[wave]) for wave in WAVE_PLANS]


def _shown(name: str, value: Optional[str]) -> Optional[str]:
    """Texte affiché d'une rubrique : libellé pour une prio ou une vague, saisie sinon ; None si vide."""
    if not value:
        return None
    if name in PRIO_FIELDS:
        return PRIO_LABELS.get(value, value)
    if name == "wave_plan":
        return WAVE_LABELS.get(value, value)
    return value


def _index(entry: Dict[str, Any], me: Optional[str], them: Optional[str]) -> Dict[str, str]:
    """Un indice mesuré en texte : « +4,2 pour toi », avec son échantillon (noms si connus)."""
    value = entry["value"]
    side = "pour toi" if value > 0 else "pour lui" if value < 0 else "égal"
    sample = (
        f"{me + ' ' if me else ''}{format_games_count(entry['n_me'])} parties, "
        f"{them + ' ' if them else ''}{format_games_count(entry['n_them'])}"
    )
    # Les kills échangés valent quelques centièmes par partie : une décimale les écraserait à « +0,0 ».
    digits = 2 if entry.get("metric") == "kills_6" else 1
    return {"label": entry["label"], "value": f"{signed(value, digits)} {side}", "sample": sample}


def _pct(share: float) -> str:
    """Pourcentage entier : « 55 % »."""
    return f"{round(share * 100)} %"


def duel_view(
    duel: Optional[Mapping[str, Any]], me: Optional[str], them: Optional[str] = None
) -> Optional[Dict[str, Any]]:
    """Le bloc « One-tricks » en texte, depuis `asdict(DuelSummary)` (SPEC-59 §4.4).

    `them` est le nom affiché de l'adversaire, repli sur l'id OneTricks `duel["opponent"]`. None si
    `duel` est None ou illisible. Clés : `title`, `summary` (sans les combats si `fight_win_rate` est
    None), `gaps` (une ligne par métrique, `cells` par minute : « −116 ± 71 », CS à une décimale),
    `solo`, `durations` (tranches sans partie omises).
    """
    if duel is None:
        return None
    try:
        foe = them or duel["opponent"]
        labels = game_plan_config.DUEL_GAP_LABELS
        head = f"{me} contre {foe}" if me else f"contre {foe}"
        summary = [
            f"{_pct(duel['win_rate'])} de victoires",
            f"{signed(duel['gold_diff_15'], 0)} or à 15 min",  # le champ gd15 de OneTricks
        ]
        if duel["fight_win_rate"] is not None:
            summary.append(f"{_pct(duel['fight_win_rate'])} des combats en solo gagnés")
        rows: Dict[str, Dict[str, Any]] = {}
        for minute, metric, mean, half, _ in duel["gaps"]:
            digits = 1 if metric == "cs" else 0
            row = rows.setdefault(metric, {"label": labels[metric], "cells": []})
            row["cells"].append(
                {"minute": minute, "text": f"{signed(mean, digits)} ± {fr(half, digits)}"}
            )
        kill_minutes = game_plan_config.DUEL_SOLO_KILL_MINUTES
        return {
            "title": f"One-tricks {head}, {format_games_count(int(duel['games']))} parties",
            "summary": " · ".join(summary),
            "gaps": list(rows.values()),
            "solo": (
                f"Solo kills avant {kill_minutes} min : "
                f"{duel['solo_kills']} pour, {duel['solo_deaths']} contre"
            ),
            "durations": [
                f"{label} min : {_pct(won / games)} ({won}/{games})"
                for label, won, games in duel["by_duration"]
                if games > 0
            ],
        }
    except (KeyError, TypeError, ValueError, IndexError, AttributeError):
        return None


def plan_view(
    plan: Optional[GamePlan],
    indices: Sequence[Dict[str, Any]],
    names: Mapping[int, str],
    *,
    champion: Optional[int] = None,
    opponent: Optional[int] = None,
    duel: Optional[Mapping[str, Any]] = None,
) -> Dict[str, Any]:
    """Vue pure d'une fiche et de ses indices, sans base ni rendu.

    `plan` est la fiche à montrer (déjà résolue si l'héritage compte). None = pas de fiche : seuls les
    indices sont rendus, et `champion` / `opponent` (ids, optionnels) donnent alors les noms de
    l'échantillon. Si `plan` existe, ses ids priment. `indices` vient de `lane_indices.expected` ;
    `names` relie un id de champion à son nom (`champions.name`).

    Clés rendues :
    - `champion`, `opponent` : noms (`opponent` None pour une fiche champion) ; `role`. Sans fiche et
      sans ids : None ; sans fiche mais avec ids : les noms seuls.
    - `rubrics` : une entrée par rubrique de `FIELDS`, dans l'ordre :
      `{"key", "label", "text", "inherited"}`. `text` est le libellé d'une prio ou d'une vague, la saisie
      sinon, None si vide ; `inherited` vaut True si la rubrique vient de la fiche champion. Sans fiche :
      liste vide.
    - `indices` : une entrée par indice affiché : `{"label", "value", "sample"}`. `value` est écrit
      « +4,2 pour toi » (écart favorable à mon champion), « −4,2 pour lui » (favorable à l'adversaire),
      « égal » à zéro. `sample` donne les parties de chaque champion, avec leur nom si le plan en a un.
    - `duel` : le bloc « One-tricks » de `duel_view` (`duel` = `asdict(DuelSummary)`), None sans duel.
    """
    if plan is None:
        champion_name = names.get(champion) if champion is not None else None
        opponent_name = names.get(opponent) if opponent else None
        role = None
        rubrics: List[Dict[str, Any]] = []
    else:
        champion_name = names.get(plan.champion)
        opponent_name = names.get(plan.opponent) if plan.opponent else None
        role = plan.role
        rubrics = [
            {
                "key": name,
                "label": RUBRIC_LABELS[name],
                "text": _shown(name, getattr(plan, name)),
                "inherited": name in plan.inherited,
            }
            for name in FIELDS
        ]
    return {
        "champion": champion_name,
        "opponent": opponent_name,
        "role": role,
        "rubrics": rubrics,
        "indices": [_index(entry, champion_name, opponent_name) for entry in indices],
        "duel": duel_view(duel, champion_name, opponent_name),
    }


def _names(conn: sqlite3.Connection) -> Dict[int, str]:
    """Id -> nom de tous les champions de la base."""
    return {
        int(cid): name for cid, name in conn.execute("SELECT id, name FROM champions").fetchall()
    }


def _lanes(lane: str) -> List[Dict[str, Any]]:
    """Les postes de l'écran, avec le poste courant marqué."""
    return [{"key": key, "label": label, "on": key == lane} for key, label in ROLE_LABELS.items()]


def _shaped(
    shown: GamePlan, own: GamePlan, pair: List[Dict[str, Any]], names: Mapping[int, str]
) -> Dict[str, Any]:
    """Ce que lit `partials/plan_card.html` : la vue (`v`), la fiche saisie (`own`, pour le formulaire)."""
    return {
        "v": plan_view(shown, pair, names),
        "own": own,
        "prio_options": PRIO_OPTIONS,
        "wave_options": WAVE_OPTIONS,
    }


def _card(
    conn: sqlite3.Connection,
    champion: int,
    lane: str,
    opponent: int,
    indices: Dict[str, Any],
    names: Mapping[int, str],
) -> Dict[str, Any]:
    """Carte d'une fiche enregistrée (ou vide) : fiche résolue avec héritage, fiche saisie."""
    own = get_plan(conn, champion, lane, opponent) or GamePlan(
        champion=champion, role=lane, opponent=opponent
    )
    shown = resolve(conn, champion, lane, opponent) or own
    return _shaped(shown, own, expected(indices, lane, champion, opponent), names)


def _addable(
    conn: sqlite3.Connection, champion: int, lane: str, taken: List[int], names: Mapping[int, str]
) -> List[Dict[str, Any]]:
    """Adversaires proposés pour un nouveau matchup : ceux de `matchups` à ce poste, par pickrate
    décroissant, sans ceux qui ont déjà une fiche (`taken`) ni les doublons de patch."""
    rows = conn.execute(
        "SELECT enemy FROM matchups WHERE champion = ? AND lane = ? ORDER BY pickrate DESC",
        (champion, lane),
    ).fetchall()
    seen = set(taken)
    addable: List[Dict[str, Any]] = []
    for (enemy,) in rows:
        if enemy in seen or enemy not in names:
            continue
        seen.add(enemy)
        addable.append({"id": enemy, "name": names[enemy]})
    return addable


def page_view(conn: sqlite3.Connection, lane: str, pool_names: Sequence[str]) -> Dict[str, Any]:
    """L'écran du poste `lane` : une carte par champion du pool (fiche champion, fiches matchup,
    adversaires à ajouter). Un champion absent de la base n'a pas d'id, il est sauté.

    Clés rendues : `role`, `lanes` (postes, `on` pour le courant), `cards` (par champion : `id`,
    `name`, `card` = carte de la fiche champion, `matchups` = cartes des matchups, `addable` = adversaires
    proposés), `notice` (None ici).
    """
    names = _names(conn)
    indices = load_indices(conn)
    ids = list(
        dict.fromkeys(
            cid for cid in (champion_id(conn, name) for name in pool_names) if cid is not None
        )
    )
    plans = list_plans(conn, lane, ids)
    cards = []
    for cid in ids:
        mine = [plan.opponent for plan in plans if plan.champion == cid and plan.opponent]
        cards.append(
            {
                "id": cid,
                "name": names.get(cid, ""),
                "card": _card(conn, cid, lane, 0, indices, names),
                "matchups": [_card(conn, cid, lane, opp, indices, names) for opp in mine],
                "addable": _addable(conn, cid, lane, mine, names),
            }
        )
    return {"role": lane, "lanes": _lanes(lane), "cards": cards, "notice": None}


def _plan_from_fields(fields: Dict[str, str]) -> GamePlan:
    """La fiche saisie ; `ValueError` si le champion ou l'adversaire ne sont pas des entiers."""
    return GamePlan(
        champion=int(fields.get("champion") or ""),
        role=fields.get("role") or "",
        opponent=int(fields.get("opponent") or 0),
        **{name: fields.get(name) for name in FIELDS},
    )


def _notice(text: str, status: int) -> HTMLResponse:
    """Message d'erreur en fragment htmx, échappé."""
    return HTMLResponse(f'<p class="notice" role="status">{escape(text)}</p>', status_code=status)


@router.get("/plans", response_class=HTMLResponse)
def plans_page(request: Request, role: Optional[str] = None):
    """Écran Plans de jeu : les fiches des champions du pool du poste `role` (sinon le poste mémorisé)."""
    lane = role if role in scraping_config.LANES else load_meta_lane()
    pool = role_pool(lane)
    try:
        with read_only(request.app.state.db_path) as db:
            view = page_view(db.connection, lane, pool)
    except sqlite3.Error:
        view = {"role": lane, "lanes": _lanes(lane), "cards": [], "notice": STALE_NOTICE}
    return request.app.state.render(request, "plans.html", v=view)


@router.post("/plans", response_class=HTMLResponse)
async def plan_save(request: Request):
    """Enregistre une fiche et rend sa carte (htmx). Une valeur refusée rend la carte de la saisie avec
    le motif, en 422 ; une base en retard rend un message en 503."""
    fields = await request.app.state.form_fields(request)
    db_path = request.app.state.db_path

    def work() -> HTMLResponse:
        try:
            plan = _plan_from_fields(fields)
        except ValueError:
            return _notice("Champion ou adversaire invalide", 422)
        try:
            with writable(db_path) as db:
                conn = db.connection
                indices = load_indices(conn)
                names = _names(conn)
                if fields.get("add") and get_plan(conn, plan.champion, plan.role, plan.opponent):
                    # Réajout d'un matchup déjà saisi : ni écriture (l'upsert viderait la fiche), ni carte.
                    return HTMLResponse("")
                try:
                    save_plan(conn, plan)
                except ValueError as error:
                    pair = expected(indices, plan.role, plan.champion, plan.opponent)
                    card = _shaped(plan, plan, pair, names)
                    return request.app.state.render(
                        request,
                        "partials/plan_card.html",
                        status_code=422,
                        card=card,
                        notice=str(error),
                    )
                card = _card(conn, plan.champion, plan.role, plan.opponent, indices, names)
        except sqlite3.Error:
            return _notice(STALE_NOTICE, 503)
        return request.app.state.render(request, "partials/plan_card.html", card=card, notice=None)

    return await anyio.to_thread.run_sync(work)


@router.post("/plans/supprimer", response_class=HTMLResponse)
async def plan_delete(request: Request):
    """Supprime une fiche matchup (`opponent` > 0) ; la fiche champion se vide, elle ne se supprime pas."""
    fields = await request.app.state.form_fields(request)
    db_path = request.app.state.db_path

    def work() -> HTMLResponse:
        try:
            champion = int(fields.get("champion") or "")
            opponent = int(fields.get("opponent") or 0)
        except ValueError:
            return _notice("Fiche invalide", 422)
        if opponent <= 0:
            return _notice("La fiche champion ne se supprime pas : vide-la", 422)
        try:
            with writable(db_path) as db:
                delete_plan(db.connection, champion, fields.get("role") or "", opponent)
        except sqlite3.Error:
            return _notice(STALE_NOTICE, 503)
        return HTMLResponse("")

    return await anyio.to_thread.run_sync(work)
