"""Accueil du coaching du client (SPEC-21 tâche 71, SPEC-57 §4.7) : axes, écran Résultats, rang,
colonne latérale, et les deux écritures dans la base (fixer, clore un axe) derrière le jeton de session.
"""

import sqlite3
from datetime import datetime, timezone
from pathlib import Path

import pytest
from fastapi.testclient import TestClient
from jinja2 import Environment, FileSystemLoader, select_autoescape

from src.client.app import create_app
from src.client.assets import Assets
from src.client.data import SUMMONER
from src.client.draft_view import Champions
from src.client.home import axes_view, empty_home, home_view
from src.config_client import client_config
from src.repositories.coaching import CoachingRepository
from tests.support_lcu_nav import FauxLcuNav
from tests.test_client_parties import capture
from tests.test_client_progression import store

LOCAL = "http://127.0.0.1"
NOW = datetime(2026, 10, 5, 18, 0, tzinfo=timezone.utc)
TEMPLATES = Path(__file__).parent.parent / "src" / "client" / "templates"


@pytest.fixture
def assets(tmp_path):
    return Assets(tmp_path / "cache", fetch=lambda url: None)


def client(temp_db, assets):
    return TestClient(
        create_app(temp_db, assets=assets), base_url=LOCAL, raise_server_exceptions=False
    )


def token(web):
    return {client_config.TOKEN_HEADER: web.app.state.session_token}


def goals_in(temp_db):
    with sqlite3.connect(temp_db) as connection:
        return connection.execute(
            "SELECT metric, role, origin, status FROM coaching_goals ORDER BY id"
        ).fetchall()


def weak_history(db, games=10):
    """Dix parties en Top où les morts avant 14 min sont un schéma négatif net."""
    store(db, "top", "deaths_before_14", [2.0] * games, z=-1.5)


# ---------- page ----------


def test_accueil_sur_base_vide(temp_db, assets):
    response = client(temp_db, assets).get("/")
    page = response.text
    assert response.status_code == 200
    assert "Aucune partie capturée" in page and "Aucune partie analysée : un axe se fixe" in page
    assert "Pas de session en cours" in page and "Conseil n° 1" in page and "0–0" in page
    assert "0 axe actif sur 2" in page and page.count("Place libre") == 2


def test_accueil_sur_base_non_migree(tmp_path, assets):
    path = tmp_path / "vide.db"
    sqlite3.connect(path).close()
    response = client(path, assets).get("/")
    assert response.status_code == 200 and "Base non migrée" in response.text


def test_accueil_sur_base_en_retard_sans_colonne_puuid(tmp_path, assets):
    """SPEC-57 : une base d'avant f3a8c2d61e57 (game_records sans puuid) donne l'état vide, pas une 500."""
    path = tmp_path / "ancienne.db"
    with sqlite3.connect(path) as connection:
        connection.execute(
            "CREATE TABLE game_records (game_id INTEGER PRIMARY KEY, queue_id INTEGER, "
            "game_creation_utc TEXT, player_participant_id INTEGER, raw_game TEXT, captured_utc TEXT)"
        )
    response = client(path, assets).get("/")
    assert response.status_code == 200 and "Base non migrée" in response.text


def test_accueil_sur_base_stampee_en_retard_affiche_l_alerte(temp_db, assets):
    """SPEC-57 §4.4 : une base lisible à une révision antérieure à celle du code, son statut d'accueil
    porte l'alerte (même texte qu'au démarrage, sans le préfixe)."""
    with sqlite3.connect(temp_db) as connection:
        connection.execute("CREATE TABLE alembic_version (version_num TEXT NOT NULL)")
        connection.execute("INSERT INTO alembic_version VALUES ('b52d1e7c9a40')")
    page = client(temp_db, assets).get("/").text
    assert "Base en retard sur le code (révision b52d1e7c9a40" in page
    assert "python -m alembic upgrade head" in page


def test_la_proposition_du_coach_est_affichee_sans_rien_ecrire(db, temp_db, assets):
    weak_history(db)
    page = client(temp_db, assets).get("/").text
    assert "Le coach propose « Morts avant 14 min »" in page
    assert "Fixer cet axe" in page and "Choisir une autre métrique" in page
    assert "rôle principal Top" in page
    assert goals_in(temp_db) == []  # proposer n'écrit pas : seul le clic le fait


