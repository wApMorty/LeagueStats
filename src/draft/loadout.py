"""Build OneTricks importée dans le client au lock-in (SPEC-15, ADR-003).

Deux pages par draft au plus : (champion, lane) au lock-in, puis (champion,
lane, adversaire) quand l'adversaire direct est locké. On y lit l'agrégat de
l'onglet ALL (tous premiers items, fenêtre des 500 dernières parties de
one-tricks) embarqué dans le JSON Next.js de la page (``__NEXT_DATA__``) : il
n'y a pas d'API documentée, donc tout écart de structure donne ``None`` plutôt
qu'une exception dans la boucle de draft.

La page du duel ne remplace pas la build générale : elle n'y substitue que ce
qu'elle sur-représente significativement (SPEC-15 §3.2.1), parce que sur ~40
parties la build la plus jouée du duel diffère surtout par le bruit.
"""

import json
import math
import re
import threading
from collections import Counter
from dataclasses import dataclass, replace
from typing import Dict, List, Optional, Tuple

import requests

from ..config_constants import draft_config
from ..constants import normalize_champion_name_for_onetricks

ONETRICKS_BUILD_URL = "https://www.onetricks.gg/champions/builds/{}"
# Lanes internes -> paramètre ?role= d'OneTricks ("mid"/"bot"/"supp" au lieu de
# "middle"/"bottom"/"support" ; top et jungle sont identiques). Un autre nom donne une 404.
LANE_TO_ONETRICKS_ROLE = {"middle": "mid", "bottom": "bot", "support": "supp"}
_NEXT_DATA = re.compile(r'<script id="__NEXT_DATA__"[^>]*>(.*?)</script>', re.S)

# (champion, lane, adversaire) -> page ; adversaire None = page générale.
PageKey = Tuple[str, Optional[str], Optional[str]]
# Une suite du core : (item, part des parties du core, parties).
PathItem = Tuple[int, float, int]
# Ordre des compétences : (maximisation en indices de "QWER", part des parties, montée en lettres).
Skills = Tuple[Tuple[int, ...], float, Tuple[str, ...]]
SKILL_KEYS = "QWER"
# Composant « Boots » (id Riot) : acheté tôt, il ne compte pas dans le rang des bottes (SPEC-56).
BOOTS_COMPONENT = 1001

# Catégories comparées au duel, chacune comme une unité : (nom, clé OneTricks).
CATEGORIES = (
    ("Keystone", "popKeystone"),
    ("Départ", "startingItems"),
    ("Core", "popCore"),
    ("Bottes", "boots"),
    ("Sorts", "sSpells"),
)
# Composants d'items choisis un à un (substituables au duel) : (catégorie, clé).
_ITEM_CHOICES = (("Départ", "startingItems"), ("Core", "popCore"), ("Bottes", "boots"))
# Emplacements de la page de runes comparés au duel, keystone inchangée
# (§3.2.2) : chaque rangée primaire, et l'arbre secondaire avec ses 2 runes.
RUNE_SLOTS = ("Rune 1", "Rune 2", "Rune 3")
SECONDARY = "Secondaire"


@dataclass(frozen=True)
class Build:
    """Ce qu'on pousse dans le client, en identifiants Riot."""

    primary_style: int
    sub_style: int
    # Les 6 runes dans l'ordre de OneTricks (triées par id, pas par
    # emplacement) : apply_build les ordonne si le LCU l'exige.
    perks: Tuple[int, ...]
    shards: Tuple[int, ...]
    item_blocks: Tuple[Tuple[str, Tuple[int, ...]], ...]  # (titre, items)
    spells: Tuple[int, int]
    games: int  # parties one-tricks derrière la page, pour la console
    path_games: int = 0  # parties du core derrière « Situationnels » (SPEC-31) ; 0 = repli
    skills: Optional[Skills] = None  # SPEC-56 : None si la page ne publie pas l'ordre
    boots: Tuple[int, ...] = ()  # SPEC-56 : bottes retenues puis alternatives publiées


