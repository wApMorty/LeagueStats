"""Sonde `client_ingame` : la file, la partie trouvée et l'écran « En partie » (SPEC-67 §4.4, tâche 364).

Trois familles de cas, discriminées par `input.op` :

- `ingame` : `en_partie_view` (`src/client/en_partie.py`) sur une partie, une analyse de fin de draft,
  les objets et les champions de Data Dragon et la forme des joueurs, tous écrits dans l'entrée (aucune
  lecture de `data/`) : sans partie, chargement, en cours, finie, sans modèle, courbe (objectifs, départ
  tardif), build suivie (achats, composants, bottes du core, compétences), face-à-face (postes corrigés,
  forme des joueurs à tous ses états) et plan de jeu ;
- `file` : `file_state` (`src/client/lobby.py`) sur les réponses du client par chemin ;
- `found` : `state` (`src/client/found.py`).

Les puuid sont ceux, fictifs, de l'entrée. L'entrée de `file` et de `found` donne les réponses du client
par chemin (absent : le client n'a pas répondu) et l'auto-accept des préférences.

La route `/file/state` rend un état à quatre clés quand le lobby n'a pas la forme attendue : `file_json`
le complète des valeurs par défaut de `ls_domain::view::QueueState`. De même `ingame_json` réduit les
adaptations de la build à ce que l'écran lit (`category`, `old`, `new`, `reason`) et écrit en flottants les
valeurs que Rust porte ainsi.
"""

from types import SimpleNamespace
from typing import Any, Iterable, Optional
from unittest import mock

from scripts.parity.client_loadout import (
    INDICES,
    NAMES,
    _page,
    _plan_dict,
    _sheet_rows,
    _table,
)
from src.client import found, lobby
from src.client.draft_view import Champions
from src.client.en_partie import en_partie_view
from src.draft.duel_summary import read
from src.repositories.game_plans import resolve
from dataclasses import asdict

SUBSTITUTION_FIELDS = ("category", "old", "new", "reason")
EMPTY_FILE = {
    "phase": None,
    "in_lobby": False,
    "can_start": False,
    "searching": False,
    "elapsed": 0.0,
    "estimated": 0.0,
    "queue": None,
    "auto_accept": False,
}
PHASE = "/lol-gameflow/v1/gameflow-phase"
LOBBY = "/lol-lobby/v2/lobby"
SEARCH_STATE = "/lol-lobby/v2/lobby/matchmaking/search-state"
MATCHMAKING = "/lol-matchmaking/v1/search"
QUEUES = "/lol-game-queues/v1/queues"
READY_CHECK = "/lol-matchmaking/v1/ready-check"

DATA_DRAGON = [
    [62, "MonkeyKing", "Wukong"],
    [103, "Ahri", "Ahri"],
    [64, "LeeSin", "Lee Sin"],
    [22, "Ashe", "Ashe"],
    [412, "Thresh", "Thresh"],
    [122, "Darius", "Darius"],
    [86, "Garen", "Garen"],
    [11, "MasterYi", "Maître Yi"],
    [51, "Caitlyn", "Caitlyn"],
    [89, "Leona", "Leona"],
]
ITEMS = {
    3071: {"name": "Fendoir noir", "total": 3000, "base": 850, "parts": [3133, 1037]},
    3133: {"name": "Marteau de Caulfield", "total": 1100, "base": 1100, "parts": []},
    1037: {"name": "Pioche", "total": 875, "base": 875, "parts": []},
    3047: {"name": "Sandales de Mercure", "total": 1100, "base": 1100, "parts": []},
    3006: {"name": "Bottes de berserker", "total": 1100, "base": 600, "parts": [1001]},
    1001: {"name": "Bottes", "total": 300, "base": 300, "parts": []},
    6630: {"name": "Fendeur d'âme", "total": 3300, "base": 700, "parts": [3133, 3044]},
    3044: {"name": "Fouet", "total": 1100, "base": 1100, "parts": []},
}
LANES = (
    ("Wukong", "Ahri", "Lee Sin", "Ashe", "Thresh"),
    ("Darius", "Garen", "Maître Yi", "Caitlyn", "Leona"),
)