def test_sans_schema_negatif_pas_de_proposition_et_le_choix_reste(db, temp_db, assets):
    store(db, "top", "cs_10", [70.0] * 3, z=0.0)
    page = client(temp_db, assets).get("/").text
    assert "Pas de proposition pour l'instant" in page and "Fixer cet axe" not in page
    assert "Choisir une autre métrique" in page


def test_l_ecart_a_l_objectif_est_propose_sans_rien_ecrire(db, temp_db, assets):
    store(db, "top", "gold_diff_15", [120.0] * 10, z=0.5, objective=100.0, z_objective=0.16)
    page = client(temp_db, assets).get("/").text
    assert "+0,16 σ face à l&#39;objectif OneTricks sur tes 10 dernières parties" in page
    assert "au-dessus de l&#39;objectif : ta marge la plus faible" in page
    assert "Pas un défaut avéré" in page and "reference=objective" in page
    assert "ton schéma négatif le plus net" not in page
    assert goals_in(temp_db) == []


def test_sous_l_objectif_le_texte_ne_parle_pas_de_marge(db, temp_db, assets):
    store(db, "top", "gold_diff_15", [80.0] * 10, z=0.5, objective=100.0, z_objective=-0.4)
    page = client(temp_db, assets).get("/").text
    assert "−0,40 σ face à l&#39;objectif" in page and "ta marge la plus faible" not in page


def test_les_axes_actifs_et_leurs_verdicts(db, temp_db, assets):
    weak_history(db)
    repo = CoachingRepository(db)
    repo.insert_goal("deaths_before_14", "top", 1.0, "proposed")
    repo.insert_goal("cs_10", "top", 70.0, "player")
    for game_id, held in zip(range(4, 11), (1, 0, 1, 1, 0, 1, 1)):
        repo.insert_verdict(1, game_id, 1.0, bool(held))
    view = axes_view(repo)
    first, second = view["cards"]
    assert (
        first["tag"] == "Axe 1 · proposé par le coach" and second["tag"] == "Axe 2 · fixé par toi"
    )
    assert first["label"] == "Morts avant 14 min" and first["target"] == "≤ 1"
    assert second["target"] == "≥ 70"
    # cinq derniers verdicts (ceux des parties 6 à 10), du plus ancien au plus récent
    assert first["marks"] == [True, True, False, True, True]
    assert first["hold"] == "Tenu 4 fois sur les 5 dernières · acquis à 4 sur 5"
    assert first["since"] == "Actif depuis 7 parties"
    assert second["marks"] == [None] * 5 and second["since"] == "Fixé, pas encore jugé"
    assert view["note"] == "2 axes actifs sur 2 · clos-en un pour en fixer un autre"
    assert view["options"] == [
        {"metric": m, "label": label}
        for m, label in [
            ("gold_diff_15", "Écart d'or @15"),
            ("xp_diff_15", "Écart d'XP @15"),
            ("solo_deaths", "Morts en solo"),
            ("deaths_per_10", "Morts / 10 min"),
            ("untraded_deaths_14", "Morts sans contrepartie avant 14 min"),
            ("damage_per_min", "Dégâts / min"),
            ("structure_damage_per_min", "Dégâts aux structures / min"),
        ]
    ]


def test_une_place_libre_apres_un_axe_et_ses_pastilles(db, temp_db, assets):
    weak_history(db)
    CoachingRepository(db).insert_goal("cs_10", "top", 70.0, "player")
    page = client(temp_db, assets).get("/").text
    assert page.count("goal-card goal-free") == 1 and "1 axe actif sur 2" in page
    assert page.count('class="goal-mark todo"') == 5 and "pas encore jugé" in page


