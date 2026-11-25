"""Fabrique de l'application FastAPI du client (SPEC-21 §4.2, §4.7)."""

import json
import secrets
import sqlite3
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Callable, NamedTuple, Optional, Tuple, Union
from urllib.parse import parse_qs, urlsplit

import anyio
from fastapi import FastAPI, Request
from fastapi.responses import HTMLResponse, JSONResponse, RedirectResponse, Response
from fastapi.staticfiles import StaticFiles
from fastapi.templating import Jinja2Templates
from sse_starlette.sse import EventSourceResponse

from ..config import get_resource_path
from ..config_client import client_config
from ..config_constants import analysis_config, scraping_config
from ..data_freshness import get_freshness_info
from ..draft import calibration_notice
from ..pool_manager import PoolManager, get_user_data_path
from ..coaching.goals import set_goal
from ..coaching.grid import GRID
from ..repositories.coaching import CoachingRepository
from ..repositories.game_plans import champion_id as id_of_name, resolve
from ..analysis.blindability import compute_blindability
from ..analysis.lane_indices import expected, load_indices
from ..analysis.pick_order import pick_order
from ..analysis.strategy import all_strategies
from ..user_prefs import (
    load_meta_lane,
    load_motion,
    load_scrape_tier,
    load_strategies,
    save_active_strategy,
    save_meta_lane,
    save_motion,
    save_role_pool,
    save_scrape_tier,
)
from ..winprob.draft import recorded_draft
from .assets import PLACEHOLDER, Assets
from .data import (
    ROLE_ORDER,
    calibration_empty,
    calibration_view,
    current_puuid,
    default_role,
    progression_view,
    rank_view,
)
from .db import read_only, writable
from .meta_poste import meta_view
from .donnees import UpdateJob, donnees_view, last_scrape_lanes
from .home import ORIGINS, REFERENCES, axes_view, empty_home, home_view
from .draft_grimoire import grimoire_view
from .draft_loadout import (
    duel_of,
    normalize_page,
    pages as loadout_pages,
    plan as loadout_plan,
    runes_payload,
    send as send_loadout,
)
from . import found
from .en_partie import en_partie_view
from .draft_swaps import run as run_draft_swap
from .draft_actions import Refusal, role_command, run as run_draft_action
from .draft_skins import SkinBook, select_skin
from .draft_view import Champions, fr, signature, stage_view
from .lcu_proxy import LcuProxy
from .lobby import (
    cancel as cancel_search,
    create as create_lobby,
    file_state,
    leave as leave_lobby,
    read_lobby,
    set_positions,
    start as start_search,
)
from .lcu_status import LcuProbe
from .collection import VIEWS, read_collection
from .game_plans import _names, plan_view, router as plans_router
from .pools import (
    active_pool_name,
    champion_names,
    edit as edit_pool,
    forget_bans,
    pools_view,
    role_pool,
)
from .pool_swipe import (
    DB_UNAVAILABLE,
    accept as accept_swipe,
    aside_view,
    create_generated,
    exclude as exclude_champion,
    pass_card,
    require_generated,
)
from .pool_tree import pool_lane, tree_view
from .strategies import active_name as active_strategy_name, edit as edit_strategy, strategies_view
from .historique import read_game, read_history
from .profil import read_profile
from .social import read_social
from .review import game_lp, game_page, games_view, load_model


class NavItem(NamedTuple):
    """Entrée de la navigation ; sans `href`, l'écran n'existe pas encore (entrée grisée)."""

    key: str
    label: str
    rune: str  # décorative : toujours accompagnée du libellé
    hue: int
    href: Optional[str] = None


class NavGroup(NamedTuple):
    label: str
    hue: int
    items: Tuple[NavItem, ...]


# Chaque écran reçoit son `href` à sa tâche (SPEC-21 §4.10).
NAV = (
    NavGroup(
        "Coaching",
        165,
        (
            NavItem("accueil", "Accueil", "ᚨ", 165, "/"),
            NavItem("rang", "Rang", "ᚱ", 245, "/rang"),
            NavItem("progression", "Progression", "ᛏ", 290, "/progression"),
            NavItem("parties", "Parties", "ᛗ", 85, "/parties"),
            NavItem("calibration", "Calibration", "ᛉ", 345, "/calibration"),
            NavItem("meta", "Méta du poste", "ᛒ", 120, "/meta"),
            NavItem("donnees", "Données", "ᛚ", 205, "/donnees"),
        ),
    ),
    NavGroup(
        "Partie",
        55,
        (
            NavItem("draft", "Draft", "ᛟ", 55, "/draft"),
            NavItem("pool", "Pool", "ᚠ", 85, "/pool"),
            NavItem("plans", "Plans de jeu", "ᛈ", 205, "/plans"),
            NavItem("strategies", "Stratégies", "ᚾ", 125, "/strategies"),
            NavItem("en-partie", "En partie", "ᛊ", 165, "/en-partie"),
            NavItem("postgame", "Post-game", "ᛞ", 345, "/postgame"),
        ),
    ),
    NavGroup(
        "Client",
        245,
        (
            NavItem("profil", "Profil", "ᛒ", 245, "/profil"),
            NavItem("historique", "Historique", "ᛁ", 55, "/historique"),
            NavItem("collection", "Collection", "ᚲ", 85, "/collection"),
            NavItem("lobby", "Lobby", "ᚹ", 290, "/lobby"),
            NavItem("social", "Social", "ᛜ", 165, "/social"),
        ),
    ),
)
MOTION_LABELS = {"systeme": "Système", "complet": "Complet", "reduit": "Réduit"}

CLIENT_DIR = "src/client"


def _refuse(reason: str) -> JSONResponse:
    return JSONResponse({"detail": reason}, status_code=403)


def _host_allowed(value: str, scheme: Optional[str] = None) -> bool:
    """`value` désigne la boucle locale : un `Host` (port éventuel) ou, avec `scheme`, une `Origin`."""
    parts = urlsplit(f"//{value}" if scheme is None else value)
    if scheme is not None and parts.scheme != scheme:
        return False
    try:
        return parts.hostname in client_config.ALLOWED_HOSTS
    except ValueError:  # port illisible
        return False