def ingame_json(view: dict[str, Any]) -> dict[str, Any]:
    """La vue telle que Rust la porte : les adaptations de la build réduites à quatre clés."""
    build = view.get("build")
    if build and build.get("available"):
        build["substitutions"] = [
            {key: sub.get(key) for key in SUBSTITUTION_FIELDS} for sub in build["substitutions"]
        ]
    return view


def file_json(view: Optional[dict[str, Any]]) -> dict[str, Any]:
    """L'état de la file tel que Rust le porte : les clés absentes de l'état vide de la route à leur défaut."""
    return {**EMPTY_FILE, **(view or {})}


def _line(name: str, matchup: Optional[float], synergy: float) -> dict[str, Any]:
    return {
        "name": name,
        "matchup": matchup,
        "synergy": synergy,
        "total": synergy if matchup is None else round(matchup + synergy, 4),
    }


def analysis(
    *,
    thin: bool = False,
    reality: Optional[dict[str, Any]] = None,
    loadout: Optional[dict[str, Any]] = None,
    plan: Optional[dict[str, Any]] = None,
    unknown: bool = False,
) -> dict[str, Any]:
    """Une analyse de fin de draft (`FinalAnalysis.to_payload()`) : cinq lanes, une ligne mince au besoin."""
    duels: list[Optional[float]] = [3.4, -0.4, 1.5, -2.2, None]
    lines = []
    for index, (ally, enemy) in enumerate(zip(*LANES)):
        if unknown and index == 4:
            ally, enemy = "Inconnu", "Autre"
        mine = None if thin and index == 2 else 1.8 - index
        lines.append(
            {
                "ally": _line(ally, mine, 0.6),
                "enemy": None if index == 3 and thin else _line(enemy, -0.5 * index, 1.25),
                "duel": duels[index],
            }
        )
    return {
        "lines": lines,
        "win_probability": 0.5712,
        "draft_probability": 0.5,
        "draft_diff": 3.449,
        "evaluation": "Légèrement favorable",
        "loadout": loadout,
        "reality": reality,
        "plan": plan,
    }


LOADOUT = {
    "label": "Wukong top",
    "item_blocks": [
        {"title": "Départ (40%)", "items": [1055, 2003]},
        {"title": "Core (45%)", "items": [3071, 3047, 6630]},
        {"title": "Bottes", "items": [3006, 3047]},
        {"title": "Situationnels", "items": []},
    ],
    "boots": [3006, 3047],
    "item_names": {"1055": "Lame de Doran", "2003": "Potion de soin", "3047": "Bottes"},
    "substitutions": [
        {
            "category": "Bottes",
            "old": "Sandales de Mercure",
            "new": "Bottes de berserker",
            "duel_share": 0.4,
            "general_share": 0.09,
            "general_listed": False,
            "duel_games": 80,
            "reason": "40 % contre 9 % en général (80 parties)",
        },
        {
            "category": "Core",
            "old": None,
            "new": "Fendeur d'âme",
            "duel_share": 0.5,
            "general_share": 0.2,
            "general_listed": True,
            "duel_games": 12,
            "reason": "Seul choix mesuré",
        },
    ],
    "skills": {
        "max_order": ["Q", "E", "W"],
        "playrate": 0.555,
        "levels": ["Q", "E", "W", "Q", "Q", "R"],
    },
}