@dataclass(frozen=True)
class Substitution:
    """Un composant de la build générale remplacé pour le duel."""

    category: str
    old: Tuple[int, ...]
    new: Tuple[int, ...]
    duel_share: float
    general_share: float  # majorant si l'option n'est pas publiée en général
    general_listed: bool
    duel_games: int


def fetch_page(
    champion: str, lane: Optional[str], opponent: Optional[str] = None
) -> Optional[dict]:
    """``pageProps`` de la page OneTricks, ou None (réseau, 429, page inattendue)."""
    params = {}
    if lane:
        params["role"] = LANE_TO_ONETRICKS_ROLE.get(lane, lane)
    if opponent:
        params["matchup"] = normalize_champion_name_for_onetricks(opponent)
    try:
        response = requests.get(
            ONETRICKS_BUILD_URL.format(normalize_champion_name_for_onetricks(champion)),
            params=params,
            headers={"User-Agent": draft_config.LOADOUT_USER_AGENT},
            timeout=draft_config.LOADOUT_TIMEOUT_SECONDS,
        )
        response.raise_for_status()
        return json.loads(_NEXT_DATA.search(response.text).group(1))["props"]["pageProps"]
    except (requests.RequestException, AttributeError, ValueError, KeyError, TypeError):
        return None


def _trim(page: dict) -> dict:
    """Ne garde de ``pageProps`` que l'onglet ALL et les noms (~250 Ko -> quelques Ko)."""

    def names(table: Optional[dict]) -> Dict[str, str]:
        return {key: value.get("name", key) for key, value in (table or {}).items()}

    trimmed = {
        "firstItemStats": {"all": {"all": page["firstItemStats"]["all"]["all"]}},
        "patchStats": page["patchStats"],
        "itemData": names(page.get("itemData")),
        "summonerSpells": names(page.get("summonerSpells")),
        "runes": {"subStyle": (page.get("runes") or {}).get("subStyle") or {}},
    }
    duel = _duel_summary(page)
    if duel is not None:
        trimmed["matchupSummary"] = duel
    return trimmed


def _duel_summary(page: dict) -> Optional[dict]:
    """Résumé du duel de la page (SPEC-59) : ``selected`` et ses courbes, None sans duel.

    Les builds n'en dépendent pas : une structure inattendue donne None ou ``frame`` None, jamais
    d'exception.
    """
    summary = page.get("matchupSummary")
    selected = summary.get("selected") if isinstance(summary, dict) else None
    if not isinstance(selected, dict):
        return None
    frames = (summary.get("charts") or {}).get("frames") or {}
    frame = frames.get(selected.get("id")) if isinstance(frames, dict) else None
    return {"selected": selected, "frame": frame}


_pages: Dict[PageKey, dict] = {}
# /draft/plan et /draft/loadout demandent la même page en même temps : une seule requête.
# ponytail: verrou global (deux pages par draft), un verrou par clé si des pages se chargent en masse.
_pages_lock = threading.Lock()


def get_page(champion: str, lane: Optional[str], opponent: Optional[str] = None) -> Optional[dict]:
    """Page réduite, une seule requête par clé et par session.

    Seuls les succès sont mis en cache : un échec (429 passager) sera retenté
    au prochain déclenchement, qui n'a lieu qu'une fois par clé et par draft.
    """
    key = (champion, lane, opponent)
    with _pages_lock:
        if key not in _pages:
            page = fetch_page(champion, lane, opponent)
            try:
                _pages[key] = _trim(page)
            except (KeyError, TypeError, AttributeError):
                return None
        return _pages[key]


