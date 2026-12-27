# Bascule vers l'application Rust (SPEC-69, tâches 377 et 378)

**Début** : 2026-12-18. **Fin** : quand 14 jours (le 2027-01-01 au plus tôt) ou 20 parties classées
sont passés sans incident bloquant ouvert (SPEC-69 §4.3). Pendant ce temps, seule l'application Rust
sert ; le Python reste lançable en secours (`python lol_coach.py`), sans être utilisé.

**Bascule actée par @pj35 le 2026-12-27** : 32 parties classées jouées (30 complètes), « plus rien à
signaler ». Bilan et écarts acceptés en fin de page.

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

Relevé le 2026-12-27 dans `leaguestats.db` (table `games`, file 420, heure de début locale) : les 32 parties
ont leur prédiction, leur issue, leur timeline ; 31 ont l'écran de fin.

| Date | Parties | Cumul | Remarque |
|---|---:|---:|---|
| 2026-12-18 | 1 | 1 | Incident n° 1 |
| 2026-12-19 | 2 | 3 | |
| 2026-12-20 | 4 | 7 | |
| 2026-12-21 | 6 | 13 | |
| 2026-12-22 | 5 | 18 | Import OneTricks rétabli à 16:18 (`3ac71fe`) ; écran de fin de la partie de 23:55 non capturé |
| 2026-12-23 | 3 | 21 | |
| 2026-12-24 | 4 | 25 | |
| 2026-12-27 | 7 | 32 | Dont deux parties écourtées (77 s et 227 s) |

## Incidents

Gravité : **bloquant** (empêche de jouer avec le coach ou fausse un conseil), **gênant** (contournable),
**mineur**. Un incident bloquant ouvert suspend le décompte.

| # | Date | Gravité | Description | Correctif | État |
|---|---|---|---|---|---|
| 1 | 2026-12-18 | bloquant (proposée, à confirmer par @pj35) | Yorick top, partie de 22:13 : ni runes, ni sorts, ni sets d'objets écrits. OneTricks refuse l'application Rust (429, contrôle anti-bot), sans que la cause soit journalisée ni l'alerte affichée | LoLalytics en repli, cause au journal, bandeau sur l'écran de draft ([ADR-006](../adr/ADR-006-build-onetricks-puis-lolalytics.md)) ; régression dans `ls-live/tests/regression.rs` | **Clos par @pj35 le 2026-12-27**. Repli livré le 2026-12-19, OneTricks rétabli le 2026-12-22, 14 parties complètes depuis. Le repli LoLalytics n'a pas de preuve en draft réelle (CA15) : seuls les tests le couvrent |

Les accrocs de l'import (bases de la recette en place, journal Python
interrompu, mauvais dossier de JSON) sont dans [IMPORT_FINAL.md](IMPORT_FINAL.md) : ils ont précédé
la période d'usage.

## Bilan et écarts acceptés

- **Durée** : le seuil de 20 parties est atteint (30 complètes). Lu à la lettre, un incident bloquant ouvert
  suspend le décompte : 14 parties complètes seulement suivent le rétablissement d'OneTricks. @pj35 a clos
  l'incident et acté la bascule en connaissance de ce compte.
- **Draft affichée** : p90 de 1,9 s sur 36 drafts (médiane 1,2 s, max 2,3 s), au-dessus du seuil bloquant de
  1 s de SPEC-67. Seuil levé par @pj35. La draft est vue par la boucle en 0,1 s au plus (Python : p90 4,9 s).
- **CA15 du repli LoLalytics** : non vérifié en draft réelle, OneTricks répondant de nouveau.
- **Données** : trois actualisations réelles depuis l'import (851, 853 et 847 pages, 0 échec). L'arrêt d'une
  actualisation en cours n'a pas laissé de trace : non vérifié en réel.
- **Retour en arrière** : tag `python-final`, `data/` du Python intact.