def game(
    *,
    state: str = "live",
    t: float = 754.0,
    p: Optional[float] = 0.62,
    delta: Optional[float] = 0.035,
    series: Any = None,
    objectives: Any = None,
    me: Any = None,
) -> dict[str, Any]:
    """Une partie telle que le sujet `ingame` la publie."""
    return {
        "state": state,
        "game_time": t,
        "p": p,
        "delta": delta,
        "series": [[10.0 * i, 0.5 + 0.01 * i] for i in range(40)] if series is None else series,
        "objectives": objectives or [],
        "me": me,
        "roster": [],
    }


def me(items: Optional[list[dict[str, Any]]], gold: Any = 1500.9, team: str = "ORDER") -> Any:
    """Mon joueur : champion, équipe, or, objets (`None` : l'API de la partie n'en sert pas), niveaux."""
    return {
        "champion": "Wukong",
        "team": team,
        "position": "TOP",
        "level": 9,
        "gold": gold,
        "items": items,
        "abilities": {"Q": 5, "W": 1, "E": 3, "R": 0},
    }


def item(item_id: int, count: Optional[int] = None) -> dict[str, Any]:
    """Un objet porté, comme la Live Client API le sert."""
    return {"id": item_id, "name": str(item_id), "slot": 0, "count": count, "price": 0}


def form(n: int, impact: Optional[float], impact_n: int, win_rate: float = 0.6) -> dict[str, Any]:
    """La forme d'un joueur sur une fenêtre de `n` parties."""
    return {
        "n": n,
        "win_rate": None if n == 0 else win_rate,
        "kda": None if n == 0 else 3.14,
        "cs_min": None if n < 3 else 6.07,
        "on_champion": min(n, 2),
        "impact": impact,
        "impact_n": impact_n,
    }


def player(champion_id: int, windows: Optional[dict[int, Any]], **extra: Any) -> dict[str, Any]:
    """Un joueur de l'éclaireur : prêt, ses fenêtres de 5, 10 et 20 parties."""
    return {
        "champion_id": champion_id,
        "team": 100,
        "ready": True,
        "windows": windows or {},
        "pending": 0,
        "failed": False,
        **extra,
    }


def players() -> dict[str, Any]:
    """Un joueur par état de la pastille : impact bas, moyen, haut, taux de victoire, vide, en attente."""

    def windows(impact: Optional[float], impact_n: int, n: int = 10) -> dict[int, Any]:
        return {
            5: form(min(n, 5), impact, impact_n),
            10: form(n, impact, impact_n),
            20: form(n, impact, impact_n),
        }

    return {
        "p1": player(62, windows(-4.2, 8)),
        "p2": player(103, windows(0.5, 6, 6), pending=2),
        "p3": player(64, windows(4.0, 10)),
        "p4": player(22, windows(None, 2)),
        "p5": player(412, windows(None, 0, 0)),
        "p6": player(122, None, ready=False),
        "p7": player(86, None, failed=True, pending=1),
        "p8": player(11, windows(2.35, 4, 1)),
        "p9": player(999, windows(1.0, 5)),
        "p10": player(51, windows(1.0, 5), pending=3),
    }


def plan_payload(role: str = "top", with_sheet: bool = True, duel: Optional[str] = None) -> Any:
    """La charge `plan` de l'analyse (`_plan_of`) : fiche résolue, indices, duel `OneTricks`."""
    rows = _sheet_rows()
    sheet = resolve(_table(rows), 5, "top", 7) if with_sheet else None
    page = _page(duel)
    summary = read(page) if page else None
    return {
        "champion": 5,
        "opponent": 7,
        "role": role,
        "names": {str(key): value for key, value in NAMES.items()},
        "plan": _plan_dict(sheet),
        "indices": INDICES,
        "duel": asdict(summary) if summary else None,
    }