def _core_path(
    stats: dict, games: int, core: Tuple[int, ...], filtered: bool = True
) -> Optional[List[PathItem]]:
    """Suites du core (3e à 5e items), de la plus à la moins prise (SPEC-31 §4.2).

    ``stats`` : agrégat ALL de la page, ``games`` : ses parties. Le core est repéré par
    égalité exacte dans ``popCore`` ; son indice donne l'entrée de ``popPath``. ``filtered``
    applique ``LOADOUT_PATH_MIN_SHARE`` et ``LOADOUT_PATH_MIN_GAMES`` (bruit de queue).
    None si ``popPath`` est absent, si le core n'est pas listé ou si la structure est inattendue.
    """
    try:
        options = [(_option(raw), float(share)) for raw, share in stats["popCore"]]
        index = [option for option, _ in options].index(core)
        core_share = options[index][1]
        totals: Counter = Counter()
        for rank in stats["popPath"][index]:
            for raw, share in rank:
                totals[int(raw)] += float(share)
        path = [
            (item, total / core_share, round(total * games)) for item, total in totals.most_common()
        ]
    except (KeyError, IndexError, TypeError, ValueError, ZeroDivisionError):
        return None
    if not filtered:
        return path
    return [
        entry
        for entry in path
        if entry[1] >= draft_config.LOADOUT_PATH_MIN_SHARE
        and entry[2] >= draft_config.LOADOUT_PATH_MIN_GAMES
    ]


def _other_core_items(stats: dict, core: Tuple[int, ...]) -> List[int]:
    """Items des options de ``popCore`` autres que ``core``, du core le plus joué au moins joué."""
    return [
        item
        for option, _ in stats.get("popCore") or []
        if _option(option) != core
        for item in _option(option)
    ]


def _read_path(
    pages: List[Tuple[dict, int]], core: Tuple[int, ...], filtered: bool = True
) -> Tuple[Optional[List[PathItem]], int]:
    """Chemin du core sur la première page qui le publie, avec les parties du core derrière.

    ``pages`` : (agrégat ALL, parties), la page générale d'abord (500 parties contre ~40).
    ``(None, 0)`` si aucune page ne le publie.
    """
    for stats, games in pages:
        path = _core_path(stats, games, core, filtered)
        if path is not None:
            share = {_option(raw): share for raw, share in stats["popCore"]}[core]
            return path, round(share * games)
    return None, 0


def _boots_sequence(pages: List[dict], boots: int) -> Optional[List[int]]:
    """Ordre d'achat jusqu'aux bottes (``bootsTimingSequences``) sur la première page qui le publie.

    ``pages`` : agrégats ALL, dans l'ordre de préférence. None si aucune page ne le publie.
    """
    for stats in pages:
        try:
            return [int(item) for item in stats["bootsTimingSequences"][str(boots)]]
        except (KeyError, TypeError, ValueError):
            continue
    return None


def _boots_rank(sequence: List[int], boots: int, core_len: int) -> int:
    """Rang des bottes dans le core : objets achetés avant elles, hors composant Boots, plafonné au core."""
    if boots not in sequence:
        return core_len
    before = [item for item in sequence[: sequence.index(boots)] if item != BOOTS_COMPONENT]
    return min(len(before), core_len)


def _boots_of(stats: dict, chosen: Tuple[int, ...]) -> Tuple[int, ...]:
    """Bottes retenues puis alternatives publiées par la page, sans doublon."""
    published = [item for option, _ in stats.get("boots") or [] for item in _option(option)]
    return tuple(dict.fromkeys((*chosen, *published)))