def create_app(
    db_path: Union[str, Path],
    bus: Any = None,
    lcu: Any = None,
    assets: Optional[Assets] = None,
    commands: Optional[Callable[[str], bool]] = None,
    *,
    update_job: Optional[UpdateJob] = None,
) -> FastAPI:
    """Construit l'application ; `bus` et `lcu` sont ceux que les écrans liront.

    `commands` dépose une ligne de commande chez le Live Coach (`r <champion> <lane>`) et dit si
    elle a été prise ; None en mode console.

    Tout passe par un garde : `Host` et `Origin` sur la boucle locale (sinon 403), et le jeton de
    session (`app.state.session_token`) sur les méthodes qui écrivent et sur le SSE, avant tout
    appel au LCU.
    """
    app = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)
    app.state.db_path = Path(db_path)
    app.state.bus = bus
    app.state.lcu = lcu
    app.state.update_job = update_job or UpdateJob()
    app.state.assets = assets or Assets(Path(get_user_data_path(client_config.ASSETS_DIR)))
    app.state.session_token = secrets.token_urlsafe(client_config.SESSION_TOKEN_BYTES)
    probe = LcuProbe(lcu)
    proxy = LcuProxy(lcu)
    skin_book = SkinBook(proxy)
    templates = Jinja2Templates(directory=get_resource_path(f"{CLIENT_DIR}/templates"))
    app.mount(
        "/static", StaticFiles(directory=get_resource_path(f"{CLIENT_DIR}/static")), name="static"
    )

    templates.env.filters["sig"] = signature

    def render(request: Request, name: str, status_code: int = 200, **context: Any) -> HTMLResponse:
        path = request.url.path
        active = next(
            (
                item.key
                for group in NAV
                for item in group.items
                if item.href
                and (path == item.href or (item.href != "/" and path.startswith(item.href)))
            ),
            None,
        )
        context.update(
            nav=NAV,
            active=active,
            motion=load_motion(),
            transition=client_config.transition(),
            motion_modes=[(m, MOTION_LABELS[m]) for m in client_config.MOTION_MODES],
            lcu_open=probe.is_open(),
            phase_kind=(bus.latest("phase") or {}).get("kind", "closed") if bus else "closed",
            phase_labels=client_config.PHASE_LABELS,
            token=app.state.session_token,
            token_header=client_config.TOKEN_HEADER,
            poll_s=client_config.LCU_STATE_POLL_S,
        )
        return templates.TemplateResponse(request, name, context, status_code=status_code)

    app.state.render = render

    async def in_thread(function, *args, **kwargs):
        """`render` sonde le LCU (requête synchrone) : hors de la boucle d'événements."""
        return await anyio.to_thread.run_sync(lambda: function(*args, **kwargs))

    async def form_fields(request: Request) -> dict:
        """Champs d'une route POST : le corps form-urlencoded (htmx) l'emporte sur la query string.

        Lu à la main, comme `pool_action` : `Form` demanderait python-multipart.
        """
        body = parse_qs((await request.body()).decode("utf-8", "replace"))
        fields = dict(request.query_params)
        fields.update({key: values[0] for key, values in body.items() if values})
        return fields

    app.state.form_fields = form_fields

    @app.middleware("http")
    async def guard(request: Request, call_next):
        if not _host_allowed(request.headers.get("host", "")):
            return _refuse("hôte refusé")
        origin = request.headers.get("origin")
        if origin is not None and not _host_allowed(origin, scheme="http"):
            return _refuse("origine refusée")
        needs_token = (
            request.method in client_config.TOKEN_METHODS
            or request.url.path in client_config.TOKEN_PATHS
        )
        if needs_token:
            sent = request.headers.get(client_config.TOKEN_HEADER, "")
            if not secrets.compare_digest(sent.encode(), app.state.session_token.encode()):
                return _refuse("jeton de session absent ou invalide")
        return await call_next(request)

    @app.exception_handler(sqlite3.OperationalError)
    async def db_error(request: Request, exc: sqlite3.OperationalError):
        if "locked" not in str(exc):
            return await server_error(request, exc)
        return await in_thread(
            render,
            request,
            "erreur.html",
            503,
            title="Base occupée",
            detail="Une autre partie de l'application écrit dans la base. Réessaie dans un instant.",
        )

    @app.exception_handler(Exception)
    async def server_error(request: Request, exc: Exception):
        return await in_thread(
            render,
            request,
            "erreur.html",
            500,
            title="Erreur",
            detail=f"{type(exc).__name__} : {exc}",
        )

    def repo_of(db) -> CoachingRepository:
        """Le dépôt du compte connecté au client, à défaut du dernier vu (SPEC-57 §2)."""
        return CoachingRepository.played(db, current_puuid(proxy))

    def coaching(reader: Callable[[CoachingRepository], Any], empty: Callable[[], Any]) -> Any:
        """Lit la base en lecture seule ; tables ou colonnes absentes (base non migrée, ou en retard
        sur le code) : l'état vide, pas une 500."""
        try:
            with read_only(app.state.db_path) as db:
                return reader(repo_of(db))
        except sqlite3.OperationalError as error:
            if "no such table" not in str(error) and "no such column" not in str(error):
                raise
            return empty()

    def screen(request: Request, template: str, read: Callable[[], Optional[dict]], **context: Any):
        """Un écran lu dans le LCU : « client fermé » ou « indisponible » quand il ne répond pas, jamais
        une 500 (SPEC-21 §4.7 : une forme inattendue après un patch du client dégrade l'écran)."""
        view: Optional[dict] = None
        if probe.is_open():
            try:
                view = read()
            except (KeyError, TypeError, ValueError, IndexError, AttributeError):
                view = None
            view = view or {"state": "unavailable"}
        return render(request, template, v=view or {"state": "closed"}, **context)

    def captured_ids() -> set:
        return coaching(lambda repo: repo.captured_game_ids(), set)

    app.include_router(plans_router)

    @app.get("/sante")
    def sante() -> dict:
        return {"ok": True}

    @app.get("/", response_class=HTMLResponse)
    def accueil(request: Request):
        champions, now = Champions(app.state.assets), datetime.now(timezone.utc)
        view = coaching(lambda repo: home_view(repo, champions, now), empty_home)
        return render(request, "accueil.html", v=view)

    def axes_fragment(request: Request, notice: Optional[str] = None) -> HTMLResponse:
        """Les places d'axe, rechargées après chaque écriture ; le message de celle-ci au-dessus."""
        view = coaching(lambda repo: axes_view(repo, notice), lambda: None)
        return templates.TemplateResponse(request, "partials/accueil_axes.html", {"a": view})

    @app.get("/accueil/axes", response_class=HTMLResponse)
    def accueil_axes(request: Request):
        return axes_fragment(request)

    @app.post("/accueil/axe", response_class=HTMLResponse)
    def axe_fixer(
        request: Request, metric: str, role: str, origin: str = "player", reference: str = "norm"
    ):
        """Fixe un axe de travail (SPEC-21 §2 : l'une des deux écritures du coaching dans la base)."""
        if (
            role not in GRID
            or metric not in GRID[role]
            or origin not in ORIGINS
            or reference not in REFERENCES
        ):
            return JSONResponse({"detail": "axe invalide"}, status_code=400)
        with writable(app.state.db_path) as db:
            message = set_goal(repo_of(db), metric, role, origin, reference)
        return axes_fragment(request, message.removeprefix("[AXE] "))

    @app.post("/accueil/axe/{goal_id}/clore", response_class=HTMLResponse)
    def axe_clore(request: Request, goal_id: int):
        """Clôt un axe actif (statut `dropped`, comme quand le Live Coach en déplace un)."""
        with writable(app.state.db_path) as db:
            repo = repo_of(db)
            if not any(goal["id"] == goal_id for goal in repo.goals()):
                return JSONResponse({"detail": "axe inconnu ou déjà clos"}, status_code=404)
            repo.set_goal_status(goal_id, "dropped")
        return axes_fragment(request, "Axe clos")

    @app.get("/rang", response_class=HTMLResponse)
    def rang(request: Request):
        view = coaching(
            lambda repo: rank_view(repo.rank_history(repo.account or repo.rank_account())),
            lambda: rank_view([]),
        )
        return render(request, "rang.html", v=view)

    @app.get("/progression", response_class=HTMLResponse)
    def progression(request: Request, role: Optional[str] = None):
        def read(repo: CoachingRepository) -> dict:
            roles = repo.player_roles()
            shown = role if role in ROLE_ORDER else default_role(roles)
            return progression_view(roles, repo.player_history(shown), shown)

        return render(
            request, "progression.html", v=coaching(read, lambda: progression_view({}, [], role))
        )

    def phase_kind() -> str:
        """Phase du client LoL (draft, game, closed) : « Appliquer » n'écrit jamais pendant une partie."""
        return (bus.latest("phase") or {}).get("kind", "closed") if bus else "closed"

    @app.get("/calibration", response_class=HTMLResponse)
    def calibration(request: Request, version: Optional[str] = None):
        view = coaching(
            lambda repo: calibration_view(repo, version, phase_kind()), calibration_empty
        )
        return render(request, "calibration.html", v=view)

    @app.get("/blindabilite")
    def blindabilite(poste: Optional[str] = None):
        """Ancienne adresse de la page (SPEC-51) : redirection vers `/meta`, avec le poste s'il est valide."""
        target = f"/meta?poste={poste}" if poste in scraping_config.LANES else "/meta"
        return RedirectResponse(target, status_code=303)

    @app.get("/meta", response_class=HTMLResponse)
    def meta(request: Request, poste: Optional[str] = None):
        """Méta du poste (SPEC-51 §4.3) : un poste valide est mémorisé, sinon le poste mémorisé est lu."""
        if poste in scraping_config.LANES:
            save_meta_lane(poste)
            lane = poste
        else:
            lane = load_meta_lane()
        try:
            with read_only(app.state.db_path) as db:
                data = compute_blindability(db.connection)
        except sqlite3.Error:
            data = {}
        picks = pick_order(data.get("matchups", {}), data.get("synergies", {}))
        champions = Champions(app.state.assets)
        view = meta_view(data, champions, lane, role_pool(lane), picks)
        view["aside"] = aside_view(PoolManager(), app.state.db_path, lane, champions)
        return render(request, "meta_poste.html", v=view)

    @app.post("/calibration/appliquer", response_class=HTMLResponse)
    def calibration_appliquer(request: Request):
        """Applique la proposition du diagnostic (SPEC-39) ; refusée (409) si la vue l'interdit, 500 si
        `calibration.json` ne s'écrit pas. Le jeton est exigé par le garde, comme pour tout POST."""

        def read(version: Optional[str]) -> dict:
            return coaching(
                lambda repo: calibration_view(repo, version, phase_kind()), calibration_empty
            )

        view = read(None)
        if not view["can_apply"]:
            return render(request, "calibration.html", status_code=409, v=view)
        proposal = view["proposal"]
        old_matchup, old_synergy = analysis_config.K_MATCHUP, analysis_config.K_SYNERGY
        old_intrinsic = analysis_config.K_INTRINSIC
        if not calibration_notice.apply_proposal(proposal):
            message = "Écriture de calibration.json impossible, rien n'est modifié"
            failed = {**read(view["version"]), "message": message}
            return render(request, "calibration.html", status_code=500, v=failed)
        message = (
            f"Réglage appliqué : K_MATCHUP {fr(old_matchup, 2)} → {fr(proposal.k_matchup, 2)}, "
            f"K_SYNERGY {fr(old_synergy, 2)} → {fr(proposal.k_synergy, 2)}, "
            f"K_INTRINSIC {fr(old_intrinsic, 2)} → {fr(proposal.k_intrinsic, 2)}, "
            f"version {proposal.model_version}. Un Live Coach ouvert en console ne le verra "
            "qu'à son redémarrage."
        )
        # Relue sur l'ancienne version : elle a ses issues, la nouvelle n'en a pas encore.
        return render(request, "calibration.html", v={**read(view["version"]), "message": message})

    def donnees_body() -> dict:
        """Écran Données : état de la mise à jour, dernier scrape (lanes lues en lecture seule)."""
        try:
            with read_only(app.state.db_path) as db:
                last_lanes = last_scrape_lanes(db.connection)
        except sqlite3.Error:
            last_lanes = {}
        phase_kind = (bus.latest("phase") or {}).get("kind", "closed") if bus else "closed"
        view = donnees_view(
            app.state.update_job.snapshot(),
            get_freshness_info(str(app.state.db_path)),
            last_lanes,
            phase_kind,
            datetime.now(timezone.utc),
        )
        return {**view, "tier": load_scrape_tier(), "tiers": client_config.SCRAPE_TIERS}

    def donnees_fragment(request: Request, status_code: int = 200):
        """L'état de l'écran Données, rechargé par htmx (sondage pendant un run, réponse au lancement)."""
        return templates.TemplateResponse(
            request,
            "partials/donnees_etat.html",
            {"d": donnees_body(), "poll": client_config.DONNEES_POLL_S},
            status_code=status_code,
        )

    @app.get("/donnees", response_class=HTMLResponse)
    def donnees(request: Request):
        return render(request, "donnees.html", d=donnees_body(), poll=client_config.DONNEES_POLL_S)

    @app.get("/donnees/etat", response_class=HTMLResponse)
    def donnees_etat(request: Request):
        return donnees_fragment(request)

    @app.post("/donnees/actualiser", response_class=HTMLResponse)
    def donnees_actualiser(request: Request):
        """Lance une mise à jour ; refusée (409) si la vue l'interdit ou si un run tourne déjà."""
        if not donnees_body()["can_start"]:
            return donnees_fragment(request, 409)
        if app.state.update_job.start() is not None:
            return donnees_fragment(request, 409)
        return donnees_fragment(request)

    @app.post("/donnees/elo", response_class=HTMLResponse)
    def donnees_elo(request: Request, tier: str):
        """Mémorise l'ELO du prochain scrape ; 409 pendant un run, 400 si inconnu, 500 si non écrit."""
        if app.state.update_job.running:
            return donnees_fragment(request, 409)
        if tier not in client_config.SCRAPE_TIERS:
            return donnees_fragment(request, 400)
        if not save_scrape_tier(tier):
            return donnees_fragment(request, 500)
        return donnees_fragment(request)

    @app.get("/parties", response_class=HTMLResponse)
    def parties(request: Request):
        champions, now = Champions(app.state.assets), datetime.now(timezone.utc)
        view = coaching(
            lambda repo: games_view(repo, champions, now),
            lambda: {"empty": True, "rows": [], "summary": ""},
        )
        return render(request, "parties.html", v=view)

    def draft_of(game: dict, roles: dict) -> float:
        """Logit de draft d'une partie, pour la courbe de win chance (best-effort)."""
        return recorded_draft(game, app.state.db_path, roles)

    @app.get("/parties/{game_id}", response_class=HTMLResponse)
    def partie(request: Request, game_id: int):
        champions, now = Champions(app.state.assets), datetime.now(timezone.utc)
        page = coaching(
            lambda repo: game_page(repo, game_id, champions, load_model(), now, draft_of=draft_of),
            lambda: None,
        )
        if page is None:
            return render(
                request,
                "erreur.html",
                404,
                title="Partie introuvable",
                detail=f"La partie {game_id} n'est pas dans les parties capturées.",
            )
        return render(request, "partie.html", g=page, review=False)

    @app.get("/parties/{game_id}/lp", response_class=HTMLResponse)
    def partie_lp(request: Request, game_id: int):
        """L'encart LP seul, relu par `coaching.js` à l'événement `rank_captured` (SPEC-45) ; vide pour
        une partie inconnue ou sans photo, jamais une 404 qui casserait l'encart."""
        view = coaching(lambda repo: game_lp(repo, game_id), lambda: None)
        return templates.TemplateResponse(
            request, "partials/lp_gain.html", {"g": {"game_id": game_id, "lp": view}}
        )

    @app.get("/profil", response_class=HTMLResponse)
    def profil(request: Request):
        return screen(request, "profil.html", lambda: read_profile(proxy))

    @app.get("/historique", response_class=HTMLResponse)
    def historique(request: Request):
        champions, now = Champions(app.state.assets), datetime.now(timezone.utc)
        return screen(
            request,
            "historique.html",
            lambda: read_history(proxy, captured_ids(), champions, now),
        )

    @app.get("/historique/{game_id}", response_class=HTMLResponse)
    def historique_partie(request: Request, game_id: int):
        champions, now = Champions(app.state.assets), datetime.now(timezone.utc)
        return screen(
            request,
            "historique_partie.html",
            lambda: read_game(proxy, game_id, captured_ids(), champions, now),
        )

    @app.get("/collection", response_class=HTMLResponse)
    def collection(request: Request, vue: str = "champions", role: Optional[str] = None):
        champions = Champions(app.state.assets)
        vue = vue if vue in dict(VIEWS) else "champions"
        return screen(
            request, "collection.html", lambda: read_collection(proxy, vue, role, champions)
        )

    def pool_body(selected: Optional[str], notice: Optional[str] = None) -> dict:
        return pools_view(PoolManager(), selected, champion_names(app.state.db_path), notice)

    @app.get("/pool", response_class=HTMLResponse)
    def pool_page(request: Request, nom: Optional[str] = None):
        return render(request, "pool.html", v=pool_body(nom))

    # Déclarée avant `/pool/{action}` : même si `{action}` ne capte pas les `/`, l'ordre reste la règle.
    @app.get("/pool/suggestions")
    def pool_suggestions(poste: Optional[str] = None):
        """Ancienne adresse de l'écran Suggestions (SPEC-49, SPEC-50) : redirection vers `/meta` (SPEC-51),
        avec le poste s'il est valide."""
        target = f"/meta?poste={poste}" if poste in scraping_config.LANES else "/meta"
        return RedirectResponse(target, status_code=303)

    @app.get("/pool/arbre", response_class=HTMLResponse)
    async def pool_tree_fragment(request: Request, nom: str = ""):
        """Arbre de décision du pool `nom` (SPEC-54), chargé après l'écran Pool. Pool inconnu : 404.
        Sans poste pour le pool, ou base illisible, le fragment l'explique à la place de l'arbre."""

        def work() -> Optional[dict]:
            manager = PoolManager()
            pool = manager.get_pool(nom)
            if pool is None:
                return None
            lane = pool_lane(pool, app.state.db_path)
            tree = tree_view(app.state.db_path, lane, pool.champions, Champions(app.state.assets))
            if tree is None:
                if lane is None:
                    return {"t": None, "message": "Aucun poste pour ce pool"}
                if not pool.champions:
                    return {"t": None, "message": "Pool vide"}
                return {"t": None, "message": DB_UNAVAILABLE}
            return {"t": tree, "message": None}

        view = await in_thread(work)
        if view is None:
            return Response(status_code=404)
        return templates.TemplateResponse(request, "partials/pool_tree.html", view)

    @app.post("/meta/generer", response_class=HTMLResponse)
    async def meta_generate(request: Request):
        """Calcule le pool généré du poste (SPEC-50), en cache ; sans écriture dans les pools. Un refus
        (pas assez de champions, base illisible) s'affiche dans le panneau (200)."""
        fields = await form_fields(request)
        poste, taille, mode = (
            fields.get("poste", ""),
            fields.get("taille", ""),
            fields.get("mode", ""),
        )

        def work() -> dict:
            notice = None
            try:
                require_generated(app.state.db_path, poste, taille, mode)
            except Refusal as refusal:
                notice = str(refusal)
            return aside_view(
                PoolManager(),
                app.state.db_path,
                poste,
                Champions(app.state.assets),
                notice,
                size=taille,
                mode=mode,
            )

        view = await in_thread(work)
        return templates.TemplateResponse(request, "partials/meta_aside.html", {"v": view})

    @app.post("/meta/creer", response_class=HTMLResponse)
    async def meta_create(request: Request):
        """Crée le pool généré « <POSTE> GÉNÉRÉ <date> » au rôle du poste, l'enregistre puis le désigne
        au poste ; la commande `pool <nom>` n'est pas déposée (le pool neuf n'est jamais le pool par
        défaut). Un refus s'affiche dans le panneau (200)."""
        fields = await form_fields(request)
        poste, taille, mode = (
            fields.get("poste", ""),
            fields.get("taille", ""),
            fields.get("mode", ""),
        )

        def work() -> dict:
            manager = PoolManager()
            notice = None
            try:
                name, notice = create_generated(manager, app.state.db_path, poste, taille, mode)
                if not manager.save_custom_pools(recalculate_bans=False):
                    raise Refusal("Pools non enregistrés")
                if not save_role_pool(poste, name):
                    raise Refusal("Préférences non enregistrées")
            except Refusal as refusal:
                notice = str(refusal)
            return aside_view(
                PoolManager(),
                app.state.db_path,
                poste,
                Champions(app.state.assets),
                notice,
                size=taille,
                mode=mode,
            )

        view = await in_thread(work)
        return templates.TemplateResponse(request, "partials/meta_aside.html", {"v": view})

    @app.post("/meta/exclure", response_class=HTMLResponse)
    async def meta_exclude(request: Request):
        """Exclut `champion` du générateur du poste (`retirer=1` le rétablit) : il disparaît des cartes
        et du pool généré. Un refus s'affiche dans le panneau (200)."""
        fields = await form_fields(request)
        poste, taille, mode = (
            fields.get("poste", ""),
            fields.get("taille", ""),
            fields.get("mode", ""),
        )
        champion, retirer = fields.get("champion", ""), fields.get("retirer", "0")

        def work() -> dict:
            notice = None
            try:
                notice = exclude_champion(app.state.db_path, poste, champion, retirer == "1")
            except Refusal as refusal:
                notice = str(refusal)
            return aside_view(
                PoolManager(),
                app.state.db_path,
                poste,
                Champions(app.state.assets),
                notice,
                size=taille,
                mode=mode,
            )

        view = await in_thread(work)
        return templates.TemplateResponse(request, "partials/meta_aside.html", {"v": view})

    @app.post("/meta/prendre", response_class=HTMLResponse)
    async def meta_take(request: Request):
        """Remplace `sortant` par `entrant` dans le pool du poste, enregistré comme un édit de l'écran
        Pool (bans effacés, `pool <nom>` déposé si c'est le pool par défaut). Un refus s'affiche dans le
        panneau (200)."""
        fields = await form_fields(request)
        poste, entrant, sortant = (
            fields.get("poste", ""),
            fields.get("entrant", ""),
            fields.get("sortant", ""),
        )

        def work() -> dict:
            manager = PoolManager()
            try:
                notice, pool_name = accept_swipe(
                    manager, app.state.db_path, poste, entrant, sortant
                )
                if not manager.save_custom_pools(recalculate_bans=False):
                    raise Refusal("Pools non enregistrés")
            except Refusal as refusal:
                notice = str(refusal)
            else:
                forget_bans(app.state.db_path, pool_name)
                active = active_pool_name(manager)
                if commands is not None and active and active == pool_name:
                    commands(f"pool {active}")
            return aside_view(
                PoolManager(), app.state.db_path, poste, Champions(app.state.assets), notice
            )

        view = await in_thread(work)
        return templates.TemplateResponse(request, "partials/meta_aside.html", {"v": view})

    @app.post("/meta/passer", response_class=HTMLResponse)
    async def meta_pass(request: Request):
        """Passe `entrant` pour le poste jusqu'à la prochaine mise à jour des données ; sans écriture
        dans les pools."""
        fields = await form_fields(request)
        poste, entrant = fields.get("poste", ""), fields.get("entrant", "")

        def work() -> dict:
            try:
                notice = pass_card(app.state.db_path, poste, entrant)
            except Refusal as refusal:
                notice = str(refusal)
            return aside_view(
                PoolManager(), app.state.db_path, poste, Champions(app.state.assets), notice
            )

        view = await in_thread(work)
        return templates.TemplateResponse(request, "partials/meta_aside.html", {"v": view})

    @app.post("/pool/{action}", response_class=HTMLResponse)
    async def pool_action(request: Request, action: str, name: str = "", arg: str = ""):
        """Choisit le pool par défaut, désigne un pool pour un poste (`role`, `arg` = lane), crée, duplique,
        supprime un pool ou y ajoute/retire un champion ; un refus s'affiche dans le corps de l'écran (200),
        jamais en erreur. `actif` et `role` ne touchent qu'aux préférences (ni `champion_pools.json`, ni
        bans effacés) ; `role` ne dépose aucune commande au Live Coach. Un nom saisi arrive dans le corps
        du formulaire htmx (lu à la main : `Form` demanderait python-multipart)."""
        typed = parse_qs((await request.body()).decode("utf-8", "replace")).get("arg", [""])[0]

        prefs_only = action in ("actif", "role")

        def work() -> dict:
            manager = PoolManager()
            names = champion_names(app.state.db_path)
            try:
                notice, selected = edit_pool(manager, action, name, names, arg or typed)
                if not prefs_only and not manager.save_custom_pools(recalculate_bans=False):
                    raise Refusal("Pools non enregistrés")
            except Refusal as refusal:
                notice, selected = str(refusal), name
            else:
                if not prefs_only:
                    forget_bans(app.state.db_path, name)
                # Le Live Coach recharge le pool actif dès sa prochaine draft, sans redémarrage.
                active = active_pool_name(manager)
                if action != "role" and commands is not None and active and active == name:
                    commands(f"pool {active}")
            return pools_view(manager, selected, names, notice)

        view = await in_thread(work)
        return templates.TemplateResponse(request, "partials/pool_body.html", {"v": view})

    @app.get("/lobby", response_class=HTMLResponse)
    def lobby_page(request: Request):
        return screen(request, "lobby.html", lambda: read_lobby(proxy))

    @app.get("/lobby/etat", response_class=HTMLResponse)
    def lobby_state(request: Request):
        """Le corps de l'écran, relu par `lobby.js` aux événements du LCU."""
        return screen(request, "partials/lobby_body.html", lambda: read_lobby(proxy))

    def lobby_action(action: Callable[[], Any]):
        try:
            return action()
        except Refusal as refusal:
            return JSONResponse({"detail": str(refusal)}, status_code=409)
        except (KeyError, TypeError, ValueError, IndexError, AttributeError):
            return JSONResponse({"detail": "Réponse inattendue du client LoL"}, status_code=409)

    @app.post("/lobby/creer")
    def lobby_create(queue_id: int):
        """Ouvre un lobby pour une file proposée ; refusé (409) hors phase ou hors liste, sans écriture."""
        return lobby_action(lambda: create_lobby(proxy, queue_id))

    @app.post("/lobby/quitter")
    def lobby_leave():
        return lobby_action(lambda: leave_lobby(proxy))

    @app.post("/lobby/postes")
    def lobby_positions(first: str, second: str):
        return lobby_action(lambda: set_positions(proxy, first, second))

    @app.get("/file/state")
    def file_status() -> dict:
        """Ce que la barre de titre affiche : lancer la file, la recherche en cours (temps, estimation)."""
        try:
            return file_state(proxy)
        except (KeyError, TypeError, ValueError, IndexError, AttributeError):
            # forme inattendue du lobby après un patch : rien à proposer, pas une 500 toutes les 4 s
            return {"phase": None, "in_lobby": False, "can_start": False, "searching": False}

    @app.post("/file/lancer")
    def file_start():
        """Lance la recherche du lobby ; refusé (409) hors lobby, hors chef de groupe, ou déjà en file."""
        return lobby_action(lambda: start_search(proxy))

    @app.post("/file/annuler")
    def file_cancel():
        """Annule la recherche ; refusé (409) hors recherche, jamais pendant une partie trouvée."""
        return lobby_action(lambda: cancel_search(proxy))

    @app.get("/social", response_class=HTMLResponse)
    def social(request: Request):
        """Amis, statuts et conversations : lecture seule, aucune route d'écriture (SPEC-21 §2)."""
        champions = Champions(app.state.assets)
        return screen(request, "social.html", lambda: read_social(proxy, champions))

    def ingame_view() -> dict:
        """L'état de la partie (sujet `ingame`) et l'analyse de la dernière draft (sujet `game`)."""
        latest = (lambda topic: bus.latest(topic)) if bus is not None else (lambda topic: None)
        analysis = latest("game")
        items = app.state.assets.items() if (analysis or {}).get("loadout") else {}
        champions = Champions(app.state.assets) if analysis else None
        return en_partie_view(latest("ingame"), analysis, items, champions, latest("players"))

    @app.get("/en-partie", response_class=HTMLResponse)
    def en_partie(request: Request):
        """La partie en cours : win chance, analyse de la draft. Lecture seule, aucune route d'écriture."""
        return render(request, "en_partie.html", v=ingame_view())

    @app.get("/en-partie/stage", response_class=HTMLResponse)
    def en_partie_stage(request: Request):
        """Le corps de l'écran, relu par `en_partie.js` à chaque événement du sujet `ingame`."""
        return templates.TemplateResponse(
            request, "partials/en_partie_stage.html", {"v": ingame_view()}
        )

    @app.get("/postgame", response_class=HTMLResponse)
    def postgame(request: Request):
        """La revue de la dernière partie capturée ; le client y bascule à l'événement `game_captured`."""
        champions, now = Champions(app.state.assets), datetime.now(timezone.utc)

        def latest(repo: CoachingRepository) -> Optional[dict]:
            game_id = repo.latest_game_id()
            return (
                game_page(
                    repo, game_id, champions, load_model(), now, review=True, draft_of=draft_of
                )
                if game_id
                else None
            )

        return render(request, "partie.html", g=coaching(latest, lambda: None), review=True)

    def draft_snapshot() -> Optional[dict]:
        return bus.latest("draft") if bus is not None else None

    def locked_skins(snapshot: Optional[dict]):
        """Les skins du champion que j'ai verrouillé (lus dans le LCU), None sinon ou client fermé."""
        me = next((p for p in (snapshot or {}).get("allies", []) if p["is_local"]), None)
        return skin_book.skins(me["champion_id"]) if me and me["champion_id"] else None

    @app.get("/draft", response_class=HTMLResponse)
    def draft_page(request: Request):
        snapshot = draft_snapshot()
        view = stage_view(snapshot, app.state.assets, intro=True, skins=locked_skins(snapshot))
        return render(
            request,
            "draft.html",
            v=view,
            stage_size=client_config.DRAFT_STAGE_SIZE,
            updating=app.state.update_job.running,
        )

    @app.get("/draft/stage", response_class=HTMLResponse)
    def draft_stage(request: Request):
        """Le contenu synchronisé de l'écran, rechargé par le script à chaque snapshot du bus."""
        snapshot = draft_snapshot()
        view = stage_view(snapshot, app.state.assets, skins=locked_skins(snapshot))
        return templates.TemplateResponse(
            request,
            "partials/draft_stage.html",
            {"v": view, "updating": app.state.update_job.running},
        )

    @app.post("/draft/skin")
    def draft_skin(skin_id: int):
        """Écrit le skin choisi dans le champ select ; refusé (409) s'il n'est pas possédé."""
        me = next((p for p in (draft_snapshot() or {}).get("allies", []) if p["is_local"]), None)
        try:
            if not me or not me["champion_id"]:
                raise Refusal("Verrouille d'abord ton champion")
            return select_skin(proxy, skin_book, me["champion_id"], skin_id)
        except Refusal as refusal:
            return JSONResponse({"detail": str(refusal)}, status_code=409)

    @app.get("/draft/champions", response_class=HTMLResponse)
    def draft_champions(request: Request):
        """Le grimoire des champions, ouvert par le script au clic."""
        view = grimoire_view(draft_snapshot(), app.state.assets)
        return templates.TemplateResponse(request, "partials/draft_grimoire.html", {"g": view})

    @app.get("/found/state")
    def found_state() -> dict:
        """Phase du client LoL et compte à rebours de la partie trouvée."""
        return found.state(proxy)

    @app.post("/found/{name}")
    def found_answer(name: str):
        """Accepte ou refuse la partie trouvée ; refusé (409) hors de la file trouvée."""
        try:
            return found.answer(proxy, name)
        except Refusal as refusal:
            return JSONResponse({"detail": str(refusal)}, status_code=409)

    @app.get("/draft/runes")
    def draft_runes() -> dict:
        """Arbres de runes, fragments et sorts, pour la page de runes et son éditeur."""
        return runes_payload(app.state.assets.rune_styles())

    @app.get("/draft/loadout")
    def draft_loadout(champion_id: int) -> dict:
        """La page de runes, les sorts et les objets prévus pour ce champion (OneTricks, ou déjà dans le client)."""
        snapshot = draft_snapshot()
        if not snapshot:
            return {"available": False, "reason": "Pas de champ select en cours"}
        return loadout_plan(snapshot, champion_id, app.state.assets.rune_styles())

    @app.get("/draft/loadout/pages")
    def draft_loadout_pages(champion_id: int) -> dict:
        """Les trois pages de runes OneTricks au choix pour ce champion, avec leurs parts."""
        snapshot = draft_snapshot()
        if not snapshot:
            return {"available": False, "reason": "Pas de champ select en cours"}
        return loadout_pages(snapshot, champion_id, app.state.assets.rune_styles())

    @app.get("/draft/plan", response_class=HTMLResponse)
    def draft_plan(request: Request, champion_id: int = 0) -> HTMLResponse:
        """Plan de jeu compact de ce champion contre mon vis-à-vis de lane (SPEC-58 §4.6). Fragment vide
        si rien à montrer ; jamais d'erreur, la colonne loadout ne doit pas casser."""
        try:
            snapshot = draft_snapshot()
            lane = (snapshot or {}).get("local_role")
            if lane not in scraping_config.LANES:
                return HTMLResponse("")
            duel = duel_of(snapshot, champion_id)  # hors du bloc read_only : peut lire le réseau
            with read_only(app.state.db_path) as db:
                conn = db.connection
                opponent = id_of_name(conn, snapshot.get("versus"))
                indices = load_indices(conn)
                view = plan_view(
                    resolve(conn, champion_id, lane, opponent),
                    expected(indices, lane, champion_id, opponent) if opponent else [],
                    _names(conn),
                    champion=champion_id,
                    opponent=opponent,
                    duel=duel,
                )
            if not view["champion"]:
                return HTMLResponse("")
            return render(request, "partials/plan_compact.html", v=view, lane=lane)
        except Exception:  # pylint: disable=broad-exception-caught
            return HTMLResponse("")

    def tell_live_coach(line: str) -> bool:
        return commands is not None and commands(line)

    @app.post("/draft/loadout/manual")
    def draft_loadout_manual(on: int):
        """La page est modifiée à la main (l'import du lock-in s'efface) ou rétablie (il reprend)."""
        if not tell_live_coach("loadout manual" if on else "loadout auto"):
            return JSONResponse({"detail": "Live Coach inactif"}, status_code=503)
        return Response(status_code=204)

    @app.post("/draft/loadout/send")
    def draft_loadout_send(
        primary: int, sub: int, perks: str, shards: str, spell1: int, spell2: int
    ):
        """Écrit la page et les sorts choisis dans le client ; ils priment alors sur l'import du lock-in."""
        styles = app.state.assets.rune_styles()
        try:
            ids = [int(x) for x in perks.split(",")]
            fragments = [int(x) for x in shards.split(",")]
            page = (
                normalize_page(styles, primary, sub, ids, fragments)
                if len(ids) == 6 and len(set(ids)) == 6
                else None
            )
            if page is None:
                raise Refusal("Page de runes incomplète")
            snapshot = draft_snapshot() or {}
            me = next((p for p in snapshot.get("allies", []) if p["is_local"]), None)
            shown = next(
                (
                    c
                    for c in snapshot.get("champions", [])
                    if me and c["champion_id"] == (me["champion_id"] or me["hover_id"])
                ),
                None,
            )
            label = (
                f"{shown['champion']} {snapshot.get('local_role') or ''}".strip()
                if shown
                else "Page"
            )
            outcome = send_loadout(proxy, styles, page, [spell1, spell2], label)
        except ValueError:
            return JSONResponse({"detail": "Identifiants de runes illisibles"}, status_code=409)
        except Refusal as refusal:
            return JSONResponse({"detail": str(refusal)}, status_code=409)
        tell_live_coach("loadout manual")
        return outcome

    @app.post("/draft/action/{name}")
    def draft_action(name: str, champion_id: int):
        """Survoler, verrouiller ou bannir ; refusé (409) hors phase et hors tour, sans écriture."""
        try:
            return run_draft_action(proxy, name, champion_id)
        except Refusal as refusal:
            return JSONResponse({"detail": str(refusal)}, status_code=409)

    @app.post("/draft/swap/{kind}/{action}")
    def draft_swap(kind: str, action: str, cell_id: int):
        """Demander, accepter, refuser ou annuler un échange ; refusé (409) si la session ne le liste
        pas dans l'état attendu. L'`id` de l'échange vient de la session, jamais du front."""
        try:
            return run_draft_swap(proxy, kind, action, cell_id)
        except Refusal as refusal:
            return JSONResponse({"detail": str(refusal)}, status_code=409)

    @app.post("/draft/role")
    def draft_role(champion: str, lane: str):
        """Corrige le rôle d'un champion : la commande `r` du Live Coach, appliquée à son prochain tour."""
        try:
            line = role_command(champion, lane)
        except Refusal as refusal:
            return JSONResponse({"detail": str(refusal)}, status_code=409)
        if commands is None or not commands(line):
            return JSONResponse({"detail": "Live Coach inactif"}, status_code=503)
        return Response(status_code=204)

    @app.post("/strategies/active")
    def strategy_active(name: str):
        """Choisit la stratégie active, mémorisée et déposée chez le Live Coach (bascule de la draft,
        SPEC-46). Sans Live Coach, elle vaudra à sa prochaine draft. Nom inconnu : 409, sans écriture.
        """
        _, custom = load_strategies()
        known = {s.name.casefold(): s.name for s in all_strategies(custom)}
        active = known.get(name.casefold())
        if active is None:
            return JSONResponse({"detail": f"Stratégie inconnue : {name}"}, status_code=409)
        if not save_active_strategy(active):
            return JSONResponse({"detail": "Préférences non enregistrées"}, status_code=409)
        if commands is not None:
            commands(f"strategy {active}")
        return Response(status_code=204)

    @app.get("/strategies", response_class=HTMLResponse)
    def strategies_page(request: Request, nom: Optional[str] = None):
        return render(request, "strategies.html", v=strategies_view(nom))

    @app.post("/strategies/{action}", response_class=HTMLResponse)
    async def strategy_action(request: Request, action: str, name: str = ""):
        """Écran Stratégies (SPEC-46 §4.6) : `actif`, `dupliquer`, `modifier`, `supprimer`. Un refus
        s'affiche dans le corps de l'écran (200), sans écriture. Le Live Coach reçoit `strategy <nom>`
        quand la stratégie active change, ou quand la sienne est modifiée ou supprimée. Déclarée après
        `/strategies/active` (bascule de la draft), qui garde son chemin."""
        form = {
            key: values[0]
            for key, values in parse_qs(
                (await request.body()).decode("utf-8", "replace"), keep_blank_values=True
            ).items()
        }

        def work() -> dict:
            was_active = active_strategy_name()
            try:
                notice, selected = edit_strategy(action, name, form)
            except Refusal as refusal:
                notice, selected = str(refusal), name
            else:
                touches_active = action == "actif" or (
                    action in ("modifier", "supprimer") and was_active.casefold() == name.casefold()
                )
                if commands is not None and touches_active:
                    commands(f"strategy {active_strategy_name()}")
            return strategies_view(selected, notice)

        view = await in_thread(work)
        return templates.TemplateResponse(request, "partials/strategies_body.html", {"v": view})

    @app.get("/assets/{kind}/{name:path}")
    def asset(kind: str, name: str):
        """Image de Data Dragon depuis le cache ; absente, un emplacement neutre (jamais d'erreur)."""
        store: Assets = app.state.assets
        if not store.accepts(kind, name):
            return JSONResponse({"detail": "ressource inconnue"}, status_code=404)
        data = store.image(kind, name)
        if data is None:
            return Response(
                PLACEHOLDER, media_type="image/gif", headers={"Cache-Control": "no-store"}
            )
        media_type = "image/jpeg" if name.endswith(".jpg") else "image/png"
        cache = f"max-age={client_config.ASSETS_BROWSER_CACHE_S}"
        return Response(data, media_type=media_type, headers={"Cache-Control": cache})

    @app.get("/_motion", response_class=HTMLResponse)
    def banc_motion(request: Request):
        return render(
            request,
            "motion_bench.html",
            budget_ms=client_config.MOTION_BUDGET_MS,
            scene_s=client_config.MOTION_BENCH_SCENE_S,
        )

    @app.post("/prefs/motion")
    def prefs_motion(mode: str):
        if mode not in client_config.MOTION_MODES:
            return JSONResponse({"detail": "mode inconnu"}, status_code=400)
        if not save_motion(mode):
            return JSONResponse({"detail": "préférences non enregistrées"}, status_code=500)
        return Response(status_code=204)

    @app.get("/etat/client", response_class=HTMLResponse)
    def etat_client(request: Request):
        return render(request, "partials/client_state.html")

    @app.get("/events")
    async def events(request: Request):
        """Flux SSE du bus : un événement par message, nommé d'après son sujet (`?topic=` répété)."""
        if bus is None:
            return JSONResponse({"detail": "bus absent (mode console)"}, status_code=404)
        topics = request.query_params.getlist("topic") or None

        async def stream():
            with bus.subscribe(topics) as subscription:
                while True:
                    item = await anyio.to_thread.run_sync(
                        subscription.get, client_config.SSE_POLL_S, abandon_on_cancel=True
                    )
                    if item is not None:
                        yield {"event": item[0], "data": json.dumps(item[1], default=str)}

        return EventSourceResponse(stream(), ping=client_config.SSE_PING_S)

    return app