def _ingame_case(name: str, **kwargs: Any) -> tuple[dict[str, Any], dict[str, Any]]:
    """Un cas `ingame` : l'entrée (ses valeurs par défaut écrites) et la vue du Python."""
    values: dict[str, Any] = {
        "ingame": None,
        "analysis": None,
        "items": ITEMS,
        "champions": DATA_DRAGON,
        "players": None,
        **kwargs,
    }
    assets = SimpleNamespace(
        champions=lambda: [
            {"key": key, "id": ident, "name": label, "tags": []}
            for key, ident, label in values["champions"] or []
        ]
    )
    champions = Champions(assets) if values["champions"] is not None else None
    view = en_partie_view(
        values["ingame"], values["analysis"], values["items"], champions, values["players"]
    )
    return {"op": "ingame", "name": name, **values}, ingame_json(view)


def _ingame_cases() -> Iterable[tuple[dict[str, Any], dict[str, Any]]]:
    objectives = [
        {"t": 5.0, "kind": "dragon", "team": "ORDER"},
        {"t": 300.0, "kind": "turret", "team": "ORDER"},
        {"t": 360.0, "kind": "herald", "team": "CHAOS"},
        {"t": 420.0, "kind": "baron", "team": "ORDER"},
        {"t": 500.0, "kind": "inhibitor", "team": "CHAOS"},
        {"t": 600.0, "kind": "dragon", "team": None},
        {"t": 3000.0, "kind": "dragon", "team": "ORDER"},
    ]
    mine = [item(3133), item(1037), item(1001), item(2003, 3)]
    full = analysis(loadout=LOADOUT)
    yield _ingame_case("sans_partie")
    yield _ingame_case("sans_partie_idle", ingame=game(state="idle"), analysis=analysis())
    yield _ingame_case("sans_partie_analyse", analysis=analysis(thin=True))
    yield _ingame_case("chargement", ingame=game(t=0.0, p=None, delta=None, series=[]))
    yield _ingame_case("un_point", ingame=game(t=12.0, series=[[10.0, 0.5]]))
    yield _ingame_case("en_cours", ingame=game())
    yield _ingame_case("en_cours_sans_delta", ingame=game(delta=None, t=3605.9))
    yield _ingame_case("sans_modele", ingame=game(p=None, delta=None))
    yield _ingame_case("finie", ingame=game(state="ended", p=0.0, delta=-0.004))
    yield _ingame_case("depart_tardif", ingame=game(series=[[400.0, 0.4], [410.0, 0.45]]))
    yield _ingame_case("objectifs_equipe_order", ingame=game(objectives=objectives, me=me(None)))
    yield _ingame_case(
        "objectifs_equipe_chaos", ingame=game(objectives=objectives, me=me(None, team="CHAOS"))
    )
    yield _ingame_case("objectifs_sans_joueur", ingame=game(objectives=objectives))
    yield _ingame_case("courbe_plate", ingame=game(series=[[0.0, 0.5], [60.0, 0.5]]))
    yield _ingame_case(
        "courbe_longue", ingame=game(series=[[30.0 * i, 0.5 + 0.004 * i] for i in range(100)])
    )
    yield _ingame_case("analyse_complete", ingame=game(), analysis=analysis())
    yield _ingame_case("analyse_sans_champions", analysis=analysis(), champions=None)
    yield _ingame_case("analyse_champion_inconnu", analysis=analysis(unknown=True))
    yield _ingame_case("analyse_mince", analysis=analysis(thin=True))
    ok = {"state": "ok", "checked": 5, "mismatches": []}
    one = {
        "state": "corrected",
        "mismatches": [{"champion": "Wukong", "real": "JUNGLE", "predicted": "TOP"}],
        "build": True,
    }
    three = {
        "state": "corrected",
        "mismatches": [
            {"champion": name, "real": "MIDDLE", "predicted": "TOP"}
            for name in ("Wukong", "Ahri", "Darius")
        ],
        "build": False,
    }
    for name, reality in (
        ("postes_conformes", ok),
        ("postes_corriges", one),
        ("postes_corriges_trois", three),
        ("postes_partiels", {"state": "partial"}),
        ("postes_etat_inconnu", {"state": "?"}),
        ("postes_vides", {}),
    ):
        yield _ingame_case(name, analysis=analysis(reality=reality))
    scouted = analysis()
    yield _ingame_case("forme_joueurs", ingame=game(), analysis=scouted, players=players())
    yield _ingame_case("forme_sans_joueurs", analysis=scouted, players={})
    yield _ingame_case("forme_sans_champions", analysis=scouted, champions=None, players=players())
    only = {"p1": players()["p1"]}
    yield _ingame_case("forme_un_joueur", analysis=scouted, players=only)
    yield _ingame_case("forme_joueur_inconnu", analysis=scouted, players={"p9": players()["p9"]})
    yield _ingame_case("sans_build", ingame=game(me=me([])), analysis=analysis())
    yield _ingame_case("build_sans_joueur", ingame=game(), analysis=full)
    yield _ingame_case("build_sans_suivi", ingame=game(me=me(None)), analysis=full)
    yield _ingame_case("build_rien_achete", ingame=game(me=me([])), analysis=full)
    yield _ingame_case("build_suivie", ingame=game(me=me(mine)), analysis=full)
    yield _ingame_case("build_or_suffisant", ingame=game(me=me(mine, gold=9999)), analysis=full)
    yield _ingame_case("build_sans_or", ingame=game(me=me(mine, gold=None)), analysis=full)
    yield _ingame_case(
        "build_sans_objets_data_dragon", ingame=game(me=me(mine)), analysis=full, items={}
    )
    complete = [item(3071), item(3047), item(6630), item(1055)]
    yield _ingame_case("build_complete", ingame=game(me=me(complete)), analysis=full)
    boots = [item(3006), item(3071)]
    yield _ingame_case("build_bottes_du_core", ingame=game(me=me(boots)), analysis=full)
    yield _ingame_case("build_bottes_prises", ingame=game(me=me([item(3047)])), analysis=full)
    yield _ingame_case(
        "build_sans_competences",
        ingame=game(me=me(mine)),
        analysis=analysis(loadout={**LOADOUT, "skills": None, "substitutions": []}),
    )
    yield _ingame_case("fiche_et_indices", analysis=analysis(plan=plan_payload()))
    yield _ingame_case("indices_sans_fiche", analysis=analysis(plan=plan_payload(with_sheet=False)))
    yield _ingame_case(
        "fiche_et_duel",
        analysis=analysis(plan=plan_payload(duel="onetricks_teemo_top_vs_darius")),
    )
    yield _ingame_case(
        "indices_sans_fiche_duel_onglets",
        ingame=game(),
        analysis=analysis(
            plan=plan_payload(with_sheet=False, duel="onetricks_tabs_teemo_top_vs_darius")
        ),
    )
    yield _ingame_case(
        "plan_illisible",
        analysis=analysis(plan={**plan_payload(), "plan": {"champion": 5, "inconnu": 1}}),
    )


