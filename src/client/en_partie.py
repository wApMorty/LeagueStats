"""Vue de l'écran « En partie » (SPEC-24 §4.9, tâches 108 à 110) : données seulement, aucun appel au LCU.

`ingame` est le dernier état du sujet `ingame` du bus (`LiveGame`), `analysis` la dernière analyse de
fin de draft (sujet `game`, `FinalAnalysis.to_payload()`). Sans analyse, l'écran dit que le Live Coach
n'a pas vu la draft de cette partie (ignorance visible) ; sans modèle, il dit comment l'entraîner.
"""

from collections import Counter
from typing import Any, Collection, Dict, List, Optional, Sequence

from markupsafe import Markup

from ..config_client import client_config
from ..config_constants import draft_config
from ..config_winprob import winprob_config
from ..repositories.game_plans import GamePlan
from .charts import Band, Mark, Series, Tick, line_chart
from .draft_view import Champions
from .game_plans import plan_view
from .review import COST_COLOR, CURVE_STOPS, KIND_COLORS

TRAIN_COMMAND = "python -m src.winprob.retrain --force"


def clock(seconds: Optional[float]) -> str:
    """Temps de jeu en m:ss."""
    total = int(seconds or 0)
    return f"{total // 60}:{total % 60:02d}"


def _points(value: Optional[float]) -> Optional[str]:
    return None if value is None else f"{value:+.1f}"


def _window_label(n: int) -> str:
    return f"{n} partie" if n == 1 else f"{n} parties"


def _form_line(form: Dict[str, Any]) -> str:
    """Une ligne de l'infobulle : parties, V %, KDA, CS/min, sur ce champion, ΔP (une fenêtre, n > 0)."""
    parts = [
        f"{_window_label(form['n'])} : {round(form['win_rate'] * 100)} % V",
        f"KDA {form['kda']:.1f}",
    ]
    if form["cs_min"] is not None:
        parts.append(f"{form['cs_min']:.1f} CS/min")
    parts.append(f"{form['on_champion']} sur ce champion")
    if form["impact"] is not None:
        parts.append(f"ΔP {_points(form['impact'])} ({_window_label(form['impact_n'])})")
    return " · ".join(parts)


def _form(player: Optional[Dict[str, Any]]) -> Optional[Dict[str, Any]]:
    """Une entrée du snapshot de l'éclaireur -> la pastille de forme d'un champion (None sans joueur).

    `label` : ΔP moyen à la fenêtre `SCOUT_BADGE_WINDOW` quand il y a assez d'impacts, sinon le taux de
    victoire ; `tone` situe ce ΔP par rapport aux quartiles mesurés. `detail` : une ligne par fenêtre.
    """
    if player is None:
        return None
    pending = player.get("pending", 0)
    if not player.get("ready"):
        return {
            "label": "…",
            "tone": "neutral",
            "n": 0,
            "short": False,
            "detail": [],
            "pending": pending,
        }
    if player.get("failed"):
        return {
            "label": "—",
            "tone": "neutral",
            "n": 0,
            "short": False,
            "detail": ["Historique indisponible"],
            "pending": pending,
        }
    windows = player["windows"]
    badge = windows[winprob_config.SCOUT_BADGE_WINDOW]
    n = badge["n"]
    detail = [_form_line(windows[w]) for w in winprob_config.SCOUT_WINDOWS if windows[w]["n"] > 0]
    tone, label = "neutral", "—"
    if n == 0:
        detail = ["Aucune partie classée récente"]
    elif badge["impact_n"] >= winprob_config.SCOUT_MIN_IMPACT_GAMES:
        low, high = winprob_config.SCOUT_IMPACT_QUARTILES
        label = _points(badge["impact"])
        tone = "low" if badge["impact"] <= low else "high" if badge["impact"] >= high else "mid"
    else:
        label = f"{round(badge['win_rate'] * 100)} % V"
    if pending > 0:
        detail.append(f"impacts en cours : {_window_label(pending)}")
    return {
        "label": label,
        "tone": tone,
        "n": n,
        "short": n < winprob_config.SCOUT_BADGE_WINDOW,
        "detail": detail,
        "pending": pending,
    }


