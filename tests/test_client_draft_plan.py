"""Plan de jeu compact de la draft (SPEC-58 §4.6, tâche 294) : `/draft/plan` et son chargement par `base.html`."""

import sqlite3
from contextlib import closing
from pathlib import Path

import pytest
from fastapi.testclient import TestClient

from src.client.app import create_app
from src.client.bus import EventBus
from src.repositories.game_plans import GamePlan, save_plan
from tests.support_game_plans import make_plans_table
from tests.support_lcu_nav import make_assets
from tests.test_client_draft import pick_snapshot

LOCAL = "http://127.0.0.1"
BASE_HTML = Path(__file__).parent.parent / "src" / "client" / "templates" / "base.html"


@pytest.fixture
def base(temp_db):
    """Base temporaire avec les champions Olaf et Sion (colonne `key` comme en production)."""
    with closing(sqlite3.connect(temp_db)) as db:
        db.execute("ALTER TABLE champions ADD COLUMN key TEXT")
        db.executemany("INSERT INTO champions (name) VALUES (?)", [("Olaf",), ("Sion",)])
        ids = {name: cid for cid, name in db.execute("SELECT id, name FROM champions")}
        make_plans_table(db)
        db.commit()
    return ids


@pytest.fixture
def client(temp_db, base, tmp_path):
    bus = EventBus()
    app = create_app(temp_db, bus=bus, assets=make_assets(tmp_path))
    test_client = TestClient(app, base_url=LOCAL, raise_server_exceptions=False)
    test_client.bus = bus
    return test_client


def save(temp_db, plan):
    with closing(sqlite3.connect(temp_db)) as db:
        save_plan(db, plan)


def fragment(client, champion):
    return client.get(f"/draft/plan?champion_id={champion}").text


def test_sans_snapshot_le_fragment_est_vide(client, base):
    response = client.get(f"/draft/plan?champion_id={base['Olaf']}")
    assert response.status_code == 200 and response.text == ""


def test_sans_role_ou_champion_inconnu_le_fragment_est_vide(client, base):
    client.bus.publish("draft", pick_snapshot(local_role=None))
    assert fragment(client, base["Olaf"]) == ""
    client.bus.publish("draft", pick_snapshot())
    assert fragment(client, 0) == ""
    assert fragment(client, 999999) == ""


def test_fiche_matchup_donne_prio_et_vague(client, base, temp_db):
    save(
        temp_db,
        GamePlan(
            champion=base["Olaf"],
            role="top",
            opponent=base["Sion"],
            prio_1="moi",
            prio_2="egal",
            prio_3="lui",
            wave_plan="crash_3",
            threats="Gank niveau 3",
        ),
    )
    client.bus.publish("draft", pick_snapshot(versus="Sion"))
    html = fragment(client, base["Olaf"])
    assert "Niv. 1 Moi · Niv. 2 Égal · Niv. 3 Lui · Crash vague 3" in html
    assert "Gank niveau 3" in html and "Pas de plan" not in html


def test_sans_fiche_le_fragment_propose_de_l_ecrire(client, base):
    client.bus.publish("draft", pick_snapshot(versus="Sion"))
    html = fragment(client, base["Olaf"])
    assert "Pas de plan pour Olaf contre Sion" in html
    assert "/plans?role=top" in html


def test_table_absente_donne_un_fragment_vide(client, base, temp_db):
    with closing(sqlite3.connect(temp_db)) as db:
        db.execute("DROP TABLE game_plans")
        db.commit()
    client.bus.publish("draft", pick_snapshot(versus="Sion"))
    response = client.get(f"/draft/plan?champion_id={base['Olaf']}")
    assert response.status_code == 200 and response.text == ""


def test_base_charge_draft_plan_avant_runes():
    html = BASE_HTML.read_text(encoding="utf-8")
    assert html.index("/static/draft_plan.js") < html.index("/static/runes.js")
