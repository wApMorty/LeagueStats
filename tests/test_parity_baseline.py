"""Tests de scripts/parity/baseline.py : lignes synthétiques uniquement, jamais logs/ réel."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent.parent))

from scripts.parity import baseline  # noqa: E402

LINES = [
    "2026-12-01 10:00:00 tour 4.2 s phase=ChampSelect | draft 3.1 | analyze 0.8",
    "2026-12-01 10:00:05 tour 6.0 s phase=InProgress | post_game 5.5",
    "2026-12-01 10:01:00 draft vue 0.3 s après l'entrée en champ select",
    "2026-12-01 10:02:00 draft vue 1.2 s après l'entrée en champ select",
    "2026-12-01 10:03:00 tour 3.5 s phase=None | crawler_step 3.5",
    "2026-12-01 10:04:00 ligne parasite sans chrono",
    "2026-12-01 10:05:00 draft vue 2.0 s après l'entrée en champ select",
    "2026-12-01 10:06:00 tour 20.0 s phase=ChampSelect | draft 18.0 | resolve_outcomes 1.0\n",
]


def test_parse_extrait_drafts_phases_et_etapes():
    data = baseline.parse(LINES)

    assert data["draft_waits"] == [0.3, 1.2, 2.0]
    assert dict(data["slow_by_phase"]) == {"ChampSelect": 2, "InProgress": 1, "None": 1}
    assert data["steps"] == {
        "draft": [3.1, 18.0],
        "analyze": [0.8],
        "post_game": [5.5],
        "crawler_step": [3.5],
        "resolve_outcomes": [1.0],
    }


def test_parse_accepte_les_lignes_sans_horodatage():
    data = baseline.parse(
        [
            "tour 4.0 s phase=Lobby | scout 4.0",
            "draft vue 0.5 s après l'entrée en champ select",
        ]
    )

    assert data["draft_waits"] == [0.5]
    assert data["steps"] == {"scout": [4.0]}
    assert dict(data["slow_by_phase"]) == {"Lobby": 1}


def test_parse_compte_la_phase_vide_et_le_tour_sans_etape():
    """`tick_timer` écrit `phase=` quand le client ne répond pas, et aucun ` | ` sans étape lente."""
    data = baseline.parse(
        [
            "2026-10-12 17:27:54 tour 4.1 s phase= | phase 1.2 | resolve_outcomes 2.0",
            "2026-11-02 10:00:00 tour 21.0 s phase=Lobby",
        ]
    )

    assert dict(data["slow_by_phase"]) == {"(vide)": 1, "Lobby": 1}
    assert data["steps"] == {"phase": [1.2], "resolve_outcomes": [2.0]}


def test_main_lit_un_dossier_temporaire(tmp_path, monkeypatch, capsys):
    (tmp_path / "draft_monitor_ticks.log").write_text("\n".join(LINES), encoding="utf-8")
    monkeypatch.setattr(baseline, "LOG_DIR", tmp_path)

    assert baseline.main() == 0
    out = capsys.readouterr().out
    assert "| Étape | Apparitions | Médiane (s) | Max (s) |" in out
    assert "| draft | 2 | 10.55 | 18.00 |" in out


def test_render_mediane_p90_et_max():
    data = baseline.parse(
        [f"draft vue {s} s après l'entrée en champ select" for s in ("1.0", "2.0", "3.0", "4.0")]
    )
    text = baseline.render(data)

    assert "| 4 | 2.50 |" in text
    assert "| 4.00 |" in text


def test_main_lit_le_dossier_donne(tmp_path, monkeypatch, capsys):
    line = "2026-12-12 10:00:00 draft vue 1.5 s après l'entrée en champ select\n"
    (tmp_path / "draft_monitor_ticks.log").write_text(line, encoding="utf-8")
    monkeypatch.setattr("sys.argv", ["baseline.py", "--logs", str(tmp_path)])
    assert baseline.main() == 0
    assert "draft_monitor_ticks.log" in capsys.readouterr().out


def test_draft_affichee_comptee_a_part_de_draft_vue():
    """SPEC-67 : l'application Rust écrit les deux lignes, le seuil porte sur l'affichage."""
    shown = [
        "2026-12-20 10:01:00 draft affichée 0.4 s après l'entrée en champ select",
        "2026-12-20 10:02:00 draft affichée 0.8 s après l'entrée en champ select",
    ]
    data = baseline.parse([*LINES, *shown])

    assert data["draft_waits"] == [0.3, 1.2, 2.0]
    assert data["shown_waits"] == [0.4, 0.8]
    assert "| Drafts affichées |" in baseline.render(data)
    assert "affichées" not in baseline.render(baseline.parse(LINES))