def _item_blocks(
    stats: dict,
    chosen: Dict[str, Tuple[Tuple[int, ...], float]],
    matchup_items: Tuple[int, ...] = (),
    path: Optional[List[PathItem]] = None,
    matchup_alt: Tuple[int, ...] = (),
    boots_rank: Optional[int] = None,
) -> tuple:
    """Blocs du set, du choix le plus joué aux alternatives, façon Coachless.

    ``chosen`` : option retenue et sa popularité, par catégorie de
    ``_ITEM_CHOICES``. Chaque bloc suivant ne reprend que les items pas encore
    listés ; le départ garde ses doublons (deux potions). ``path`` : suites du
    core choisi (``_core_path``). « Situationnels » n'en contient que des suites ;
    les seconds items des autres cores vont dans « Autres cores », après (un item
    des deux reste situationnel : Death's Dance d'Ambessa, 2026-09-25). Sans
    chemin (None), « Situationnels » garde les items les plus joués.
    ``matchup_items`` : items que le duel sur-représente et qui sont dans le chemin du
    core, en tête de « Situationnels » ; ``matchup_alt`` : ceux qui n'y sont pas mais
    appartiennent à un autre core, en tête de « Autres cores » (``adapt_to_matchup`` les trie).
    ``boots_rank`` : rang d'achat des bottes retenues dans le core (SPEC-56, ``_boots_rank``) ;
    None (séquence non publiée) les place après le core. « Autres bottes » garde les alternatives.
    """
    (start, start_share), (core, core_share), (boots, boots_share) = (
        chosen[category] for category, _ in _ITEM_CHOICES
    )

    def ids(key: str) -> List[int]:
        return [item for option, _ in stats.get(key) or [] for item in _option(option)]

    in_path = [] if path is None else [item for item, _, _ in path]
    if path is None:
        situational = [*matchup_items, *ids("popularItems")]
    else:
        situational = [*matchup_items, *in_path]
    items_of_other_cores = [
        item for item in _other_core_items(stats, core) if path is None or item not in in_path
    ]
    rank = len(core) if boots_rank is None else boots_rank
    core_with_boots = core[:rank] + boots + core[rank:]
    blocks = [(f"Départ ({start_share:.0%})", start)]
    seen = set(start)
    sections = [
        ("Autres départs", ids("startingItems"), None),
        (f"Core ({core_share:.0%}, bottes {boots_share:.0%})", core_with_boots, None),
        ("Autres bottes", ids("boots"), None),
        ("Composants", ids("componentBuildPaths"), None),
        ("Situationnels", situational, draft_config.LOADOUT_SITUATIONAL_ITEMS),
    ]
    if path is not None:
        sections.append(
            (
                "Autres cores",
                [*matchup_alt, *items_of_other_cores],
                draft_config.LOADOUT_ALT_CORE_ITEMS,
            )
        )
    for title, items, limit in sections:
        kept = [item for item in dict.fromkeys(items) if item not in seen][:limit]
        seen.update(kept)
        blocks.append((title, tuple(kept)))
    return tuple(blocks)


def _chosen_items(stats: dict) -> Dict[str, Tuple[Tuple[int, ...], float]]:
    """Option la plus jouée de chaque catégorie d'items, avec sa popularité."""
    return {
        category: (_option(stats[key][0][0]), float(stats[key][0][1]))
        for category, key in _ITEM_CHOICES
    }


def _skill_options(stats: dict) -> Dict[Tuple[int, ...], Tuple[float, Tuple[str, ...]]]:
    """Ordres de maximisation publiés (``maxSkillOrders``) -> (part, montée), du plus joué au moins joué.

    La montée est lue dans le ``skillPaths`` de l'ordre lui-même, à défaut dans celui de la page.
    ``{}`` si la page ne publie rien ou si la structure est inattendue : la build ne doit pas en dépendre.
    """
    try:
        options = {}
        for entry in stats.get("maxSkillOrders") or []:
            paths = entry.get("skillPaths") or stats["skillPaths"]
            levels = tuple(SKILL_KEYS[int(step[0]["skillSlot"]) - 1] for step in paths[0][0])
            options[tuple(int(i) for i in entry["order"])] = (float(entry["playrate"]), levels)
        return options
    except (KeyError, IndexError, TypeError, ValueError, AttributeError):
        return {}


def _top_skills(stats: dict) -> Optional[Skills]:
    """L'ordre des compétences le plus joué de la page, None si elle n'en publie pas."""
    options = _skill_options(stats)
    if not options:
        return None
    order, (share, levels) = next(iter(options.items()))
    return order, share, levels