def _file_case(name: str, replies: dict[str, Any], auto_accept: bool = False):
    """Un cas `file` : `file_state` sur les réponses du client, comme la route (état vide si le lobby a
    une forme inattendue)."""
    proxy = SimpleNamespace(get=lambda path: replies.get(path))
    prefs = SimpleNamespace(auto_accept_queue=auto_accept)
    with mock.patch.object(lobby, "load_user_prefs", return_value=prefs):
        try:
            view = lobby.file_state(proxy)
        except (KeyError, TypeError, ValueError, IndexError, AttributeError):
            view = None
    return {"op": "file", "name": name, "replies": replies, "auto_accept": auto_accept}, file_json(
        view
    )


def _lobby(can: bool = True, leader: bool = True, queue: Any = 420, **extra: Any) -> dict[str, Any]:
    return {
        "canStartActivity": can,
        "localMember": {"allowedStartActivity": leader},
        "gameConfig": {"queueId": queue},
        **extra,
    }


def _file_cases() -> Iterable[tuple[dict[str, Any], dict[str, Any]]]:
    queues = [{"id": 9, "name": "Maison"}, {"id": 8, "name": ""}]
    yield _file_case("client_ferme", {})
    yield _file_case("hors_lobby", {PHASE: "None", LOBBY: _lobby()}, True)
    yield _file_case("lobby_chef", {PHASE: "Lobby", LOBBY: _lobby()})
    yield _file_case("lobby_membre", {PHASE: "Lobby", LOBBY: _lobby(leader=False)})
    yield _file_case("lobby_bloque", {PHASE: "Lobby", LOBBY: _lobby(can=False)}, True)
    yield _file_case("lobby_absent", {PHASE: "Lobby"})
    yield _file_case(
        "file_nommee_par_le_client", {PHASE: "Lobby", LOBBY: _lobby(queue=9), QUEUES: queues}
    )
    yield _file_case("file_sans_nom", {PHASE: "Lobby", LOBBY: _lobby(queue=8), QUEUES: queues})
    yield _file_case("file_inconnue", {PHASE: "Lobby", LOBBY: _lobby(queue=77)})
    search = {"timeInQueue": 47.5, "estimatedQueueTime": 190}
    yield _file_case(
        "en_file",
        {PHASE: "Matchmaking", LOBBY: _lobby(), SEARCH_STATE: {"errors": []}, MATCHMAKING: search},
        True,
    )
    yield _file_case(
        "en_file_sans_estimation",
        {PHASE: "Matchmaking", LOBBY: _lobby(), MATCHMAKING: {"timeInQueue": 3}},
    )
    yield _file_case("en_file_sans_lecture", {PHASE: "Matchmaking", LOBBY: _lobby()})
    yield _file_case("partie_trouvee", {PHASE: "ReadyCheck", LOBBY: _lobby()})
    yield _file_case("lobby_inattendu", {PHASE: "Lobby", LOBBY: {"canStartActivity": True}})
    yield _file_case("lobby_texte", {PHASE: "Lobby", LOBBY: "x"})
    yield _file_case("lobby_vide", {PHASE: "Lobby", LOBBY: {}})
    yield _file_case("membre_inattendu", {PHASE: "Lobby", LOBBY: {**_lobby(), "localMember": "x"}})


