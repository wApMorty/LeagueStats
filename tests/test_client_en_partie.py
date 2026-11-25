"""SPEC-24 tâche 108 : écran « En partie », cadre, navigation, pastille, face-à-face de la draft.

Hermétique : bus en mémoire, base temporaire, analyse construite par `build_final_analysis` sur
l'évaluateur factice de `test_final_analysis_face_off`. Aucun client LoL, aucun test d'interface réel.
"""

import json
import re

import pytest
from fastapi.testclient import TestClient

from src.client import en_partie
from src.client.app import create_app
from src.client.assets import Assets
from src.client.bus import EventBus
from src.client.draft_view import Champions
from src.config_client import client_config
from src.config_winprob import winprob_config
from src.draft.final_analysis import build_final_analysis
from tests import test_final_analysis_face_off as fo
from tests.test_client_draft import BASE, CHAMPIONS, LOCAL, assets, bus  # noqa: F401  (fixtures)


@pytest.fixture
def client(temp_db, bus, assets):  # noqa: F811
    app = create_app(temp_db, bus=bus, assets=assets)
    return TestClient(app, base_url=LOCAL, raise_server_exceptions=False)


def analysis(**kwargs):
    monitor = fo.make_monitor(**kwargs)
    return build_final_analysis(monitor, fo.ALLY_IDS, fo.ENEMY_IDS, fo.LANES_BY_ID).to_payload()


LIVE = {"state": "live", "game_time": 754.0, "p": 0.612, "delta": 0.031, "series": [[750.0, 0.6]]}


def stage(client):
    response = client.get("/en-partie/stage")
    assert response.status_code == 200
    return response.text


@pytest.mark.parametrize("payload", [None, {"state": "idle"}, LIVE, {**LIVE, "state": "ended"}])
def test_la_page_et_le_fragment_repondent_dans_les_trois_etats(client, bus, payload):  # noqa: F811
    if payload:
        bus.publish("ingame", payload)
    page = client.get("/en-partie")
    assert page.status_code == 200 and 'id="en-partie-body"' in page.text
    assert "<html" not in stage(client)


def test_etat_vide_hors_partie(client):
    assert "Pas de partie en cours" in stage(client)