def _skill_substitution(
    build: Build, general: dict, duel: dict, duel_games: int
) -> Optional[Tuple[Substitution, Skills]]:
    """Ordre de maximisation que le duel sur-représente (SPEC-56), avec l'ordre complet du duel."""
    general_options = _skill_options(general["firstItemStats"]["all"]["all"])
    duel_options = _skill_options(duel["firstItemStats"]["all"]["all"])
    if build.skills is None or not general_options or not duel_options:
        return None
    shares = {order: share for order, (share, _) in general_options.items()}
    ceiling = max(
        min(min(shares.values()), 1.0 - sum(shares.values())),
        1.0 / int(general["patchStats"]["all"]),
    )
    duel_shares = {order: share for order, (share, _) in duel_options.items()}
    sub = _best_option("Compétences", build.skills[0], shares, duel_shares, ceiling, duel_games)
    if sub is None:
        return None
    return sub, (sub.new, sub.duel_share, duel_options[sub.new][1])


def pick_build(page: dict) -> Optional[Build]:
    """La build la plus jouée de la page : keystone, page de runes, items, sorts."""
    try:
        stats = page["firstItemStats"]["all"]["all"]
        keystone = stats["popKeystone"][0][0]
        perks, _, (primary_style, sub_style, _) = stats["popRunes"][str(keystone)][0]
        spell1, spell2 = stats["sSpells"][0][0]
        games = int(page["patchStats"]["all"])
        chosen = _chosen_items(stats)
        core, boots = chosen["Core"][0], chosen["Bottes"][0]
        path, path_games = _read_path([(stats, games)], core)
        sequence = _boots_sequence([stats], boots[0])
        rank = None if sequence is None else _boots_rank(sequence, boots[0], len(core))
        return Build(
            primary_style=int(primary_style),
            sub_style=int(sub_style),
            perks=tuple(int(perk) for perk in perks),
            shards=tuple(int(shard) for shard in stats["popStat"]),
            item_blocks=_item_blocks(stats, chosen, path=path, boots_rank=rank),
            spells=(int(spell1), int(spell2)),
            games=games,
            path_games=path_games,
            skills=_top_skills(stats),
            boots=_boots_of(stats, boots),
        )
    except (KeyError, IndexError, TypeError, ValueError):
        return None


def get_build(champion: str, lane: Optional[str]) -> Optional[Build]:
    """Build générale de (champion, lane)."""
    page = get_page(champion, lane)
    return pick_build(page) if page else None


# ---------- pages de runes au choix (SPEC-38) ----------


@dataclass(frozen=True)
class RunePage:
    """Une page de runes candidate, sans fragments (communs, `popStat`)."""

    primary_style: int
    sub_style: int
    perks: Tuple[int, ...]  # triées par id, comme OneTricks
    # Part des parties de la page générale ; None si non publiée (page 1 adaptée au duel).
    share: Optional[float]
    duel_share: Optional[float]  # part des parties du duel ; None sans duel ou si non publiée


def _published_pages(page: dict) -> List[Tuple[Tuple[int, int, Tuple[int, ...]], float]]:
    """Pages publiées (toutes keystones) : ((principal, secondaire, perks), part), par part décroissante."""
    entries = [
        ((int(primary), int(sub), tuple(sorted(int(perk) for perk in perks))), float(share))
        for keystone_pages in page["firstItemStats"]["all"]["all"]["popRunes"].values()
        for perks, share, (primary, sub, _) in keystone_pages
    ]
    return sorted(entries, key=lambda entry: -entry[1])


def rune_pages(
    general: dict,
    first: Build,
    duel: Optional[dict] = None,
    count: int = draft_config.LOADOUT_RUNE_PAGES,
) -> List[RunePage]:
    """La page de `first` puis les pages publiées les plus jouées, sans doublon ; [] si la page est illisible."""
    try:
        published = _published_pages(general)
        shares = dict(published)
        duel_shares = dict(_published_pages(duel)) if duel else {}
        first_key = (first.primary_style, first.sub_style, tuple(sorted(first.perks)))
        keys = [first_key] + [key for key, _ in published if key != first_key]
        return [
            RunePage(
                primary_style=key[0],
                sub_style=key[1],
                perks=key[2],
                share=shares.get(key),
                duel_share=duel_shares.get(key),
            )
            for key in keys[:count]
        ]
    except (KeyError, IndexError, TypeError, ValueError):
        return []


