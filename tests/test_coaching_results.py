"""SPEC-57 tâche 288 : calculs de l'écran Résultats et lecture `result_games` par compte et par file."""

import json
from datetime import datetime, timedelta, timezone

from src.coaching.results import (
    adherence,
    by_duration,
    by_gold,
    by_session_rank,
    current_session,
    sessions,
)
from src.repositories.coaching import CoachingRepository

MAIN, SMURF = "main", "smurf"
T0 = "2026-11-10 10:00:00"


def _game(
    game_id: int,
    created: str = T0,
    duration_s=1800,
    win: bool = True,
    gold=None,
    rec=None,
    pick=None,
) -> dict:
    """Une partie telle que `result_games` la rend."""
    return {
        "game_id": game_id,
        "created": created,
        "duration_s": duration_s,
        "win": win,
        "gold_diff_15": gold,
        "champion_id": 1,
        "recommended_champion_id": rec,
        "picked_champion_id": pick,
    }


def _at(hhmm: str, minutes_plus: int = 0) -> str:
    """Horodatage du 2026-11-10 à `hhmm`, décalé de `minutes_plus` minutes (UTC naïf)."""
    base = datetime.strptime(f"2026-11-10 {hhmm}:00", "%Y-%m-%d %H:%M:%S")
    return (base + timedelta(minutes=minutes_plus)).strftime("%Y-%m-%d %H:%M:%S")


# ---------- sessions ----------


def test_pause_de_89_minutes_reste_dans_la_session():
    # La partie finit à 10:30 ; la suivante commence 89 min plus tard.
    games = [
        _game(1, created="2026-11-10 10:00:00", duration_s=1800),
        _game(2, created=_at("10:30", 89)),
    ]
    assert [[g["game_id"] for g in s] for s in sessions(games, 90)] == [[1, 2]]


def test_pause_de_91_minutes_ouvre_une_session():
    games = [
        _game(1, created="2026-11-10 10:00:00", duration_s=1800),
        _game(2, created=_at("10:30", 91)),
    ]
    assert [[g["game_id"] for g in s] for s in sessions(games, 90)] == [[1], [2]]


def test_pause_exactement_egale_a_la_limite_reste_dans_la_session():
    games = [
        _game(1, created="2026-11-10 10:00:00", duration_s=1800),
        _game(2, created=_at("10:30", 90)),
    ]
    assert len(sessions(games, 90)) == 1


def test_session_en_cours_vide_apres_la_pause():
    games = [
        _game(1, created="2026-11-10 07:00:00", duration_s=1800),
        _game(2, created="2026-11-10 10:00:00", duration_s=1800, win=False),
    ]
    now_ok = datetime(2026, 11, 10, 12, 0, tzinfo=timezone.utc)  # 90 min pile après la fin
    assert current_session(games, now_ok, 90) == {"games": 1, "wins": 0, "losses": 1}
    now_late = datetime(2026, 11, 10, 12, 1, tzinfo=timezone.utc)  # 91 min
    assert current_session(games, now_late, 90) == {"games": 0, "wins": 0, "losses": 0}


def test_session_en_cours_sans_partie_est_vide():
    now = datetime(2026, 11, 10, 12, 0, tzinfo=timezone.utc)
    assert current_session([], now, 90) == {"games": 0, "wins": 0, "losses": 0}


# ---------- tableaux ----------


def test_bornes_d_or_incluses_dans_l_equilibre_et_exclues_des_extremes():
    games = [
        _game(1, gold=500),
        _game(2, gold=501),
        _game(3, gold=-500),
        _game(4, gold=-501),
    ]
    labels = {label: count for label, count, _ in by_gold(games)}
    assert labels == {"Avance > 500": 1, "Entre −500 et +500": 2, "Retard > 500": 1}


def test_bornes_de_duree_basse_incluse_haute_exclue():
    games = [
        _game(1, duration_s=25 * 60 - 1),  # moins de 25 min
        _game(2, duration_s=25 * 60),  # 25 min : milieu
        _game(3, duration_s=32 * 60 - 1),  # 31 min 59 s : milieu
        _game(4, duration_s=32 * 60),  # 32 min : long
    ]
    assert by_duration(games) == [
        ("Moins de 25 min", 1, 1),
        ("25 à 32 min", 2, 2),
        ("32 min et plus", 1, 1),
    ]