def _score(
    line: Optional[Dict[str, Any]],
    champions: Optional[Champions] = None,
    corrected: Collection[str] = (),
    players_by_name: Optional[Dict[str, Dict[str, Any]]] = None,
) -> Optional[Dict[str, Any]]:
    """Un champion du face-à-face ; `thin` quand ses données sont trop minces pour être chiffrées.

    Portrait (`img`) et nom Data Dragon quand `champions` reconnaît le champion ; sinon ni portrait ni
    changement de nom. `detail` (infobulle du Total) porte matchups et synergies, None si `thin`.
    `corrected` : `True` si le nom d'affichage du champion figure parmi les postes corrigés en partie.
    `form` : la pastille de l'éclaireur (None sans `players_by_name`, ou champion non retrouvé).
    """
    if line is None:
        return None
    thin = line["matchup"] is None
    known = champions.by_name(line["name"]) if champions is not None else None
    matchup, synergy = _points(line["matchup"]), _points(line["synergy"])
    form = None
    if known is not None and players_by_name is not None:
        form = _form(players_by_name.get(known["name"]))
    return {
        "name": known["name"] if known else line["name"],
        "img": known["img"] if known else None,
        "thin": thin,
        "matchup": None if thin else matchup,
        "synergy": None if thin else synergy,
        "total": None if thin else _points(line["total"]),
        "detail": None if thin else f"Matchups {matchup} · Synergies {synergy}",
        "corrected": line["name"] in corrected,
        "form": form,
    }


def _duel(points: Optional[float]) -> Dict[str, Any]:
    """Le duel direct : camp avantagé et nombre de chevrons (paliers de SPEC-14)."""
    if points is None:
        return {"side": "none", "chevrons": 0, "text": "?"}
    chevrons = sum(abs(points) >= step for step in draft_config.DUEL_ARROW_THRESHOLDS)
    side = "even" if not chevrons else ("ally" if points > 0 else "enemy")
    return {"side": side, "chevrons": chevrons, "text": _points(points)}


def _reality_line(reality: Optional[Dict[str, Any]]) -> Optional[Dict[str, str]]:
    """La ligne d'état des postes (SPEC-27 §4.6) selon `reality.state` ; None sans charge `reality`."""
    if not reality:
        return None
    state = reality.get("state")
    if state == "ok":
        checked = reality.get("checked", 0)
        text = f"Postes vérifiés en partie : {checked} sur {checked} conformes"
    elif state == "corrected":
        mismatches = reality.get("mismatches") or []
        names = ", ".join(
            f"{m['champion']} ({m['real']}, prédit {m['predicted']})"
            for m in mismatches[: client_config.REALITY_NAMED_MAX]
        )
        rest = len(mismatches) - client_config.REALITY_NAMED_MAX
        if rest > 0:
            names += f" et {rest} autres"
        done = (
            "Face-à-face et build recalculés"
            if reality.get("build", True)
            else "Face-à-face recalculé, build conservée"
        )
        text = f"Postes corrigés en partie : {names}. {done}"
    elif state == "partial":
        text = "Postes adverses non lus en partie : analyse de la draft conservée"
    else:
        return None
    return {"state": state, "text": text}


def analysis_view(
    analysis: Optional[Dict[str, Any]],
    champions: Optional[Champions] = None,
    players: Optional[Dict[str, Dict[str, Any]]] = None,
) -> Optional[Dict[str, Any]]:
    """Le face-à-face de la draft tel que `FinalAnalysis` le porte, None sans analyse.

    `champions` fournit portraits et noms Data Dragon ; None : aucun portrait. `reality` : la ligne d'état
    des postes (None sans charge `reality`) ; les champions de ses `mismatches` sont marqués `corrected`.
    `players` : la charge du sujet `players` (puuid -> entrée de l'éclaireur) ; sans elle, `form` est None.
    """
    if not analysis:
        return None
    reality = analysis.get("reality")
    corrected = {m["champion"] for m in (reality or {}).get("mismatches") or []}
    players_by_name = None
    if champions is not None and players:
        players_by_name = {champions.name(p.get("champion_id")): p for p in players.values()}
    rows: List[Dict[str, Any]] = [
        {
            "ally": _score(line["ally"], champions, corrected, players_by_name),
            "enemy": _score(line["enemy"], champions, corrected, players_by_name),
            "duel": _duel(line["duel"]),
        }
        for line in analysis["lines"]
    ]
    return {
        "rows": rows,
        "probability": round(analysis["win_probability"] * 100, 1),
        "diff": _points(analysis["draft_diff"]),
        "evaluation": analysis["evaluation"],
        "reality": _reality_line(reality),
    }


# Famille d'objectif de la Live Client API -> clé de couleur de la page d'une partie, et libellé du repère.
MARK_KIND = {
    "dragon": "dragon",
    "herald": "herald",
    "baron": "baron",
    "turret": "tower",
    "inhibitor": "inhibitor",
}
MARK_LABEL = {
    "dragon": "Dragon",
    "herald": "Héraut",
    "baron": "Nashor",
    "turret": "Tour",
    "inhibitor": "Inhib.",
}