# ---------- affinage au duel ----------


def _option(raw) -> Tuple[int, ...]:
    """Option OneTricks (id seul ou liste d'ids, en str ou int) -> tuple d'ints."""
    return tuple(int(x) for x in raw) if isinstance(raw, list) else (int(raw),)


def binomial_tail(n: int, p: float, k: int) -> float:
    """P(X >= k) pour X ~ Binomiale(n, p)."""
    return sum(math.comb(n, i) * p**i * (1 - p) ** (n - i) for i in range(k, n + 1))


def _best_option(
    category: str,
    chosen: Tuple[int, ...],
    general: Dict[Tuple[int, ...], float],
    duel: Dict[Tuple[int, ...], float],
    ceiling: float,
    duel_games: int,
) -> Optional[Substitution]:
    """L'option du duel la plus jouée parmi celles que le duel sur-représente.

    ``general`` et ``duel`` : part de chaque option publiée ; ``ceiling`` :
    majorant de la part générale d'une option non publiée.
    """
    best = None
    for option, share in duel.items():
        if option == chosen:
            continue
        p0 = general.get(option, ceiling)
        k = round(share * duel_games)
        if binomial_tail(duel_games, p0, k) >= draft_config.LOADOUT_MATCHUP_ALPHA:
            continue
        if best is None or share > best.duel_share:
            best = Substitution(category, chosen, option, share, p0, option in general, duel_games)
    return best


def _significant(
    category: str, key: str, general: dict, duel: dict, duel_games: int
) -> Optional[Substitution]:
    """Substitution d'une catégorie publiée comme options (keystone, items, sorts)."""
    general_options = general["firstItemStats"]["all"]["all"][key]
    shares = {_option(raw): share for raw, share in general_options}
    # Option non publiée : majorée par la plus petite part publiée et par la
    # masse restante, et jamais sous la résolution de l'échantillon général
    # (sinon une seule partie de duel suffirait à la faire passer).
    ceiling = max(
        min(min(shares.values()), 1.0 - sum(shares.values())),
        1.0 / int(general["patchStats"]["all"]),
    )
    duel_shares = {_option(raw): share for raw, share in duel["firstItemStats"]["all"]["all"][key]}
    chosen = _option(general_options[0][0])
    return _best_option(category, chosen, shares, duel_shares, ceiling, duel_games)


def _matchup_items(general: dict, duel: dict, duel_games: int) -> List[Substitution]:
    """Items que le duel sur-représente significativement, du plus significatif au moins.

    Chaque item est testé seul : ``popularItems`` donne la part des parties
    où il est acheté, pas un choix exclusif. Un item non publié en général est
    majoré par le moins acheté des items publiés.
    """
    general_items = general["firstItemStats"]["all"]["all"].get("popularItems") or []
    shares = {_option(raw): share for raw, share in general_items}
    if not shares:
        return []
    ceiling = max(min(shares.values()), 1.0 / int(general["patchStats"]["all"]))
    found = []
    for raw, share in duel["firstItemStats"]["all"]["all"].get("popularItems") or []:
        item = _option(raw)
        p0 = shares.get(item, ceiling)
        p_value = binomial_tail(duel_games, p0, round(share * duel_games))
        if p_value < draft_config.LOADOUT_MATCHUP_ALPHA:
            sub = Substitution("Situationnels", (), item, share, p0, item in shares, duel_games)
            found.append((p_value, sub))
    return [sub for _, sub in sorted(found, key=lambda pair: pair[0])]


