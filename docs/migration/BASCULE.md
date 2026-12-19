# Bascule vers l'application Rust (SPEC-69, tâches 377 et 378)

**Début** : 2026-12-18. **Fin** : quand 14 jours (le 2027-01-01 au plus tôt) ou 20 parties classées
sont passés sans incident bloquant ouvert (SPEC-69 §4.3). Pendant ce temps, seule l'application Rust
sert ; le Python reste lançable en secours (`python lol_coach.py`), sans être utilisé.

## Point de départ

| Élément | État |
|---|---|
| Exécutable | `LeagueStatsCoach_Release/LeagueStatsCoach.exe`, version 10.0.0 (`cargo xtask dist`, commit `c62916e`), `--check` sort 0 |
| Données personnelles | importées le 2026-12-18 depuis `data/` ([IMPORT_FINAL.md](IMPORT_FINAL.md)), origine `2026-12-18 c62916e` |
| Crawl | 37 745 parties, 5 412 350 historiques importés |
| Référentiel | scrape Rust `ls-update` du 2026-12-18 (tier `emerald_plus`) : 843 pages, 0 échec, 57 151 matchups, 48 153 synergies, 0 avertissement, 93 s ; recalculs `champion_scores`, shrink K, `pick_order`, `lane_indices`, `pool_bans` réussis |
| Modèle | `ls-train --save` du 2026-12-18 : `wp-321ece3f`, 254 821 images d'entraînement, 63 668 de validation ; Brier 0,1557 sans l'or, 0,1529 avec, 0,1537 en validation croisée à 5 blocs (référence constante 0,2498) ; calibration acceptée |

Le scrape Rust ne prend que des requêtes GET (SPEC-63) : 93 s, contre environ 45 min pour le scrape
Python.

## Parties jouées

Une ligne par session : date, parties classées jouées avec l'application Rust, total cumulé.

| Date | Parties | Cumul | Remarque |
|---|---:|---:|---|

## Incidents

Gravité : **bloquant** (empêche de jouer avec le coach ou fausse un conseil), **gênant** (contournable),
**mineur**. Un incident bloquant ouvert suspend le décompte.

| # | Date | Gravité | Description | Correctif | État |
|---|---|---|---|---|---|
| 1 | 2026-12-18 | bloquant (proposée, à confirmer par @pj35) | Yorick top, partie de 22:13 : ni runes, ni sorts, ni sets d'objets écrits. OneTricks refuse l'application Rust (429, contrôle anti-bot), sans que la cause soit journalisée ni l'alerte affichée | LoLalytics en repli, cause au journal, bandeau sur l'écran de draft ([ADR-006](../adr/ADR-006-build-onetricks-puis-lolalytics.md)) ; régression dans `ls-live/tests/regression.rs` | Corrigé dans le code le 2026-12-19 ; ouvert jusqu'à une draft réelle réussie |

Les accrocs de l'import (bases de la recette en place, journal Python
interrompu, mauvais dossier de JSON) sont dans [IMPORT_FINAL.md](IMPORT_FINAL.md) : ils ont précédé
la période d'usage.