def _curve_at(points: Sequence[Sequence[float]], minute: float) -> float:
    """Win chance (0 à 100) de la série à `minute`, par interpolation entre deux points."""
    if minute <= points[0][0]:
        return points[0][1]
    for (m0, p0), (m1, p1) in zip(points, points[1:]):
        if m0 <= minute <= m1:
            return p0 + (p1 - p0) * ((minute - m0) / ((m1 - m0) or 1))
    return points[-1][1]


def curve_view(ingame: Dict[str, Any]) -> Dict[str, Any]:
    """La courbe de win chance en direct : le tracé (None sous deux points) et ce qu'il faut en dire."""
    series = ingame.get("series") or []
    if len(series) < 2:
        return {"chart": None, "note": "La courbe apparaît après quelques secondes de partie."}
    points = [(t / 60, p * 100) for t, p in series]
    mine = ((ingame.get("me") or {}).get("team")) or "ORDER"
    marks = []
    for objective in (ingame.get("objectives") or [])[-client_config.GAME_MARKS :]:
        minute = objective["t"] / 60
        if not points[0][0] <= minute <= points[-1][0]:
            continue  # avant le premier point : le client s'est ouvert en cours de partie
        ours = objective["team"] == mine
        kind = objective["kind"]
        marks.append(
            Mark(
                minute,
                _curve_at(points, minute),
                KIND_COLORS[MARK_KIND[kind]] if ours else COST_COLOR,
                MARK_LABEL[kind] if ours else f"{MARK_LABEL[kind]} adverse",
                above=ours,
            )
        )
    end = max(points[-1][0], 1.0)
    chart = line_chart(
        [
            Series(
                "Chance de victoire",
                points,
                stops=CURVE_STOPS,
                width=3,
                area=True,
                trace_ms=1200,
                delay_ms=200,
                end_label=f"{points[-1][1]:.0f} %",
            )
        ],
        size=client_config.INGAME_CURVE_SIZE,
        margin=client_config.GAME_CURVE_MARGIN,
        x_domain=(0, end),
        y_domain=(0, 100),
        uid="enpartie",
        title="Chance de victoire en direct",
        desc=f"Probabilité de victoire de ton équipe depuis {points[0][0]:.0f} min, "
        f"{points[-1][1]:.0f} % maintenant",
        x_ticks=[
            Tick(m, f"{m} min") for m in range(0, int(end) + 1, client_config.GAME_CURVE_X_STEP_MIN)
        ],
        y_ticks=[
            Tick(0, "0 %", color="oklch(0.74 0.11 55 / 0.12)"),
            Tick(50, "50 %", color="oklch(0.74 0.11 55 / 0.45)", dash="4 5"),
            Tick(100, "100 %", color="oklch(0.74 0.11 55 / 0.12)"),
        ],
        bands=[
            Band(50, 100, "oklch(0.82 0.15 165 / 0.05)"),
            Band(0, 50, "oklch(0.72 0.21 345 / 0.06)"),
        ],
        marks=marks,
    )
    started_late = series[0][0] > client_config.INGAME_LATE_START_S
    return {
        "chart": Markup(chart),
        "note": (
            f"Courbe tracée depuis {clock(series[0][0])} : le client s'est ouvert en cours de partie, "
            "le début n'est pas tracé."
            if started_late
            else None
        ),
    }


def _remaining_cost(
    item_id: int, owned: Counter, items: Dict[int, Dict[str, Any]]
) -> Optional[int]:
    """Or qu'il reste à payer pour `item_id` : son coût d'assemblage plus celui des composants non possédés."""
    info = items.get(item_id)
    if info is None:
        return None
    cost = info["base"]
    for part in info["parts"]:
        if owned[part] > 0:
            owned[part] -= 1
        else:
            cost += _remaining_cost(part, owned, items) or 0
    return cost