def _rune_table(page: dict) -> Dict[int, Tuple[int, int, str]]:
    """Rune -> (arbre, rangée, nom) ; la rangée 0 est celle des keystones."""
    trees = (page.get("runes") or {}).get("subStyle") or {}
    return {
        rune["id"]: (int(style), row, rune.get("name", str(rune["id"])))
        for style, tree in trees.items()
        for row, slot in enumerate(tree["slots"])
        for rune in slot["runes"]
    }


def _rune_choices(perks, primary: int, table: dict) -> Dict[str, Tuple[int, ...]]:
    """Choix d'une page pour chaque emplacement de ``RUNE_SLOTS`` et ``SECONDARY``."""
    choices = {
        RUNE_SLOTS[table[perk][1] - 1]: (perk,)
        for perk in perks
        if table[perk][0] == primary and table[perk][1]
    }
    choices[SECONDARY] = tuple(sorted(perk for perk in perks if table[perk][0] != primary))
    return choices


def _rune_shares(pages: list, table: dict) -> Dict[str, Counter]:
    """Part de chaque option d'emplacement, déduite des pages publiées.

    ponytail: OneTricks ne publie que ~4 pages par keystone (~70 % des
    parties) ; les parts sont renormalisées par leur somme, en supposant que
    le non-publié se répartit comme le publié (§3.2.2). Borne stricte (part +
    masse restante) si les substitutions se révèlent trop bruitées.
    """
    coverage = sum(share for _, share, _ in pages)
    shares = {category: Counter() for category in (*RUNE_SLOTS, SECONDARY)}
    for perks, share, (primary, _, _) in pages:
        for category, option in _rune_choices(perks, int(primary), table).items():
            shares[category][option] += share / coverage
    return shares


def _rune_substitutions(
    build: Build, general: dict, duel: dict, duel_games: int
) -> List[Substitution]:
    """Emplacements de la page générale que le duel change, à keystone égale."""
    table = _rune_table(general)
    general_stats = general["firstItemStats"]["all"]["all"]
    duel_stats = duel["firstItemStats"]["all"]["all"]
    keystone = str(general_stats["popKeystone"][0][0])
    general_pages = general_stats["popRunes"][keystone]
    duel_pages = duel_stats["popRunes"].get(keystone)
    if not table or not duel_pages:
        return []
    # Le test porte sur les parties du duel jouées avec cette keystone.
    keystone_games = round(duel_games * dict(duel_stats["popKeystone"]).get(keystone, 0.0))
    # Rune non publiée : pas plus jouée que la moins jouée des pages publiées.
    general_shares = [share for _, share, _ in general_pages]
    ceiling = max(
        min(general_shares) / sum(general_shares), 1.0 / int(general["patchStats"]["all"])
    )
    chosen = _rune_choices(build.perks, build.primary_style, table)
    general_options = _rune_shares(general_pages, table)
    duel_options = _rune_shares(duel_pages, table)
    substitutions = (
        _best_option(
            category,
            chosen.get(category, ()),
            general_options[category],
            duel_options[category],
            ceiling,
            keystone_games,
        )
        for category in (*RUNE_SLOTS, SECONDARY)
    )
    return [sub for sub in substitutions if sub is not None]


