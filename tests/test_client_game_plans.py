"""Écran Plans de jeu du client (SPEC-58 tâche 293) : routes, vue pure `plan_view`, base en retard."""

import sqlite3
from contextlib import closing

import pytest
from fastapi.testclient import TestClient

from src import user_prefs
from src.client import game_plans
from src.client.app import create_app
from src.client.game_plans import plan_view
from src.config_client import client_config
from src.repositories.game_plans import GamePlan
from tests.support_game_plans import make_plans_table
from tests.support_lcu_nav import make_assets

LOCAL = "http://127.0.0.1"


def _ids(db_path):
    """Id des champions de la base de test, par nom."""
    with closing(sqlite3.connect(db_path)) as db:
        return {name: cid for cid, name in db.execute("SELECT id, name FROM champions")}


@pytest.fixture
def web(temp_db, tmp_path, monkeypatch):
    """Client de test : base temporaire avec `game_plans`, pool top = Olaf et Garen, prefs isolées."""
    monkeypatch.setattr(user_prefs, "get_user_data_path", lambda f: str(tmp_path / f))
    monkeypatch.setattr(
        game_plans, "role_pool", lambda lane: ("Olaf", "Garen") if lane == "top" else ()
    )
    with closing(sqlite3.connect(temp_db)) as db:
        db.execute("ALTER TABLE champions ADD COLUMN key TEXT")
        db.executemany(
            "INSERT INTO champions (name) VALUES (?)", [("Olaf",), ("Sion",), ("Garen",)]
        )
        ids = {name: cid for cid, name in db.execute("SELECT id, name FROM champions")}
        db.execute(
            "INSERT INTO matchups (champion, enemy, winrate, delta1, delta2, pickrate, games, lane)"
            " VALUES (?, ?, 0.5, 0, 0, 5.0, 100, 'top')",
            (ids["Olaf"], ids["Sion"]),
        )
        make_plans_table(db)
        db.commit()
    app = create_app(temp_db, assets=make_assets(tmp_path))
    client = TestClient(app, base_url=LOCAL, raise_server_exceptions=False)
    client.db = temp_db
    client.ids = ids
    return client


def post(web, path, data=None, token=True):
    headers = {client_config.TOKEN_HEADER: web.app.state.session_token} if token else {}
    return web.post(path, headers=headers, data=data)


def stored(web, champion, opponent=0):
    with closing(sqlite3.connect(web.db)) as db:
        return db.execute(
            "SELECT identity, mid_game, prio_1 FROM game_plans WHERE champion = ? AND opponent = ?",
            (champion, opponent),
        ).fetchone()


def test_la_page_liste_les_champions_du_pool_et_sert_la_nav(web):
    page = web.get("/plans?role=top")
    assert page.status_code == 200
    assert "Olaf" in page.text and "Garen" in page.text
    assert 'href="/plans"' in page.text and "Plans de jeu" in page.text
    assert "Sion" in page.text  # adversaire proposé pour Olaf (matchups top)


def test_enregistrer_une_fiche_puis_la_relire_apres_rechargement(web):
    olaf = web.ids["Olaf"]
    reply = post(
        web,
        "/plans",
        data={
            "champion": str(olaf),
            "role": "top",
            "opponent": "0",
            "identity": "Tank offensif",
            "prio_1": "moi",
        },
    )
    assert reply.status_code == 200 and "Tank offensif" in reply.text
    assert stored(web, olaf) == ("Tank offensif", None, "moi")
    assert "Tank offensif" in web.get("/plans?role=top").text


def test_une_fiche_matchup_sans_mid_game_affiche_celui_du_champion_marque_comme_hérité(web):
    olaf, sion = web.ids["Olaf"], web.ids["Sion"]
    post(
        web,
        "/plans",
        data={"champion": str(olaf), "role": "top", "opponent": "0", "mid_game": "Split"},
    )
    post(
        web,
        "/plans",
        data={"champion": str(olaf), "role": "top", "opponent": str(sion), "prio_1": "lui"},
    )
    page = web.get("/plans?role=top").text
    assert "Mid game : hérité de la fiche champion (Split)" in page


def test_post_sans_jeton_est_refuse(web):
    reply = post(
        web,
        "/plans",
        data={"champion": str(web.ids["Olaf"]), "role": "top", "opponent": "0"},
        token=False,
    )
    assert reply.status_code == 403
    assert stored(web, web.ids["Olaf"]) is None


def test_prio_invalide_refusee_en_422_sans_ecriture(web):
    reply = post(
        web,
        "/plans",
        data={"champion": str(web.ids["Olaf"]), "role": "top", "opponent": "0", "prio_1": "xx"},
    )
    assert reply.status_code == 422 and "Prio inconnue" in reply.text
    assert stored(web, web.ids["Olaf"]) is None


def test_supprimer_un_matchup_le_retire_mais_pas_la_fiche_champion(web):
    olaf, sion = web.ids["Olaf"], web.ids["Sion"]
    post(
        web, "/plans", data={"champion": str(olaf), "role": "top", "opponent": "0", "identity": "X"}
    )
    post(
        web,
        "/plans",
        data={"champion": str(olaf), "role": "top", "opponent": str(sion), "prio_1": "moi"},
    )
    query = f"/plans/supprimer?champion={olaf}&role=top&opponent={sion}"
    reply = post(web, query)
    assert reply.status_code == 200 and reply.text == ""
    assert stored(web, olaf, sion) is None and stored(web, olaf) is not None
    assert post(web, f"/plans/supprimer?champion={olaf}&role=top&opponent=0").status_code == 422