def test_rang_et_dernieres_parties(db, temp_db, assets):
    capture(db, game_id=100, pid=1, created="2026-10-05 10:00:00")
    capture(db, game_id=101, pid=6, created="2026-10-05 12:00:00")
    for i, lp in enumerate((10, 40, 70)):
        db.connection.execute(
            "INSERT INTO rank_snapshots (captured_utc, queue, tier, division, lp, wins, losses, "
            "puuid) VALUES (?, 'RANKED_SOLO_5x5', 'EMERALD', 'II', ?, 5, 4, 'main')",
            (f"2026-10-0{i + 1} 12:00:00", lp),
        )
    db.connection.commit()
    view = home_view(CoachingRepository(db), Champions(assets), NOW)
    assert view["rank"]["tier"] == "Émeraude II" and view["rank"]["lp"] == 70
    assert view["rank"]["spark"] and "Voir le rang" in client(temp_db, assets).get("/").text
    games = view["last"]["games"]
    assert [g["win"] for g in games] == [False, True]  # la plus récente d'abord
    assert view["last"]["title"] == "2 dernières parties · 1 V · 1 D"


def test_la_carte_rang_suit_le_compte_demande(db, assets):
    db.connection.execute(
        "INSERT INTO rank_snapshots (captured_utc, queue, tier, division, lp, wins, losses, puuid) "
        "VALUES ('2026-10-01 12:00:00', 'RANKED_SOLO_5x5', 'GOLD', 'I', 35, 5, 4, 'smurf')"
    )
    # le principal est vu en dernier : c'est le compte par défaut
    for i, lp in enumerate((10, 40, 70)):
        db.connection.execute(
            "INSERT INTO rank_snapshots (captured_utc, queue, tier, division, lp, wins, losses, "
            "puuid) VALUES (?, 'RANKED_SOLO_5x5', 'EMERALD', 'II', ?, 5, 4, 'main')",
            (f"2026-10-0{i + 2} 12:00:00", lp),
        )
    db.connection.commit()
    smurf = CoachingRepository(db, account="smurf")  # SPEC-57 : le compte vient du dépôt
    assert home_view(smurf, Champions(assets), NOW)["rank"]["tier"] == "Or I"
    assert (
        home_view(CoachingRepository(db), Champions(assets), NOW)["rank"]["tier"] == "Émeraude II"
    )


def test_etat_de_la_base_frais_ou_vide(db, assets):
    repo = CoachingRepository(db)
    assert home_view(repo, Champions(assets), NOW)["status"] == "Aucune partie capturée"
    capture(db, game_id=1, pid=1)
    status = home_view(repo, Champions(assets), datetime.now(timezone.utc))["status"]
    assert status == "1 partie capturée · dernière à l'instant"


def test_la_consultation_n_ecrit_pas_dans_la_base(db, temp_db, assets):
    weak_history(db)
    capture(db, game_id=1, pid=1)
    before = (temp_db.stat().st_mtime_ns, temp_db.read_bytes())
    web = client(temp_db, assets)
    assert web.get("/").status_code == 200 and web.get("/accueil/axes").status_code == 200
    assert (temp_db.stat().st_mtime_ns, temp_db.read_bytes()) == before


# ---------- écran Résultats (SPEC-57 §4.7) ----------


def predict(db, game_id, recommended, picked):
    """Une prédiction liée à une partie : le conseil (n° 1) et le pick joué."""
    db.connection.execute(
        "INSERT INTO predictions (created_utc, ally_champions, enemy_champions, "
        "predicted_probability, model_version, game_id, recommended_champion_id, picked_champion_id) "
        "VALUES ('2026-10-05 12:00:00', '[]', '[]', 0.5, 'test', ?, ?, ?)",
        (game_id, recommended, picked),
    )
    db.connection.commit()


def rank_photos(db):
    """Trois photos SoloQ du compte « main » : la carte de rang s'affiche."""
    for i, lp in enumerate((10, 40, 70)):
        db.connection.execute(
            "INSERT INTO rank_snapshots (captured_utc, queue, tier, division, lp, wins, losses, "
            "puuid) VALUES (?, 'RANKED_SOLO_5x5', 'EMERALD', 'II', ?, 5, 4, 'main')",
            (f"2026-10-0{i + 1} 12:00:00", lp),
        )
    db.connection.commit()


