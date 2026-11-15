"""Régression — le plan de jeu chevauchait le pied de la colonne loadout en draft (SPEC-58, 2026-11-15).

Symptôme : sur l'écran de champ select, le bloc « Plan de jeu » s'affichait par-dessus « Envoyer au
client » et les objets (signalé par @pj35 sous Komorebi, 1906 × 972 ; la scène de 1920 × 950 est mise à
l'échelle uniformément, le défaut existe à toute taille).
Cause racine : `.lo-body` avait `flex: 1; min-height: 0` dans une colonne de hauteur fixe. Avec le plan
ajouté après lui, il rétrécissait sous la hauteur de son contenu, qui débordait sur le plan (mesuré :
148 px de chevauchement sur une réplique de la colonne).
Correctif : `.lo-body { flex: 1 0 auto }` : il grandit sans jamais rétrécir, le plan passe dessous et
la colonne (déjà `overflow-y: auto`) défile.
Prévention : ce test lit la règle de `style.css`.
"""

import re
from pathlib import Path

STYLE = Path(__file__).parents[2] / "src" / "client" / "static" / "style.css"


def test_lo_body_ne_retrecit_pas_sous_son_contenu():
    rule = re.search(r"^\.lo-body \{([^}]*)\}", STYLE.read_text(encoding="utf-8"), re.MULTILINE)
    assert rule, "règle .lo-body introuvable"
    declarations = rule.group(1)
    assert "flex: 1 0 auto" in declarations
    assert "min-height: 0" not in declarations
