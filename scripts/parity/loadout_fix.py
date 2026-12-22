"""Affinage des runes au duel tel que le Rust le fait, pour les sondes de parité.

`src/draft/loadout.py` est l'oracle gelé. Deux défauts y ont été trouvés le 2026-12-22 et corrigés côté
Rust seulement (ADR-005, SPEC-15 §3.2.2) :

- une rune mineure était testée sur toutes les parties du duel jouées avec la keystone, alors que ses
  parts ne viennent que des pages publiées (28 à 83 % de ces parties sur Yorick top) ;
- l'option retenue était la plus jouée des options sur-représentées, même minoritaire au duel.

`corrected` remplace ces deux fonctions pendant une sonde, comme `live_replay` le fait pour ses propres
écarts ; tout le reste de l'oracle est celui du Python.
"""

from contextlib import contextmanager
from typing import Dict, Iterator, List, Optional, Tuple
from unittest import mock

from src.config_constants import draft_config
from src.draft import loadout
from src.draft.loadout import RUNE_SLOTS, SECONDARY, Build, Substitution

Option = Tuple[int, ...]


def _best_option(
    category: str,
    chosen: Option,
    general: Dict[Option, float],
    duel: Dict[Option, float],
    ceiling: float,
    duel_games: int,
) -> Optional[Substitution]:
    """L'option la plus jouée du duel, si le duel la sur-représente et qu'elle n'est pas déjà choisie."""
    if not duel:
        return None
    option = max(duel, key=lambda known: duel[known])
    share = duel[option]
    if duel.get(chosen, -1.0) >= share:
        return None
    p0 = general.get(option, ceiling)
    tail = loadout.binomial_tail(duel_games, p0, round(share * duel_games))
    if tail >= draft_config.LOADOUT_MATCHUP_ALPHA:
        return None
    return Substitution(category, chosen, option, share, p0, option in general, duel_games)


def _rune_substitutions(
    build: Build, general: dict, duel: dict, duel_games: int
) -> List[Substitution]:
    """Emplacements que le duel change, testés sur les seules parties des pages publiées."""
    table = loadout._rune_table(general)
    general_stats = general["firstItemStats"]["all"]["all"]
    keystone = str(general_stats["popKeystone"][0][0])
    general_pages = general_stats["popRunes"][keystone]
    duel_pages = duel["firstItemStats"]["all"]["all"]["popRunes"].get(keystone)
    if not table or not duel_pages:
        return []
    published_games = round(duel_games * sum(share for _, share, _ in duel_pages))
    general_shares = [share for _, share, _ in general_pages]
    ceiling = max(
        min(general_shares) / sum(general_shares), 1.0 / int(general["patchStats"]["all"])
    )
    chosen = loadout._rune_choices(build.perks, build.primary_style, table)
    general_options = loadout._rune_shares(general_pages, table)
    duel_options = loadout._rune_shares(duel_pages, table)
    substitutions = (
        _best_option(
            category,
            chosen.get(category, ()),
            general_options[category],
            duel_options[category],
            ceiling,
            published_games,
        )
        for category in (*RUNE_SLOTS, SECONDARY)
    )
    return [sub for sub in substitutions if sub is not None]


@contextmanager
def corrected() -> Iterator[None]:
    """L'oracle avec les deux corrections du Rust, le temps du bloc."""
    with (
        mock.patch.object(loadout, "_best_option", _best_option),
        mock.patch.object(loadout, "_rune_substitutions", _rune_substitutions),
    ):
        yield