def test_les_sections_de_l_accueil_sont_dans_l_ordre(db, temp_db, assets):
    rank_photos(db)
    capture(db, game_id=101, pid=1, created="2026-10-05 16:00:00")
    capture(db, game_id=102, pid=1, created="2026-10-05 16:40:00")
    predict(db, 101, 10, 10)
    predict(db, 102, 10, 20)
    page = client(temp_db, assets).get("/").text
    markers = [
        'class="rank-card',
        'id="results-session"',
        'id="results-last"',
        'id="results-tables"',
        'id="results-adherence"',
        'id="axes"',
    ]
    positions = [page.index(marker) for marker in markers]
    assert positions == sorted(positions)


def test_la_session_en_cours_et_les_tableaux(db, assets):
    capture(db, game_id=101, pid=1, created="2026-10-05 17:00:00")  # 30 min avant NOW
    view = home_view(CoachingRepository(db), Champions(assets), NOW)
    assert view["session"].startswith("Session en cours : 1 partie · ")
    assert [t["title"] for t in view["tables"]] == [
        "Or à 15 min",
        "Durée",
        "Rang en session",
    ]
    first_rank = view["tables"][2]["rows"][0]  # la partie de la fixture est une victoire
    assert (first_rank["record"], first_rank["rate"], first_rank["reliable"]) == ("1–0", "—", False)
    assert first_rank["hint"] == "1 partie : 1 V, 0 D · taux affiché à partir de 10 parties"


def test_pas_de_session_si_la_derniere_partie_est_ancienne(db, assets):
    capture(db, game_id=101, pid=1, created="2026-10-05 10:00:00")
    view = home_view(CoachingRepository(db), Champions(assets), NOW)
    assert view["session"] == "Pas de session en cours"


def test_le_taux_de_la_ligne_ne_s_affiche_qu_a_partir_de_dix_parties(db, assets):
    for i in range(10):
        capture(db, game_id=300 + i, pid=1, created=f"2026-10-05 08:{i:02d}:00")
    view = home_view(CoachingRepository(db), Champions(assets), NOW)
    (duree,) = [r for r in view["tables"][1]["rows"] if r["games"] == 10]
    assert (duree["record"], duree["rate"], duree["win_pct"]) == ("10–0", "100 %", 100)
    # une session de 10 parties : rangs 1 à 3 (3 parties), 4+ (7), 6+ (5), toutes sous le seuil
    ranks = view["tables"][2]["rows"]
    assert [(r["record"], r["rate"], r["reliable"]) for r in ranks] == [
        ("3–0", "—", False),
        ("7–0", "—", False),
        ("5–0", "—", False),
    ]


def test_le_tableau_d_adherence_compte_les_parties_suivies(db, assets):
    for game_id, created in ((101, "2026-10-05 16:00:00"), (102, "2026-10-05 16:20:00")):
        capture(db, game_id=game_id, pid=1, created=created)
    capture(db, game_id=103, pid=1, created="2026-10-05 16:40:00")
    predict(db, 101, 10, 10)
    predict(db, 102, 10, 10)
    predict(db, 103, 10, 20)  # un autre pick que le n° 1 recommandé
    view = home_view(CoachingRepository(db), Champions(assets), NOW)
    table = view["adherence"]
    assert table["title"] == "Conseil n° 1"
    assert [(r["label"], r["record"], r["rate"]) for r in table["rows"]] == [
        ("Suivi", "2–0", "—"),
        ("Non suivi", "1–0", "—"),
    ]


def test_seul_le_compte_connecte_ressort(db, temp_db, assets):
    capture(db, game_id=101, pid=1, created="2026-10-05 16:00:00")
    capture(db, game_id=202, pid=1, created="2026-10-05 16:40:00")
    db.connection.execute("UPDATE game_records SET puuid = 'main' WHERE game_id = 101")
    db.connection.execute("UPDATE game_records SET puuid = 'smurf' WHERE game_id = 202")
    db.connection.commit()
    lcu = FauxLcuNav({SUMMONER: {"puuid": "main"}})  # le client est connecté sur « main »
    web = TestClient(
        create_app(temp_db, lcu=lcu, assets=assets), base_url=LOCAL, raise_server_exceptions=False
    )
    page = web.get("/").text
    assert 'href="/parties/101"' in page and 'href="/parties/202"' not in page
    assert "1 partie capturée" in page


