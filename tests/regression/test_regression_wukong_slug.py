"""Regression: Wukong was never stored as an opponent or an ally.

Symptôme (trouvé par le spike SPEC-61 le 2026-12-09) : 0 ligne de `matchups` avec `enemy = 62` et 0
ligne de `synergies` avec `ally = 62` sur toute la base. Le draft n'avait aucune donnée de matchup ni
de synergie avec Wukong.

Cause racine : le parseur lit l'adversaire ou l'allié dans le lien de la case
(`/lol/malphite/vs/wukong/build/`), donc sous son segment d'URL. La résolution en identifiant cherche ce
segment par nom, sans tenir compte de la casse (`build_champion_cache`, `get_champion_id`). Tous les
segments correspondent à leur nom à la casse près (`jarvaniv` / `JarvanIV`), sauf `wukong`, que la base
nomme `MonkeyKing`. La ligne était écartée sans bruit.

Correctif : `ChampionsRepository` résout aussi le segment d'URL. Le cache contient
`normalize_champion_name_for_url(nom)`, et `get_champion_id` retente avec
`denormalize_champion_name_from_url`.

Prévention : ce test passe par les deux chemins d'écriture, par lots (cache) et unitaire
(`get_champion_id`, utilisé par les synergies).
"""

from src.champion_name_normalization import normalize_champion_name_for_url


def _insert_champions(db):
    db.connection.executemany(
        "INSERT INTO champions (id, name) VALUES (?, ?)",
        [(54, "Malphite"), (62, "MonkeyKing"), (59, "JarvanIV")],
    )
    db.connection.commit()


def test_le_segment_wukong_se_resout_en_monkeyking(db):
    _insert_champions(db)

    assert db.get_champion_id("wukong") == 62
    assert db.get_champion_id("MonkeyKing") == 62
    assert db.get_champion_id("jarvaniv") == 59


def test_un_matchup_contre_wukong_est_enregistre(db):
    _insert_champions(db)
    cache = db.build_champion_cache()

    inserted = db.add_matchups_batch(
        [("Malphite", "wukong", 51.0, 1.0, 0.5, 3.2, 900)], cache, lane="top"
    )

    assert inserted == 1
    row = db.connection.execute(
        "SELECT champion, enemy, lane FROM matchups WHERE enemy = 62"
    ).fetchone()
    assert row == (54, 62, "top")


def test_chaque_segment_d_url_est_dans_le_cache(db):
    _insert_champions(db)
    cache = db.build_champion_cache()

    for name, champ_id in [("Malphite", 54), ("MonkeyKing", 62), ("JarvanIV", 59)]:
        assert cache[normalize_champion_name_for_url(name)] == champ_id