def test_partie_sans_gold_absente_du_seul_tableau_d_or():
    games = [_game(1, gold=600, win=True), _game(2, gold=None, win=False)]
    assert sum(count for _, count, _ in by_gold(games)) == 1
    assert sum(count for _, count, _ in by_duration(games)) == 2
    assert sum(count for _, count, _ in by_session_rank(games)) == 2


def test_rang_de_session_1_a_3_4_et_suivantes_6_et_suivantes():
    # Une seule session de 6 parties, enchaînées sans pause.
    games = [
        _game(i, created=_at("10:00", 30 * (i - 1)), duration_s=1800, win=(i % 2 == 0))
        for i in range(1, 7)
    ]
    assert by_session_rank(games) == [
        ("Parties 1 à 3", 3, 1),
        ("Parties 4 et suivantes", 3, 2),
        ("dont 6 et suivantes", 1, 1),
    ]


# ---------- adhérence ----------


def test_adherence_ignore_les_parties_sans_ids():
    games = [
        _game(1, rec=10, pick=10, win=True),
        _game(2, rec=10, pick=20, win=False),
        _game(3, rec=None, pick=20, win=True),
        _game(4, rec=10, pick=None, win=True),
        _game(5, rec=None, pick=None, win=True),
    ]
    assert adherence(games) == ((1, 1), (1, 0))


# ---------- lecture par compte et par file ----------


def _insert_game(db, game_id, puuid, queue_id, *, raw=None, gold=None, win=True, pid=1):
    """Une partie capturée du compte `puuid` ; `raw` remplace le brut par défaut."""
    if raw is None:
        raw = json.dumps(
            {"participants": [{"participantId": pid, "championId": 22, "stats": {"win": win}}]}
        )
    cursor = db.connection.cursor()
    cursor.execute(
        "INSERT INTO game_records (game_id, queue_id, game_creation_utc, duration_s, "
        "player_participant_id, raw_game, captured_utc, puuid) VALUES (?, ?, ?, 1800, ?, ?, ?, ?)",
        (game_id, queue_id, f"2026-11-10 10:{game_id:02d}:00", pid, raw, T0, puuid),
    )
    if gold is not None:
        cursor.execute(
            "INSERT INTO game_metrics (game_id, participant_id, metric, is_player, role, "
            "champion_id, value) VALUES (?, ?, 'gold_diff_15', 1, 'top', 22, ?)",
            (game_id, pid, gold),
        )
    db.connection.commit()


def _insert_prediction(db, game_id, rec, pick, puuid=MAIN):
    prediction_id = db.insert_prediction(
        [1], [2], None, 0.5, "v", puuid=puuid, recommended_champion_id=rec, picked_champion_id=pick
    )
    cursor = db.connection.cursor()
    cursor.execute("UPDATE predictions SET game_id = ? WHERE id = ?", (game_id, prediction_id))
    db.connection.commit()


def test_result_games_filtre_par_compte_et_par_file(db):
    _insert_game(db, 1, MAIN, 420, gold=600)
    _insert_game(db, 2, SMURF, 420, gold=-600, win=False)
    _insert_game(db, 3, MAIN, 440)  # file Flex : hors de la SoloQ
    _insert_game(db, 4, MAIN, 420, raw="pas du json")  # brut illisible : ignorée
    _insert_prediction(db, 1, rec=22, pick=22)
    _insert_prediction(db, 2, rec=22, pick=33, puuid=SMURF)

    games = CoachingRepository(db, account=MAIN).result_games((420,))
    assert [g["game_id"] for g in games] == [1]
    assert games[0]["win"] is True
    assert games[0]["gold_diff_15"] == 600
    assert games[0]["champion_id"] == 22
    assert games[0]["recommended_champion_id"] == 22
    assert games[0]["picked_champion_id"] == 22

    smurf = CoachingRepository(db, account=SMURF).result_games((420, 440))
    assert [g["game_id"] for g in smurf] == [2]
    assert smurf[0]["win"] is False
    assert smurf[0]["picked_champion_id"] == 33

    # Sans compte : toutes les parties lisibles des files demandées.
    everyone = CoachingRepository(db).result_games((420, 440))
    assert [g["game_id"] for g in everyone] == [1, 2, 3]


def test_result_games_partie_sans_prediction_ni_or(db):
    _insert_game(db, 1, MAIN, 420)
    [game] = CoachingRepository(db, account=MAIN).result_games((420,))
    assert game["gold_diff_15"] is None
    assert game["recommended_champion_id"] is None
    assert game["picked_champion_id"] is None