def test_table_absente_donne_un_message_et_pas_une_erreur(temp_db, tmp_path, monkeypatch):
    """Base non migrée (pas de `game_plans`) : la page dit quoi faire, statut 200."""
    monkeypatch.setattr(user_prefs, "get_user_data_path", lambda f: str(tmp_path / f))
    monkeypatch.setattr(game_plans, "role_pool", lambda lane: ("Olaf",))
    web = TestClient(
        create_app(temp_db, assets=make_assets(tmp_path)),
        base_url=LOCAL,
        raise_server_exceptions=False,
    )
    page = web.get("/plans?role=top")
    assert page.status_code == 200 and "python -m alembic upgrade head" in page.text


def test_plan_view_marque_l_heritage_et_formate_les_indices():
    plan = GamePlan(
        champion=1,
        role="top",
        opponent=2,
        prio_1="moi",
        mid_game="Split",
        inherited=frozenset({"mid_game"}),
    )
    indices = [{"label": "CS à 5 min", "value": 4.25, "n_me": 1170, "n_them": 653}]
    view = plan_view(plan, indices, {1: "Olaf", 2: "Sion"})
    assert view["champion"] == "Olaf" and view["opponent"] == "Sion"
    rubric = {r["key"]: r for r in view["rubrics"]}
    assert rubric["mid_game"] == {
        "key": "mid_game",
        "label": "Mid game",
        "text": "Split",
        "inherited": True,
    }
    assert rubric["prio_1"]["text"] == "Moi" and rubric["prio_1"]["inherited"] is False
    assert view["indices"] == [
        {"label": "CS à 5 min", "value": "+4,2 pour toi", "sample": "Olaf 1 170 parties, Sion 653"}
    ]


def test_plan_view_sans_plan_rend_seulement_les_indices():
    indices = [{"label": "XP à 3 min", "value": -1.0, "n_me": 10, "n_them": 2000}]
    view = plan_view(None, indices, {})
    assert view["rubrics"] == [] and view["champion"] is None
    assert view["indices"] == [
        {"label": "XP à 3 min", "value": "−1,0 pour lui", "sample": "10 parties, 2 000"}
    ]
    named = plan_view(None, indices, {1: "Olaf", 2: "Sion"}, champion=1, opponent=2)
    assert named["champion"] == "Olaf" and named["opponent"] == "Sion" and named["rubrics"] == []
    assert named["indices"][0]["sample"] == "Olaf 10 parties, Sion 2 000"


def test_les_kills_s_affichent_au_centieme():
    """Les kills échangés valent quelques centièmes : « +0,08 », pas « +0,1 »."""
    kills = {"metric": "kills_6", "label": "Kills", "value": 0.083, "n_me": 10, "n_them": 20}
    cs = {"metric": "cs_5", "label": "CS", "value": 4.24, "n_me": 10, "n_them": 20}
    view = plan_view(None, [kills, cs], {})
    assert view["indices"][0]["value"] == "+0,08 pour toi"
    assert view["indices"][1]["value"] == "+4,2 pour toi"


DUEL = {
    "opponent": "Darius",
    "games": 93,
    "win_rate": 0.548,
    "gold_diff_15": -554,
    "fight_win_rate": 0.529,
    "gaps": [(5, "gold", -116.4, 71.2, 120), (5, "cs", 4.24, 1.1, 120), (10, "xp", 12.0, 9.0, 120)],
    "solo_kills": 39,
    "solo_deaths": 39,
    "by_duration": [("< 15", 0, 0), ("15-20", 5, 7), ("20-25", 0, 0)],
}


def test_duel_view_formate_signes_entiers_et_decimale_du_cs():
    view = game_plans.duel_view(DUEL, "Olaf", "Sion")
    assert view["title"] == "One-tricks Olaf contre Sion, 93 parties"
    assert (
        view["summary"] == "55 % de victoires · −554 or à 15 min · 53 % des combats en solo gagnés"
    )
    assert view["gaps"] == [
        {"label": "Or", "cells": [{"minute": 5, "text": "−116 ± 71"}]},
        {"label": "CS", "cells": [{"minute": 5, "text": "+4,2 ± 1,1"}]},
        {"label": "XP", "cells": [{"minute": 10, "text": "+12 ± 9"}]},
    ]
    assert view["solo"] == "Solo kills avant 6 min : 39 pour, 39 contre"
    assert view["durations"] == ["15-20 min : 71 % (5/7)"]  # tranches vides omises
    assert "-" not in "".join(view["summary"] + view["gaps"][0]["cells"][0]["text"])


def test_duel_view_repli_sur_l_id_onetricks_sans_nom_affiche():
    assert (
        game_plans.duel_view(DUEL, "Olaf")["title"] == "One-tricks Olaf contre Darius, 93 parties"
    )


def test_duel_view_omet_les_combats_si_fight_win_rate_est_none():
    view = game_plans.duel_view({**DUEL, "fight_win_rate": None}, "Olaf", "Sion")
    assert view["summary"] == "55 % de victoires · −554 or à 15 min"


def test_duel_view_none_sans_duel_ou_entree_illisible():
    assert game_plans.duel_view(None, "Olaf", "Sion") is None
    assert game_plans.duel_view({"foo": 1}, "Olaf", "Sion") is None


def test_plan_view_sans_duel_rend_duel_none():
    assert plan_view(None, [], {})["duel"] is None
    view = plan_view(None, [], {1: "Olaf", 2: "Sion"}, champion=1, opponent=2, duel=DUEL)
    assert view["duel"]["title"] == "One-tricks Olaf contre Sion, 93 parties"
