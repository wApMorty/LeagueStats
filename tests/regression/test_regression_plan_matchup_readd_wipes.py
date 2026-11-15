"""Régression — réajouter un matchup déjà saisi effaçait sa fiche (SPEC-58, 2026-11-15).

Symptôme : sur l'écran Plans de jeu, l'adversaire d'un matchup ajouté reste dans le `<select>`
« Ajouter un matchup » ; le réajouter vidait en base la fiche déjà remplie.
Cause racine : le formulaire d'ajout poste `/plans` sans rubriques, et `save_plan` fait un upsert qui
remplace toutes les colonnes : NULL partout.
Correctif : le formulaire d'ajout porte `add=1` ; `/plans` n'écrit rien et rend un fragment vide si la
fiche existe déjà (aucune carte ajoutée à l'écran, aucune donnée perdue).
Prévention : ce test, sur la route réelle.
"""

from tests.test_client_game_plans import post, stored, web  # noqa: F401  (fixture)


def test_reajouter_un_matchup_garde_la_fiche_saisie(web):  # noqa: F811
    olaf, sion = web.ids["Olaf"], web.ids["Sion"]
    fiche = {
        "champion": olaf,
        "role": "top",
        "opponent": sion,
        "prio_1": "moi",
        "mid_game": "split",
    }
    assert post(web, "/plans", fiche).status_code == 200

    response = post(web, "/plans", {"champion": olaf, "role": "top", "opponent": sion, "add": "1"})

    assert response.status_code == 200 and response.text == ""
    assert stored(web, olaf, sion) == (None, "split", "moi")


def test_ajouter_un_matchup_neuf_cree_la_fiche(web):  # noqa: F811
    olaf, sion = web.ids["Olaf"], web.ids["Sion"]
    response = post(web, "/plans", {"champion": olaf, "role": "top", "opponent": sion, "add": "1"})
    assert response.status_code == 200 and "plan-card" in response.text
    assert stored(web, olaf, sion) == (None, None, None)


def test_le_formulaire_d_ajout_porte_add(web):  # noqa: F811
    assert 'name="add" value="1"' in web.get("/plans?role=top").text