def _found_case(name: str, replies: dict[str, Any], auto_accept: bool = False):
    """Un cas `found` : `state` sur les réponses du client."""
    proxy = SimpleNamespace(get=lambda path: replies.get(path))
    prefs = SimpleNamespace(auto_accept_queue=auto_accept)
    with mock.patch.object(found, "load_user_prefs", return_value=prefs):
        view = found.state(proxy)
    return {"op": "found", "name": name, "replies": replies, "auto_accept": auto_accept}, view


def _found_cases() -> Iterable[tuple[dict[str, Any], dict[str, Any]]]:
    check = {"state": "InProgress", "playerResponse": "None", "timer": 3.5}
    yield _found_case("client_ferme", {})
    yield _found_case("partie_trouvee", {PHASE: "ReadyCheck", READY_CHECK: check}, True)
    yield _found_case(
        "acceptee", {PHASE: "ReadyCheck", READY_CHECK: {**check, "playerResponse": "Accepted"}}
    )
    yield _found_case("delai_depasse", {PHASE: "ReadyCheck", READY_CHECK: {**check, "timer": 99}})
    yield _found_case("sans_minuteur", {PHASE: "ReadyCheck", READY_CHECK: {"state": "Invalid"}})
    yield _found_case("check_illisible", {PHASE: "ReadyCheck"})
    yield _found_case("hors_partie_trouvee", {PHASE: "ChampSelect", READY_CHECK: check})


def cases(_conn: object) -> Iterable[tuple[Any, ...]]:
    """Sonde `client_ingame` : voir l'en-tête du fichier."""
    yield from _ingame_cases()
    yield from _file_cases()
    yield from _found_cases()
