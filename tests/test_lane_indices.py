"""Tests de src/analysis/lane_indices.py (SPEC-58 §4.3, tâche 292).

Hermétique : `crawl.db` temporaire au schéma de `src.winprob.crawl.SCHEMA`, rempli par `store_game`
avec des parties synthétiques. Les postes viennent de `roleBoundItem` (sans écran de fin).
"""

import json
import sqlite3
from pathlib import Path

import pytest

from src.analysis import lane_indices as li
from src.config_constants import game_plan_config
from src.winprob.crawl import SCHEMA, store_game

K = game_plan_config.LANE_INDEX_SHRINK_K
LANES = ("top", "jungle", "middle", "bottom", "support")
ITEM = {"top": 1220, "jungle": 1209, "middle": 1206, "bottom": 1001, "support": 1208}
BLUE = {"top": 266, "jungle": 11, "middle": 12, "bottom": 13, "support": 14}
RED = {"top": 62, "jungle": 21, "middle": 22, "bottom": 23, "support": 24}
BLUE_TOP_PID = 1
RED_TOP_PID = 6


def _participants(remake: bool = False) -> list:
    """Dix joueurs : bleu pids 1 à 5 (top à support), rouge pids 6 à 10, même ordre de postes."""
    out = []
    pid = 0
    for team, champs in ((100, BLUE), (200, RED)):
        for lane in LANES:
            pid += 1
            out.append(
                {
                    "participantId": pid,
                    "teamId": team,
                    "championId": champs[lane],
                    "stats": {"roleBoundItem": ITEM[lane], "gameEndedInEarlySurrender": False},
                }
            )
    if remake:
        out[0]["stats"]["gameEndedInEarlySurrender"] = True
    return out


def _game(game_id: int, participants=None) -> dict:
    return {
        "gameId": game_id,
        "queueId": 420,
        "gameVersion": "16.19.821.7343",
        "gameCreation": 1_700_000_000_000 + game_id,
        "gameDuration": 1800,
        "teams": [{"teamId": 100, "win": "Win"}, {"teamId": 200, "win": "Fail"}],
        "participants": participants or _participants(),
    }


def _timeline(frames: int = 8, bonus: float = 0.0, kills=()) -> dict:
    """Timeline à `frames` images. Tous identiques, sauf le top bleu : +`bonus` CS à chaque image.
    `kills` : (timestamp ms, killerId, victimId), rangés dans l'image de leur minute."""
    out = []
    for minute in range(frames):
        pf = {str(pid): {"minionsKilled": 10 * minute, "xp": 100 * minute} for pid in range(1, 11)}
        pf[str(BLUE_TOP_PID)]["minionsKilled"] += bonus
        out.append({"timestamp": minute * 60_000, "participantFrames": pf, "events": []})
    for ts, killer, victim in kills:
        out[min(ts // 60_000, frames - 1)]["events"].append(
            {"type": "CHAMPION_KILL", "timestamp": ts, "killerId": killer, "victimId": victim}
        )
    return {"frames": out}


def _store(path: Path, games) -> Path:
    """Écrit `crawl.db` au schéma de SCHEMA avec les couples (partie, timeline) donnés."""
    db = sqlite3.connect(path)
    db.executescript(SCHEMA)
    for game, timeline in games:
        store_game(db, game, timeline, depth=0)
    db.commit()
    db.close()
    return path


def test_lane_rows_mesure_les_ecarts_du_top():
    rows = li.lane_rows(_game(1), _timeline(bonus=10))

    assert rows["top"] == (266, 62, {"cs_5": 10.0, "kills_6": 0.0, "xp_3": 0.0})
    assert set(rows) == set(LANES)


def test_lane_rows_exclut_remake_et_timeline_courte():
    assert li.lane_rows(_game(1, _participants(remake=True)), _timeline()) == {}
    assert li.lane_rows(_game(2), _timeline(frames=6)) == {}


def test_kill_avant_six_minutes_seulement_et_entre_adversaires():
    before = li.lane_rows(_game(1), _timeline(kills=[(359_999, BLUE_TOP_PID, RED_TOP_PID)]))
    at_six = li.lane_rows(_game(2), _timeline(kills=[(360_000, BLUE_TOP_PID, RED_TOP_PID)]))
    red_kill = li.lane_rows(_game(3), _timeline(kills=[(100_000, RED_TOP_PID, BLUE_TOP_PID)]))
    other_pair = li.lane_rows(_game(4), _timeline(kills=[(100_000, 2, RED_TOP_PID)]))

    assert before["top"][2]["kills_6"] == 1
    assert at_six["top"][2]["kills_6"] == 0
    assert red_kill["top"][2]["kills_6"] == -1
    assert other_pair["top"][2]["kills_6"] == 0


def test_compute_effet_signe_et_retreci_gain_positif_et_exclusions(tmp_path):
    n = 20
    games = [(_game(i), _timeline(bonus=10)) for i in range(1, n + 1)]
    # Remake et timeline courte : exclues du comptage, même avec les champions A et B.
    games.append((_game(100, _participants(remake=True)), _timeline(bonus=10)))
    games.append((_game(101), _timeline(frames=6, bonus=10)))
    path = _store(tmp_path / "crawl.db", games)

    result = li.compute(path)

    assert result["games"]["top"] == n
    effect_a, count_a = result["effects"]["top"][str(266)]["cs_5"]
    effect_b, count_b = result["effects"]["top"][str(62)]["cs_5"]
    assert effect_a == pytest.approx(10 * n / (n + K))
    assert effect_b == pytest.approx(-10 * n / (n + K))
    assert (count_a, count_b) == (n, n)
    assert result["gain"]["top"]["cs_5"] > 0


def test_compute_leve_si_crawl_absent(tmp_path):
    with pytest.raises(FileNotFoundError):
        li.compute(tmp_path / "absent.db")


def test_expected_seuil_et_champion_inconnu():
    indices = {
        "gain": {"top": {"cs_5": 0.2, "kills_6": 0.005, "xp_3": 0.02}},
        "effects": {
            "top": {
                "266": {"cs_5": [1.5, 40], "kills_6": [0.2, 40], "xp_3": [-0.3, 50]},
                "62": {"cs_5": [-0.5, 30], "kills_6": [0.1, 30], "xp_3": [0.1, 30]},
            }
        },
    }

    rows = li.expected(indices, "top", 266, 62)

    assert [r["metric"] for r in rows] == ["cs_5", "xp_3"]  # kills_6 sous le seuil
    assert rows[0] == {
        "metric": "cs_5",
        "label": "CS à 5 min",
        "value": pytest.approx(2.0),
        "n_me": 40,
        "n_them": 30,
    }
    assert rows[1]["value"] == pytest.approx(-0.4)
    assert li.expected(indices, "top", 999, 62) == []
    assert li.expected({}, "top", 266, 62) == []


def test_load_indices_cle_absente_ou_json_corrompu():
    conn = sqlite3.connect(":memory:")
    conn.execute("CREATE TABLE db_meta (key TEXT PRIMARY KEY, value TEXT, updated_at TEXT)")
    assert li.load_indices(conn) == {}

    conn.execute(
        "INSERT INTO db_meta (key, value) VALUES (?, ?)", (li.LANE_INDICES_META_KEY, "{pas du json")
    )
    assert li.load_indices(conn) == {}

    conn.execute("UPDATE db_meta SET value = ?", (json.dumps({"gain": {}}),))
    assert li.load_indices(conn) == {"gain": {}}
    conn.close()