def build_view(
    analysis: Optional[Dict[str, Any]],
    ingame: Dict[str, Any],
    items: Optional[Dict[int, Dict[str, Any]]] = None,
) -> Dict[str, Any]:
    """Plan d'objets de la draft, suivi des achats (objets possédés, prochain objet, or) et ordre des compétences.

    `items` : objets de Data Dragon (`Assets.items()`), pour les noms français et les coûts.
    """
    loadout = (analysis or {}).get("loadout")
    if not loadout:
        return {"available": False}
    items = items or {}
    names = loadout.get("item_names") or {}
    me = ingame.get("me")
    mine = None if me is None or me.get("items") is None else me["items"]
    owned: Counter = Counter()
    for item in mine or []:
        owned[item["id"]] += item.get("count") or 1

    def entry(item_id: int) -> Dict[str, Any]:
        return {
            "id": item_id,
            "name": (items.get(item_id) or {}).get("name") or names.get(str(item_id), str(item_id)),
            "img": f"/assets/item/{item_id}.png",
            "owned": owned[item_id] > 0,
        }

    blocks = [
        {"title": block["title"], "items": [entry(i) for i in block["items"]]}
        for block in loadout["item_blocks"]
        if block["items"]
    ]
    next_item = None
    if mine is not None:
        boots = set(loadout.get("boots") or [])
        # une alternative prise compte pour la paire du core
        has_boots = any(owned[b] > 0 for b in boots)
        targets: List[Dict[str, Any]] = []
        for block in blocks:
            base = block["title"].split(" (")[0]
            if base == "Core":
                targets += [i for i in block["items"] if not (has_boots and i["id"] in boots)]
            elif base == "Bottes" and not any(i["owned"] for i in block["items"]):
                targets += block["items"][:1]  # les suivantes sont des alternatives
        target = next((i for i in targets if not i["owned"]), None)
        if target is not None:
            cost = _remaining_cost(target["id"], Counter(owned), items)
            gold = (me or {}).get("gold")
            next_item = {
                **target,
                "cost": cost,
                "gold": None if gold is None else int(gold),
                "missing": None if cost is None or gold is None else max(0, cost - int(gold)),
            }
    skills = loadout.get("skills")
    return {
        "available": True,
        "label": loadout.get("label"),
        "blocks": blocks,
        "substitutions": loadout.get("substitutions") or [],
        "tracking": mine is not None,
        "next": next_item,
        "complete": mine is not None and next_item is None,
        "skills": (
            {
                "max_order": " > ".join(skills["max_order"]),
                "levels": " ".join(skills["levels"]),
                "playrate": round(skills["playrate"] * 100),
                "current": " ".join(
                    f"{key} {level}"
                    for key, level in (me or {}).get("abilities", {}).items()
                    if level
                ),
            }
            if skills
            else None
        ),
    }


def plan_block(analysis: Optional[Dict[str, Any]]) -> Optional[Dict[str, Any]]:
    """Le bloc « Plan de jeu » (SPEC-58 §4.7) : `plan_view` de `analysis["plan"]`, None sans plan.

    `analysis["plan"]` est la charge de `final_analysis._plan_of` ; une charge illisible donne None.
    """
    data = (analysis or {}).get("plan")
    if not data:
        return None
    try:
        raw = data.get("plan")
        plan = (
            GamePlan(**{**raw, "inherited": frozenset(raw.get("inherited") or ())}) if raw else None
        )
        names = {int(cid): name for cid, name in (data.get("names") or {}).items()}
        view = plan_view(
            plan,
            data.get("indices") or [],
            names,
            champion=data.get("champion"),
            opponent=data.get("opponent"),
            duel=data.get("duel"),
        )
    except (TypeError, ValueError, KeyError, AttributeError):
        return None
    view["role"] = data.get(
        "role"
    )  # sans fiche, `plan_view` ne connaît pas le poste (lien « l'écrire »)
    return view


def en_partie_view(
    ingame: Optional[Dict[str, Any]],
    analysis: Optional[Dict[str, Any]],
    items: Optional[Dict[int, Dict[str, Any]]] = None,
    champions: Optional[Champions] = None,
    players: Optional[Dict[str, Dict[str, Any]]] = None,
) -> Dict[str, Any]:
    """L'écran : état (`idle`, `live`, `ended`), horloge, win chance, analyse de la draft.

    `players` : la charge du sujet `players` (formes de l'éclaireur), None hors partie ou sans éclairage.
    """
    state = (ingame or {}).get("state", "idle")
    view: Dict[str, Any] = {"state": state, "train_command": TRAIN_COMMAND}
    if state != "idle":
        data = ingame or {}
        p, delta = data.get("p"), data.get("delta")
        view.update(
            clock=clock(data.get("game_time")),
            p=None if p is None else round(p * 100),
            delta=None if delta is None else round(delta * 100),
            model_missing=p is None,
            points=len(data.get("series") or []),
            curve=curve_view(data),
            build=build_view(analysis, data, items),
        )
    view["analysis"] = analysis_view(analysis, champions, players)
    view["plan"] = plan_block(analysis)
    return view