def test_en_partie_horloge_win_chance_et_variation(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    html = stage(client)
    assert "12:34" in html and "61 %" in html and "+3 pts / min" in html
    assert "Partie en cours" in html and "Partie terminée" not in html


def test_partie_terminee(client, bus):  # noqa: F811
    bus.publish("ingame", {**LIVE, "state": "ended"})
    assert "Partie terminée" in stage(client)


def test_sans_modele_l_ecran_dit_comment_l_entrainer(client, bus):  # noqa: F811
    bus.publish(
        "ingame", {"state": "live", "game_time": 60.0, "p": None, "delta": None, "series": []}
    )
    html = stage(client)
    assert "python -m src.winprob.retrain --force" in html and 'class="ig-chance"' not in html


def test_face_a_face_de_la_draft(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    bus.publish("game", analysis())
    html = stage(client)
    names = re.findall(
        r'class="ig-side ig-(?:ally|foe)-ink">(?:<img[^>]*>)?([^<]+)(?:<img[^>]*>)?</td>', html
    )
    assert names == [
        "Garen",
        "Darius",
        "Vi",
        "Lee Sin",
        "Ahri",
        "Syndra",
        "Jinx",
        "Draven",
        "Rell",
        "Nautilus",
    ]
    assert "Avantage de draft majeur" in html and "55.0 %" in html
    assert "‹‹‹ +3.4" in html  # Garen / Darius : trois chevrons vers l'allié
    assert "›› -2.5" in html  # Jinx / Draven : deux chevrons vers l'ennemi
    assert "ig-duel-none" in html and "peu de données" not in html
    assert "<th>Mat</th>" not in html and "<th>Syn</th>" not in html
    assert "<th>Tot</th>" in html
    assert html.count('title="Matchups ') == 10  # un par champion chiffré
    assert "Synergies " in html


def test_analyse_indisponible_sans_la_draft(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    html = stage(client)
    assert "Analyse indisponible" in html and "n'a pas vu la draft" in html


def test_champion_aux_donnees_minces(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    bus.publish("game", analysis(thin={"Garen"}))
    assert "peu de données" in stage(client)


def test_reset_de_la_draft_retire_l_analyse(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    bus.publish("game", analysis())
    bus.publish("game", None)
    assert "Analyse indisponible" in stage(client)


def test_aucune_route_d_ecriture_sous_en_partie(client):
    routes = [r for r in client.app.routes if getattr(r, "path", "").startswith("/en-partie")]
    assert {r.path for r in routes} == {"/en-partie", "/en-partie/stage"}
    assert all(r.methods == {"GET"} for r in routes)


def test_navigation_entree_active_et_pastille(client, bus):  # noqa: F811
    html = client.get("/en-partie").text
    assert re.search(r'<a class="nav-item" href="/en-partie"[^>]*aria-current="page"', html)
    # La pastille « En partie » est devenue la pastille de phase permanente (SPEC-25) : voir
    # tests/test_client_phase_pastille.py.
    assert 'id="tb-phase"' in html


def test_script_servi_et_charge(client):
    assert client.get("/static/en_partie.js").status_code == 200
    assert "en_partie.js" in client.get("/").text


def test_aucune_bascule_automatique_de_page():
    source = open("src/client/static/en_partie.js", encoding="utf-8").read()
    assert "pushState" not in source and "htmx.ajax" not in source and "location" not in source


def test_horloge():
    assert en_partie.clock(754.9) == "12:34" and en_partie.clock(None) == "0:00"


# ---------- courbe de win chance en direct (SPEC-24 tâche 109) ----------


def series(start=0.0, count=30, step=5.0):
    return [[start + i * step, 0.5 + 0.01 * i] for i in range(count)]


def objectives():
    return [
        {"t": 60.0, "kind": "dragon", "team": "ORDER"},
        {"t": 90.0, "kind": "turret", "team": "CHAOS"},
        {"t": 120.0, "kind": "baron", "team": "ORDER"},
    ]


def test_la_courbe_est_tracee_avec_les_reperes_d_objectifs(client, bus):  # noqa: F811
    bus.publish(
        "ingame",
        {**LIVE, "series": series(), "objectives": objectives(), "me": {"team": "ORDER"}},
    )
    html = stage(client)
    assert 'class="chart"' in html or "<svg" in html
    assert "Win chance en direct" in html and "+3 pts sur la dernière minute" in html
    assert ">Dragon<" in html and ">Nashor<" in html and "Tour adverse" in html
    assert "La courbe apparaît après" not in html


@pytest.mark.parametrize("points", [[], [[10.0, 0.5]]])
def test_moins_de_deux_points_un_message_et_pas_de_courbe(client, bus, points):  # noqa: F811
    bus.publish("ingame", {**LIVE, "series": points})
    html = stage(client)
    assert "La courbe apparaît après quelques secondes" in html
    assert "ch-line" not in html


def test_sans_modele_pas_de_courbe(client, bus):  # noqa: F811
    bus.publish(
        "ingame", {"state": "live", "game_time": 600.0, "p": None, "delta": None, "series": []}
    )
    assert "ch-line" not in stage(client)


def test_un_client_ouvert_en_cours_de_partie_le_dit(client, bus):  # noqa: F811
    bus.publish("ingame", {**LIVE, "series": series(start=900.0)})
    html = stage(client)
    assert "ch-line" in html and "pas tracé" in html and "depuis 15:00" in html


def test_pas_de_note_quand_la_courbe_part_du_debut(client, bus):  # noqa: F811
    bus.publish("ingame", {**LIVE, "series": series(start=0.0)})
    assert "pas tracé" not in stage(client)


def test_les_objectifs_hors_de_la_courbe_ne_sont_pas_reperes(client, bus):  # noqa: F811
    bus.publish("ingame", {**LIVE, "series": series(start=900.0), "objectives": objectives()})
    assert ">Dragon<" not in stage(client)


def test_le_point_de_depart_de_la_draft_n_est_pas_sur_la_courbe(client, bus):  # noqa: F811
    bus.publish("ingame", {**LIVE, "series": series()})
    bus.publish("game", analysis())
    html = stage(client)
    chart = html.split("Win chance en direct")[1].split("Face-à-face")[0]
    assert "55" not in chart.replace(
        "0.55", ""
    )  # la probabilité de la draft (55 %) n'est pas tracée


# ---------- portraits et infobulle du face-à-face (SPEC-30 tâche 138) ----------


@pytest.fixture
def champions(tmp_path, monkeypatch):
    """Un `Champions` dont le `champion.json` factice contient Wukong (id `MonkeyKing`) en plus."""
    monkeypatch.setattr(client_config, "DDRAGON_VERSION", "16.2.1")
    data = {
        **CHAMPIONS["data"],
        "MonkeyKing": {"key": "62", "id": "MonkeyKing", "name": "Wukong", "tags": []},
    }
    files = {f"{BASE}/cdn/16.2.1/data/fr_FR/champion.json": json.dumps({"data": data}).encode()}
    return Champions(Assets(tmp_path / "cache", fetch=files.get))


@pytest.mark.parametrize(
    "name, expected",
    [
        ("MonkeyKing", ("MonkeyKing", "Wukong")),
        ("Wukong", ("MonkeyKing", "Wukong")),
        ("Lee Sin", ("LeeSin", "Lee Sin")),
        ("lee sin", ("LeeSin", "Lee Sin")),
        ("LeeSin", ("LeeSin", "Lee Sin")),
    ],
)
def test_champions_by_name_rapproche_id_et_nom_data_dragon(champions, name, expected):
    ident, display = expected
    assert champions.by_name(name) == {"img": f"/assets/champion/{ident}.png", "name": display}


def test_champions_by_name_inconnu(champions):
    assert champions.by_name("Inconnu") is None
    assert champions.by_name("MonkeyKing")["name"] == "Wukong"


def test_face_a_face_portrait_nom_data_dragon_et_infobulle(champions):
    rows = en_partie.analysis_view(analysis(), champions)["rows"]
    darius, garen = rows[0]["enemy"], rows[0]["ally"]
    assert darius["img"] == "/assets/champion/Darius.png" and darius["name"] == "Darius"
    assert garen["img"] is None and garen["name"] == "Garen"  # inconnu de Data Dragon : nom gardé
    assert re.fullmatch(r"Matchups [+-]\d+\.\d · Synergies [+-]\d+\.\d", darius["detail"])
    assert darius["total"] is not None and darius["matchup"] and darius["synergy"]


def test_face_a_face_sans_champions_aucun_portrait():
    rows = en_partie.analysis_view(analysis())["rows"]
    assert all(r[side]["img"] is None for r in rows for side in ("ally", "enemy") if r[side])


def test_champion_aux_donnees_minces_sans_infobulle(champions):
    rows = en_partie.analysis_view(analysis(thin={"Garen"}), champions)["rows"]
    garen = rows[0]["ally"]
    assert garen["thin"] and garen["detail"] is None and garen["total"] is None


# ---------- gabarit à deux colonnes (SPEC-30 tâche 139) ----------


def test_fragment_bandeau_grille_et_ordre_des_panneaux(client, bus):  # noqa: F811
    bus.publish("ingame", {**LIVE, "series": series(), "me": {"team": "ORDER"}})
    bus.publish("game", analysis())
    html = stage(client)
    assert 'class="ig-strip"' in html and 'class="ig-grid"' in html and "ig-head" not in html
    assert html.count('class="ig-col"') == 2
    build, curve, draft = (
        html.index(f'aria-label="{x}"')
        for x in ("Build", "Win chance en direct", "Analyse de la draft")
    )
    first, second = (m.start() for m in re.finditer('class="ig-col"', html))
    assert html.index("ig-strip") < html.index("ig-grid") < first < build < second < curve < draft


def test_chaque_champion_connu_a_son_portrait(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    bus.publish("game", analysis())
    html = stage(client)
    # Darius, Lee Sin, Ahri et Jinx sont dans le champion.json factice ; Garen, Vi, Syndra, etc. non.
    assert re.findall(r'<img class="ig-champ" src="(/assets/champion/[^"]+\.png)"', html) == [
        "/assets/champion/Darius.png",
        "/assets/champion/LeeSin.png",
        "/assets/champion/Ahri.png",
        "/assets/champion/Jinx.png",
    ]
    # allié : portrait avant le nom ; ennemi : nom avant le portrait
    assert 'ig-ally-ink"><img class="ig-champ" src="/assets/champion/Ahri.png" alt="">Ahri<' in html
    assert 'ig-foe-ink">Lee Sin<img class="ig-champ" src="/assets/champion/LeeSin.png"' in html
    assert 'ig-ally-ink">Garen<' in html  # inconnu de Data Dragon : ni portrait ni nom changé


def test_la_courbe_a_la_taille_de_la_colonne(client, bus):  # noqa: F811
    bus.publish("ingame", {**LIVE, "series": series()})
    assert 'viewBox="0 0 736 220"' in stage(client)


def test_tableau_a_cinq_colonnes_et_legende_courte(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    bus.publish("game", analysis(thin={"Garen"}))
    html = stage(client)
    assert len(re.findall(r"<th", html.split("<thead>")[1].split("</thead>")[0])) == 5
    assert "détail au survol" in html and "peu de données" in html


# ---------- ligne d'état des postes (SPEC-27 tâche 127, §4.6) ----------


def with_reality(reality):
    return {**analysis(), "reality": reality}


def mismatch(champion, predicted, real):
    return {"champion": champion, "predicted": predicted, "real": real}


def test_sans_charge_reality_aucune_ligne_ni_marque():
    view = en_partie.analysis_view(analysis())
    assert view["reality"] is None
    sides = [side for row in view["rows"] for side in (row["ally"], row["enemy"]) if side]
    assert sides and all(side["corrected"] is False for side in sides)


def test_reality_absent_ou_etat_inconnu_donne_none():
    assert en_partie.analysis_view(with_reality(None))["reality"] is None
    assert en_partie.analysis_view(with_reality({"state": "bizarre"}))["reality"] is None


def test_etat_ok_texte_exact():
    view = en_partie.analysis_view(with_reality({"state": "ok", "checked": 10, "mismatches": []}))
    assert view["reality"] == {
        "state": "ok",
        "text": "Postes vérifiés en partie : 10 sur 10 conformes",
    }


def test_etat_corrected_texte_exact_avec_deux_champions():
    reality = {
        "state": "corrected",
        "checked": 10,
        "mismatches": [mismatch("Ahri", "milieu", "bas"), mismatch("Jinx", "bas", "haut")],
    }
    view = en_partie.analysis_view(with_reality(reality))
    assert view["reality"] == {
        "state": "corrected",
        "text": "Postes corrigés en partie : Ahri (bas, prédit milieu), Jinx (haut, prédit bas). "
        "Face-à-face et build recalculés",
    }


def test_etat_corrected_au_dela_de_deux_champions_et_n_autres():
    reality = {
        "state": "corrected",
        "checked": 10,
        "mismatches": [
            mismatch("Ahri", "milieu", "bas"),
            mismatch("Jinx", "bas", "haut"),
            mismatch("Draven", "bas", "milieu"),
            mismatch("Rell", "support", "jungle"),
        ],
    }
    text = en_partie.analysis_view(with_reality(reality))["reality"]["text"]
    assert text == (
        "Postes corrigés en partie : Ahri (bas, prédit milieu), Jinx (haut, prédit bas) "
        "et 2 autres. Face-à-face et build recalculés"
    )
    assert "Draven" not in text and "Rell" not in text


def test_etat_partial_texte_exact():
    view = en_partie.analysis_view(
        with_reality({"state": "partial", "checked": 0, "mismatches": []})
    )
    assert view["reality"] == {
        "state": "partial",
        "text": "Postes adverses non lus en partie : analyse de la draft conservée",
    }


def test_les_lignes_corrigees_sont_marquees_des_deux_cotes_seulement():
    # Ahri est alliée (ligne 2), Draven ennemie (ligne 3) ; Garen (ligne 0) n'est pas corrigé.
    reality = {
        "state": "corrected",
        "checked": 10,
        "mismatches": [mismatch("Ahri", "milieu", "bas"), mismatch("Draven", "bas", "milieu")],
    }
    rows = en_partie.analysis_view(with_reality(reality))["rows"]
    assert rows[2]["ally"]["corrected"] is True and rows[2]["enemy"]["corrected"] is False
    assert rows[3]["enemy"]["corrected"] is True and rows[3]["ally"]["corrected"] is False
    assert rows[0]["ally"]["corrected"] is False and rows[0]["enemy"]["corrected"] is False


def test_marquage_sur_le_nom_et_pas_sur_le_portrait(champions):
    reality = {
        "state": "corrected",
        "checked": 10,
        "mismatches": [mismatch("Darius", "haut", "bas")],
    }
    rows = en_partie.analysis_view(with_reality(reality), champions)["rows"]
    assert rows[0]["enemy"]["name"] == "Darius" and rows[0]["enemy"]["corrected"] is True
    assert rows[0]["ally"]["corrected"] is False


def test_etat_ok_rendu_entre_panel_head_et_table(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    bus.publish("game", with_reality({"state": "ok", "checked": 10, "mismatches": []}))
    html = stage(client)
    line = '<p class="fine ig-reality">Postes vérifiés en partie : 10 sur 10 conformes</p>'
    draft = html.index('aria-label="Analyse de la draft"')
    assert html.index(line) > html.index("panel-head", draft)
    assert html.index(line) < html.index('<table class="ig-table">')
    assert html.count('class="fine ig-reality"') == 1


def test_sans_reality_pas_de_ligne_d_etat(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    bus.publish("game", analysis())
    html = stage(client)
    assert "ig-reality" not in html and "is-corrected" not in html and "poste corrigé" not in html


def test_etat_partial_rendu_sans_marque(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    bus.publish("game", with_reality({"state": "partial", "checked": 0, "mismatches": []}))
    html = stage(client)
    assert "Postes adverses non lus en partie : analyse de la draft conservée" in html
    assert "is-corrected" not in html


def test_lignes_corrigees_rendues_avec_poste_corrige_au_bon_cote(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    reality = {
        "state": "corrected",
        "checked": 10,
        "mismatches": [mismatch("Ahri", "milieu", "bas"), mismatch("Draven", "bas", "milieu")],
    }
    bus.publish("game", with_reality(reality))
    html = stage(client)
    assert html.count('<tr class="is-corrected">') == 2
    assert html.count("poste corrigé") == 2
    assert (
        'ig-ally-ink"><img class="ig-champ" src="/assets/champion/Ahri.png" alt="">Ahri <span class="fine">poste corrigé</span></td>'
        in html
    )
    assert 'ig-foe-ink"><span class="fine">poste corrigé</span> Draven' in html
    assert "Garen <span" not in html and "Darius <span" not in html


def test_etat_corrected_sans_build_recalculee_le_dit():
    reality = {
        "state": "corrected",
        "checked": 10,
        "mismatches": [mismatch("Ahri", "milieu", "bas")],
        "build": False,
    }
    text = en_partie.analysis_view(with_reality(reality))["reality"]["text"]
    assert text == (
        "Postes corrigés en partie : Ahri (bas, prédit milieu). Face-à-face recalculé, build conservée"
    )


# ---------- pastille de forme de l'éclaireur (SPEC-33 tâche 157, §4.4) ----------

WINDOWS = winprob_config.SCOUT_WINDOWS
Q1, Q3 = winprob_config.SCOUT_IMPACT_QUARTILES
MIN_IMPACT = winprob_config.SCOUT_MIN_IMPACT_GAMES


def forme(n, impact=None, impact_n=0):
    """Une fenêtre du snapshot de l'éclaireur (forme de `form.form`)."""
    return {
        "n": n,
        "win_rate": 0.6 if n else None,
        "kda": 3.2 if n else None,
        "cs_min": 7.1 if n else None,
        "on_champion": min(n, 4),
        "impact": impact,
        "impact_n": impact_n,
    }


def joueur(champion_id=122, parties=10, impact=None, impact_n=0, **etat):
    """Une entrée du snapshot de l'éclaireur ; Darius (122) par défaut, connu du `champion.json` factice."""
    windows = {w: forme(min(parties, w), impact, min(impact_n, min(parties, w))) for w in WINDOWS}
    return {
        "champion_id": champion_id,
        "team": "CHAOS",
        "ready": etat.get("ready", True),
        "windows": windows,
        "pending": etat.get("pending", 0),
        "failed": etat.get("failed", False),
    }


def enemy_form(players, champions=None):
    """La pastille de l'ennemi de la ligne 0 (Darius) du face-à-face."""
    return en_partie.analysis_view(analysis(), champions, players)["rows"][0]["enemy"]["form"]


@pytest.mark.parametrize(
    "impact, tone",
    [(Q3 + 0.5, "high"), (Q3, "high"), (2.3, "mid"), (Q1, "low"), (Q1 - 1.0, "low")],
)
def test_pastille_delta_p_signee_et_ton_aux_bornes_des_quartiles(champions, impact, tone):
    form = enemy_form({"p": joueur(impact=impact, impact_n=MIN_IMPACT)}, champions)
    assert form["label"] == f"{impact:+.1f}" and form["tone"] == tone
    assert form["n"] == 10 and form["short"] is False


def test_repli_sur_le_taux_de_victoire_sous_le_minimum_d_impacts(champions):
    form = enemy_form({"p": joueur(impact=4.5, impact_n=MIN_IMPACT - 1)}, champions)
    assert form["label"] == "60 % V" and form["tone"] == "neutral"


@pytest.mark.parametrize(
    "etat, label, detail",
    [
        ({"ready": False}, "…", []),
        ({"failed": True}, "—", ["Historique indisponible"]),
        ({"parties": 0}, "—", ["Aucune partie classée récente"]),
    ],
)
def test_attente_echec_et_historique_vide(champions, etat, label, detail):
    entree = joueur(parties=etat.pop("parties", 10), impact=4.5, impact_n=8, **etat)
    form = enemy_form({"p": entree}, champions)
    assert form["label"] == label and form["tone"] == "neutral" and form["detail"] == detail


def test_detail_une_ligne_par_fenetre_avec_n_reel_et_short(champions):
    form = enemy_form({"p": joueur(parties=8, impact=2.3, impact_n=4)}, champions)
    lines = form["detail"]
    assert len(lines) == 3
    assert lines[0] == (
        "5 parties : 60 % V · KDA 3.2 · 7.1 CS/min · 4 sur ce champion · ΔP +2.3 (4 parties)"
    )
    assert lines[1].startswith("8 parties : 60 % V") and lines[2].startswith("8 parties : 60 % V")
    assert form["n"] == 8 and form["short"] is True


def test_detail_sans_delta_p_quand_l_impact_manque_et_impacts_en_cours(champions):
    form = enemy_form({"p": joueur(parties=10, pending=2)}, champions)
    assert all("ΔP" not in line for line in form["detail"][:3])
    assert form["detail"][-1] == "impacts en cours : 2 parties"
    assert form["pending"] == 2


def test_sans_players_ou_sans_champions_aucune_pastille(champions):
    for players, champs in ((None, champions), ({}, champions), ({"p": joueur()}, None)):
        rows = en_partie.analysis_view(analysis(), champs, players)["rows"]
        assert all(
            side["form"] is None for row in rows for side in (row["ally"], row["enemy"]) if side
        )


def test_rendu_pastille_haute_avec_infobulle_sur_plusieurs_lignes(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    bus.publish("game", analysis())
    bus.publish("players", {"p": joueur(impact=4.5, impact_n=8)})
    html = stage(client)
    match = re.search(r'<span class="ig-form ig-form-high" title="([^"]*)">', html)
    assert match and re.search(
        r'<td class="ig-tot" title="[^"]*"><span class="ig-form ig-form-high"', html
    )
    lines = match.group(1).split("\n")
    assert len(lines) == 3 and lines[0].startswith("5 parties : ")


def test_sans_players_aucune_pastille_rendue(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    bus.publish("game", analysis())
    html = stage(client)
    assert "ig-form" not in html


PLAN = {
    "champion": 2,
    "opponent": 14,
    "role": "top",
    "names": {"2": "Olaf", "14": "Sion"},
    "plan": {
        "champion": 2,
        "role": "top",
        "opponent": 14,
        "prio_1": "moi",
        "wave_plan": "crash_3",
        "mid_game": "Split bot, TP sur le dragon",
        "inherited": ["mid_game"],
    },
    "indices": [
        {"label": "CS à 5 min", "value": 4.2, "n_me": 1170, "n_them": 653, "metric": "cs_5"}
    ],
}


def test_bloc_plan_de_jeu_sous_le_build(client, bus):  # noqa: F811
    """SPEC-58 §4.7 : le plan du matchup s'affiche dans l'écran En partie, rubriques dépliées."""
    bus.publish("ingame", LIVE)
    bus.publish("game", {**analysis(), "plan": PLAN})
    html = stage(client)
    assert 'class="panel ig-plan"' in html and "Olaf contre Sion" in html
    assert "Crash vague 3" in html and "Split bot, TP sur le dragon" in html
    assert "(fiche champion)" in html  # mid_game hérité
    assert "CS à 5 min" in html and "Olaf 1 170 parties" in html.replace("\u202f", " ")


def test_sans_plan_pas_de_bloc(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    bus.publish("game", analysis())
    assert "ig-plan" not in stage(client)


def test_indices_seuls_proposent_d_ecrire_le_plan():
    view = en_partie.plan_block({"plan": {**PLAN, "plan": None}})
    assert view["rubrics"] == [] and view["role"] == "top"
    assert view["champion"] == "Olaf" and view["opponent"] == "Sion"


DUEL = {
    "opponent": "Sion",
    "games": 93,
    "win_rate": 0.548,
    "gold_diff_15": 554,
    "fight_win_rate": 0.529,
    "gaps": [(5, "gold", 116.0, 71.0, 93), (5, "cs", 5.8, 1.7, 93), (10, "gold", 279.0, 153.0, 93)],
    "solo_kills": 39,
    "solo_deaths": 39,
    "by_duration": [("< 15", 0, 0), ("15-20", 5, 7)],
}


def test_duel_seul_rend_le_bloc_one_tricks(client, bus):  # noqa: F811
    """SPEC-59 §4.6 : sans fiche ni indice, le duel OneTricks s'affiche déplié, écarts en tableau."""
    bus.publish("ingame", LIVE)
    bus.publish("game", {**analysis(), "plan": {**PLAN, "plan": None, "indices": [], "duel": DUEL}})
    html = stage(client)
    assert 'class="panel ig-plan"' in html and "One-tricks Olaf contre Sion, 93 parties" in html
    assert '<table class="ig-ot-gaps">' in html and "<th>10 min</th>" in html
    assert "+116 ± 71" in html and "+5,8 ± 1,7" in html
    assert (
        "Solo kills avant 6 min : 39 pour, 39 contre" in html and "15-20 min : 71 % (5/7)" in html
    )
    assert "<details" not in html.split('class="ig-ot"')[1].split("</div>")[0]  # déplié


def test_charge_sans_duel_rend_le_bloc_d_avant(client, bus):  # noqa: F811
    bus.publish("ingame", LIVE)
    bus.publish("game", {**analysis(), "plan": PLAN})
    before = stage(client)
    bus.publish("game", {**analysis(), "plan": {**PLAN, "duel": None}})
    after = stage(client)
    assert "ig-ot" not in after and before == after


def test_charge_illisible_donne_none():
    assert en_partie.plan_block({"plan": {"plan": {"inconnu": 1}}}) is None
    assert en_partie.plan_block(None) is None