def test_empty_home_a_les_memes_clefs_que_home_view(db, assets):
    assert set(empty_home()) == set(home_view(CoachingRepository(db), Champions(assets), NOW))


# ---------- écritures ----------


def test_fixer_un_axe_ecrit_en_base_et_renvoie_les_places(db, temp_db, assets):
    weak_history(db)
    web = client(temp_db, assets)
    response = web.post(
        "/accueil/axe?metric=deaths_before_14&role=top&origin=proposed", headers=token(web)
    )
    assert response.status_code == 200
    assert goals_in(temp_db) == [("deaths_before_14", "top", "proposed", "active")]
    assert 'id="axes"' in response.text and "Axe 1 · proposé par le coach" in response.text
    assert "Nouvel axe de travail" in response.text  # le message de l'écriture
    target = CoachingRepository(db).goals()[0]["target"]
    assert target == pytest.approx(1.0)  # la norme du moment (norm_mean des parties)


def test_fixer_un_axe_a_cible_fixe_ecrit_une_cible_fixe(db, temp_db, assets):
    web = client(temp_db, assets)
    response = web.post(
        "/accueil/axe?metric=untraded_deaths_14&role=top&origin=player", headers=token(web)
    )
    assert response.status_code == 200
    assert goals_in(temp_db) == [("untraded_deaths_14", "top", "player", "active")]
    assert "cible ≤ 1" in response.text
    (goal,) = CoachingRepository(db).goals()
    assert goal["reference"] == "fixed"
    assert goal["target"] == pytest.approx(1.0)


def test_une_place_libre_propose_les_morts_sans_contrepartie(db, temp_db, assets):
    store(db, "top", "cs_10", [70.0] * 3, z=0.0)  # pas de schéma négatif : la place reste libre
    page = client(temp_db, assets).get("/").text
    assert "Choisir une autre métrique" in page
    assert ">Morts sans contrepartie avant 14 min</button>" in page


def test_fixer_sans_jeton_ou_avec_une_origine_etrangere_est_refuse(db, temp_db, assets):
    weak_history(db)
    web = client(temp_db, assets)
    path = "/accueil/axe?metric=deaths_before_14&role=top"
    assert web.post(path).status_code == 403
    assert web.post(path, headers={client_config.TOKEN_HEADER: "faux"}).status_code == 403
    assert (
        web.post(path, headers={**token(web), "Origin": "http://evil.example"}).status_code == 403
    )
    assert goals_in(temp_db) == []


@pytest.mark.parametrize(
    "query",
    [
        "metric=nimporte&role=top",
        "metric=vision_per_min&role=top",  # une métrique d'un autre poste
        "metric=cs_10&role=toplane",
        "metric=cs_10&role=top&origin=hacker",
        "metric=cs_10&role=top&reference=inconnu",
        "metric=%27%3B+DROP+TABLE+coaching_goals%3B--&role=top",
    ],
)
def test_un_axe_invalide_est_refuse_sans_ecriture(db, temp_db, assets, query):
    web = client(temp_db, assets)
    assert web.post(f"/accueil/axe?{query}", headers=token(web)).status_code == 400
    assert goals_in(temp_db) == []


def test_fixer_deux_fois_le_meme_axe_ne_le_double_pas(db, temp_db, assets):
    weak_history(db)
    web = client(temp_db, assets)
    web.post("/accueil/axe?metric=deaths_before_14&role=top", headers=token(web))
    again = web.post("/accueil/axe?metric=deaths_before_14&role=top", headers=token(web))
    assert "est déjà un axe actif" in again.text
    assert len(goals_in(temp_db)) == 1


