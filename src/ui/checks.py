"""Vérifications de démarrage (dépendances, présence de la base de données).

Extrait de src/ui/lol_coach_legacy.py (SPEC-07 E9).
"""

import os

from src.client.db import read_only
from src.config import config
from src.repositories.meta import db_revision, revision_alert


def check_dependencies():
    """Vérifie si les dépendances requises sont disponibles."""
    missing_deps = []

    try:
        import requests
    except ImportError:
        missing_deps.append("requests")

    try:
        import psutil
    except ImportError:
        missing_deps.append("psutil")

    if missing_deps:
        print("[ERROR] DÉPENDANCES MANQUANTES :")
        for dep in missing_deps:
            print(f"  - {dep}")
        print(f"\nInstallez avec : pip install {' '.join(missing_deps)}")
        return False

    return True


def check_database() -> bool:
    """Vérifie si le fichier de base de données existe, puis signale une base en retard sur le code.

    L'alerte de révision Alembic (SPEC-57 §4.4) est imprimée sans bloquer : la base est lue en
    `mode=ro`, toute erreur de lecture est avalée, et la valeur de retour ne dépend que de la
    présence du fichier.
    """
    db_path = config.DATABASE_PATH
    if not os.path.exists(db_path):
        print("[ERROR] BASE DE DONNÉES INTROUVABLE :")
        print(f"  - Manquant : {db_path}")
        print("  - Lancez d'abord le parsing des données : python main.py")
        return False

    print_revision_alert()
    return True


def print_revision_alert() -> None:
    """Imprime `[ALERTE] Base en retard sur le code …` si la base n'est pas à la révision Alembic du
    code (SPEC-57 §4.4). Best-effort : lecture en `mode=ro`, toute erreur avalée."""
    try:
        with read_only(config.DATABASE_PATH) as db:
            alert = revision_alert(db_revision(db))
        if alert:
            print(alert)
    except Exception:  # un démarrage ne tombe pas sur un contrôle de révision
        pass