def adapt_to_matchup(general: dict, duel: dict) -> Optional[Tuple[Build, List[Substitution]]]:
    """Build générale, avec les substitutions significatives du duel (§3.2.1)."""
    build = pick_build(general)
    if build is None:
        return None
    try:
        duel_games = int(duel["patchStats"]["all"])
        substitutions = [
            sub
            for sub in (
                _significant(category, key, general, duel, duel_games)
                for category, key in CATEGORIES
            )
            if sub is not None
        ]
        # SPEC-56 : un core du duel trop peu joué ne remplace pas celui de la page générale.
        substitutions = [
            sub
            for sub in substitutions
            if sub.category != "Core"
            or round(sub.duel_share * sub.duel_games) >= draft_config.LOADOUT_CORE_MIN_GAMES
        ]
        if all(sub.category != "Keystone" for sub in substitutions):
            substitutions = _rune_substitutions(build, general, duel, duel_games) + substitutions
        general_stats = general["firstItemStats"]["all"]["all"]
        chosen = _chosen_items(general_stats)
        table = _rune_table(general)
        runes = _rune_choices(build.perks, build.primary_style, table) if table else {}
        for sub in substitutions:
            if sub.category == "Keystone":
                keystone_pages = duel["firstItemStats"]["all"]["all"]["popRunes"]
                perks, _, (primary_style, sub_style, _) = keystone_pages[str(sub.new[0])][0]
                build = replace(
                    build,
                    primary_style=int(primary_style),
                    sub_style=int(sub_style),
                    perks=tuple(int(perk) for perk in perks),
                )
            elif sub.category == "Sorts":
                build = replace(build, spells=sub.new)
            elif sub.category in runes:
                runes[sub.category] = sub.new
                keystone = next(perk for perk in build.perks if table[perk][1] == 0)
                build = replace(
                    build,
                    sub_style=table[runes[SECONDARY][0]][0],
                    perks=tuple(sorted(sum(runes.values(), (keystone,)))),
                )
            else:
                chosen[sub.category] = (sub.new, sub.duel_share)
        skill_sub = _skill_substitution(build, general, duel, duel_games)
        if skill_sub is not None:
            substitutions.append(skill_sub[0])
            build = replace(build, skills=skill_sub[1])
        matchup = _matchup_items(general, duel, duel_games)
        # SPEC-31 : le core final (peut-être celui du duel) a son chemin lu sur la page
        # générale, sinon sur celle du duel ; un item du duel n'entre en tête que s'il suit le core.
        core = chosen["Core"][0]
        duel_stats = duel["firstItemStats"]["all"]["all"]
        pages = [(general_stats, int(general["patchStats"]["all"])), (duel_stats, duel_games)]
        path, path_games = _read_path(pages, core)
        in_path, in_cores = set(), set()
        for stats, games in pages:
            in_path.update(item for item, _, _ in _core_path(stats, games, core, False) or [])
            in_cores.update(_other_core_items(stats, core))
        if path is None:
            in_path = {sub.new[0] for sub in matchup}  # repli : l'ancien calcul les promeut tous
        followers = tuple(sub.new[0] for sub in matchup if sub.new[0] in in_path)
        elsewhere = tuple(
            sub.new[0] for sub in matchup if sub.new[0] not in in_path and sub.new[0] in in_cores
        )
        # SPEC-56 : le rang des bottes retenues se lit sur le duel s'il le publie, sinon en général.
        boots = chosen["Bottes"][0]
        sequence = _boots_sequence([duel_stats, general_stats], boots[0])
        rank = None if sequence is None else _boots_rank(sequence, boots[0], len(core))
        blocks = _item_blocks(general_stats, chosen, followers, path, elsewhere, rank)
        # Seuls ceux qui atterrissent dans le set le changent (pas un item du core).
        placed = dict(blocks)
        for sub in matchup:
            if sub.new[0] in followers and sub.new[0] in placed["Situationnels"]:
                substitutions.append(sub)
            elif sub.new[0] in elsewhere and sub.new[0] in placed["Autres cores"]:
                substitutions.append(replace(sub, category="Autres cores"))
        build = replace(build, path_games=path_games, boots=_boots_of(general_stats, boots))
        return replace(build, item_blocks=blocks), substitutions
    except (KeyError, IndexError, TypeError, ValueError, ZeroDivisionError):
        return None


def option_name(page: dict, category: str, option: Tuple[int, ...]) -> str:
    """Nom lisible d'une option, pour la console (ids en repli)."""
    if category == "Compétences":
        return " > ".join(SKILL_KEYS[i] for i in option)
    if category in ("Keystone", *RUNE_SLOTS, SECONDARY):
        names = {str(rune): name for rune, (_, _, name) in _rune_table(page).items()}
    else:
        names = page.get({"Sorts": "summonerSpells"}.get(category, "itemData"), {})
    return "+".join(names.get(str(i), str(i)) for i in option)