def test_un_troisieme_axe_deplace_le_plus_ancien(db, temp_db, assets):
    store(db, "top", "cs_10", [70.0] * 3)
    store(db, "top", "solo_deaths", [2.0] * 3)
    store(db, "top", "deaths_per_10", [3.0] * 3)
    web = client(temp_db, assets)
    for metric in ("cs_10", "solo_deaths", "deaths_per_10"):
        web.post(f"/accueil/axe?metric={metric}&role=top", headers=token(web))
    assert [(m, status) for m, _, _, status in goals_in(temp_db)] == [
        ("cs_10", "dropped"),
        ("solo_deaths", "active"),
        ("deaths_per_10", "active"),
    ]


def test_fixer_sans_partie_analysee_le_dit(db, temp_db, assets):
    web = client(temp_db, assets)
    response = web.post("/accueil/axe?metric=cs_10&role=top", headers=token(web))
    assert response.status_code == 200 and "Aucune partie analysée en top" in response.text
    assert goals_in(temp_db) == []


def test_clore_un_axe(db, temp_db, assets):
    CoachingRepository(db).insert_goal("cs_10", "top", 70.0, "player")
    web = client(temp_db, assets)
    response = web.post("/accueil/axe/1/clore", headers=token(web))
    assert response.status_code == 200 and "Axe clos" in response.text
    assert goals_in(temp_db) == [("cs_10", "top", "player", "dropped")]
    assert response.text.count("goal-card goal-free") == 2  # les deux places sont libres


def test_clore_sans_jeton_un_axe_inconnu_ou_deja_clos(db, temp_db, assets):
    CoachingRepository(db).insert_goal("cs_10", "top", 70.0, "player")
    web = client(temp_db, assets)
    assert web.post("/accueil/axe/1/clore").status_code == 403
    assert goals_in(temp_db)[0][3] == "active"
    assert web.post("/accueil/axe/99/clore", headers=token(web)).status_code == 404
    assert web.post("/accueil/axe/1/clore", headers=token(web)).status_code == 200
    assert web.post("/accueil/axe/1/clore", headers=token(web)).status_code == 404  # déjà clos


def test_une_ecriture_ne_cree_pas_de_base(tmp_path, assets):
    """`writable()` ouvre en `mode=rw` : une base absente n'est jamais créée par un clic."""
    missing = tmp_path / "absente.db"
    web = client(missing, assets)
    assert web.post("/accueil/axe/1/clore", headers=token(web)).status_code == 500
    assert not missing.exists()


def test_le_message_de_l_ecriture_est_echappe():
    environment = Environment(
        loader=FileSystemLoader(TEMPLATES), autoescape=select_autoescape(["html"])
    )
    axes = {
        "cards": [],
        "options": [],
        "note": "",
        "notice": "<script>alert(1)</script>",
        "role": None,
        "role_label": None,
        "minimum": 5,
    }
    html = environment.get_template("partials/accueil_axes.html").render(a=axes)
    assert "<script>" not in html and "&lt;script&gt;" in html


def test_fixer_un_axe_d_objectif_garde_la_reference(db, temp_db, assets):
    store(db, "top", "gold_diff_15", [120.0] * 10, z=0.5, objective=100.0, z_objective=0.16)
    web = client(temp_db, assets)
    response = web.post(
        "/accueil/axe?metric=gold_diff_15&role=top&origin=proposed&reference=objective",
        headers=token(web),
    )
    (goal,) = CoachingRepository(db).goals()
    assert response.status_code == 200
    assert (goal["reference"], goal["target"]) == ("objective", 100.0)
    assert "objectif OneTricks de ton champion" in response.text


def test_un_axe_d_objectif_sans_objectif_en_base_est_refuse_sans_ecriture(db, temp_db, assets):
    store(db, "top", "cs_10", [70.0] * 3, z=0.0)
    web = client(temp_db, assets)
    response = web.post(
        "/accueil/axe?metric=cs_10&role=top&reference=objective", headers=token(web)
    )
    assert response.status_code == 200 and "aucun objectif OneTricks" in response.text
    assert goals_in(temp_db) == []


def test_la_proposition_nette_dit_le_schema_negatif_le_plus_net(db, temp_db, assets):
    weak_history(db)
    page = client(temp_db, assets).get("/").text
    assert "ton schéma négatif le plus net" in page and "Pas un défaut avéré" not in page
    assert "reference=norm" in page
