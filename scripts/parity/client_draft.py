"""Sonde `client_draft` : l'écran de draft du client (SPEC-67 §4.3, tâche 362).

`stage_view` (`src/client/draft_view.py`) et `grimoire_view` (`src/client/draft_grimoire.py`) sur les 30
instantanés de la sonde `snapshot` : l'entrée référence le cas (`snapshot`, son numéro dans
`cases/snapshot/`, sans le recopier), la sortie est `{stage, grimoire}`. Le Data Dragon du cas est
déterministe, tiré de la liste `champions` de l'instantané : l'id du portrait est le nom sans espaces
ni apostrophes, `ddragon` renomme (`MonkeyKing`), `missing` retire des champions (« Champion N », sans
portrait). `skins` est la liste du client `LoL` pour le champion verrouillé (`null` : client muet).

`stage.state.loadout` est une empreinte md5 du `signature` Python ; Rust a la sienne (même rôle : dire si
le loadout a changé), `parity_draft.rs` recopie celle du Python avant de comparer. `seals.me.opacity`
est un entier `1` en Python quand le portrait est celui du joueur : `stage_json` l'écrit en flottant
(`1.0`), comme `home_json` pour la carte de rang.
"""

import json
import re
from pathlib import Path
from types import SimpleNamespace
from typing import Any, Iterable

from src.client.draft_grimoire import grimoire_view
from src.client.draft_view import stage_view

SNAPSHOTS = (
    Path(__file__).resolve().parents[2] / "tests" / "fixtures" / "parity" / "cases" / "snapshot"
)
DDRAGON = {
    "62": "MonkeyKing",
    "200": "Belveth",
}  # id de portrait différent du nom affiché


def stage_json(view: dict[str, Any]) -> dict[str, Any]:
    """La vue telle que Rust la porte : l'opacité de mon portrait en flottant."""
    me = (view.get("seals") or {}).get("me")
    if me is not None:
        me["opacity"] = float(me["opacity"])
    return view


def _snapshot(file: Path) -> dict[str, Any]:
    """L'instantané du cas, tel que le Live Coach le publie : les clés de `request_effects` sont des
    numéros de cellule (le JSON les a écrites en texte)."""
    snapshot = json.loads(file.read_text(encoding="utf-8"))["output"]
    advice = snapshot.get("pick_advice")
    if advice and advice.get("request_effects"):
        advice["request_effects"] = {int(k): v for k, v in advice["request_effects"].items()}
    return snapshot


def _assets(snapshot: dict[str, Any], missing: list[int]) -> SimpleNamespace:
    """Le Data Dragon du cas : un champion par entrée de `champions`, hors `missing`."""
    champions = [
        {
            "key": entry["champion_id"],
            "id": DDRAGON.get(
                str(entry["champion_id"]),
                re.sub(r"[^A-Za-z0-9]", "", entry["champion"]),
            ),
            "name": entry["champion"],
            "tags": [],
        }
        for entry in snapshot["champions"]
        if entry["champion_id"] not in missing
    ]
    return SimpleNamespace(champions=lambda: champions)


def _skins(snapshot: dict[str, Any]) -> list[dict[str, Any]]:
    """Trois skins du champion verrouillé : le classique, un possédé, un non possédé."""
    me = next(p for p in snapshot["allies"] if p["is_local"])
    base = me["champion_id"] * 1000
    return [
        {"id": base, "num": 0, "name": "Original", "base": True, "owned": True},
        {"id": base + 1, "num": 1, "name": "Skin un", "base": False, "owned": True},
        {"id": base + 2, "num": 2, "name": "Skin deux", "base": False, "owned": False},
    ]


def cases(_conn: object) -> Iterable[tuple[Any, ...]]:
    """Sonde `client_draft` : voir l'en-tête du fichier."""
    files = sorted(SNAPSHOTS.glob("*.json"))
    for index, file in enumerate(files):
        snapshot = _snapshot(file)
        champions = snapshot["champions"]
        # Un champion de moins un cas sur trois : le nom « Champion N » et l'absence de portrait.
        missing = [champions[(index * 7) % len(champions)]["champion_id"]] if index % 3 == 0 else []
        skins = _skins(snapshot) if index % 2 == 0 else None
        intro = index % 4 < 2
        assets = _assets(snapshot, missing)
        case_input = {
            "name": f"snapshot_{file.stem}",
            "snapshot": file.stem,
            "intro": intro,
            "skins": skins,
            "missing": missing,
        }
        yield (
            case_input,
            {
                "stage": stage_json(stage_view(snapshot, assets, intro=intro, skins=skins)),
                "grimoire": grimoire_view(snapshot, assets),
            },
        )
    # Hors champ select : les deux vues sont vides.
    yield (
        {
            "name": "sans_champ_select",
            "snapshot": None,
            "intro": False,
            "skins": None,
            "missing": [],
        },
        {
            "stage": stage_view(None, _assets({"champions": []}, [])),
            "grimoire": grimoire_view(None, _assets({"champions": []}, [])),
        },
    )
