# Import à blanc des données personnelles (SPEC-62, tâche 320)

**Date** : 2026-12-09, après le commit `3e7a3b2`. Source : `data/db.db` (125,8 Mo) et les JSON personnels de la racine.
Commande, lancée par @pj35 depuis `rust/` :

```
cargo run -p import-legacy -- --db ../data/db.db --json-dir .. --model ../data/winprob_model.json --dry-run
```

Le fichier `--dry-run` est créé dans un dossier temporaire, puis effacé. La base source est seulement lue.

## Lignes par table

Pour chaque table, le nombre de lignes écrites est égal au nombre de lignes lues.

| Table | Lues | Écrites |
|---|---:|---:|
| champions | 173 | 173 |
| champion_roles | 865 | 865 |
| matchups | 57 153 | 57 153 |
| synergies | 49 383 | 49 383 |
| champion_scores | 508 | 508 |
| accounts | 3 | 3 |
| games | 437 | 437 |
| predictions | 471 | 471 |
| prediction_picks | 4 710 | 4 710 |
| rank_snapshots | 725 | 725 |
| coaching_goals | 34 | 34 |
| goal_verdicts | 663 | 663 |
| game_findings | 772 | 772 |
| game_metrics | 71 675 | 71 675 |
| game_impacts | 155 792 | 155 792 |
| game_plans | 51 | 51 |
| pools | 15 | 15 |
| pool_champions | 84 | 84 |
| role_pools | 5 | 5 |
| pool_exclusions | 137 | 137 |
| pool_swipes | 12 | 12 |
| settings | 1 | 1 |
| strategies | 2 | 2 |
| model_artifacts | 1 | 1 |

La spec attendait 469 × 10 choix de champions. Le Live Coach a ajouté deux parties à la base le jour même, d'où 471 prédictions et 4 710 choix, toujours 10 par prédiction.

## Messages

L'import n'a émis aucun avertissement (`[ALERTE]`). Il a affiché deux messages `[INFO]` :

- `calibration.json absent` : ce fichier n'existe pas dans `data/`, la version Python n'en a jamais écrit ici. La table `model_artifacts` reçoit donc seulement le modèle `winprob`.
- `préférences reprises (12)` : `auto_hover`, `auto_accept_queue`, `auto_ban_hover`, `pool_name`, `pools_by_role`, `motion`, `active_strategy`, `strategies`, `pool_swipe`, `pool_exclusions`, `meta_lane`, `scrape_tier`.

Les 15 pools sont tous repris. Aucun rôle de pool n'a été ramené à NULL et aucun doublon n'a été signalé.

## Tailles et durée

| Mesure | Valeur |
|---|---|
| Bruts de parties avant compression | 80,2 Mo |
| Bruts après zstd niveau 3 (`RAW_ZSTD_LEVEL`) | 9,96 Mo, ratio 8,05 |
| Base Rust produite (`--out`, relancé juste après) | 34,8 Mo |
| Durée (build `dev`, non optimisé) | 18,4 s |

## Vérification de bout en bout

J'ai relancé l'import vers un fichier (`--out`) quelques minutes plus tard, puis relu ce fichier avec `sqlite3`. Les résultats :

- `accounts` contient 3 lignes.
- `predictions` contient 472 lignes et `prediction_picks` 4 720, toujours 10 par prédiction. Une partie avait été ajoutée entre-temps.
- Aucune table ne déroge au mode `STRICT`.
- `PRAGMA foreign_key_check` ne renvoie rien.

## Phase 3 : import du crawl et recalcul du coaching (SPEC-64, critère 8)

Lancé par @pj35 le 2026-12-11 ; commandes dans l'en-tête de `rust/crates/ls-model/tests/recompute_coaching.rs`.

- Import de la base : 24 tables, lignes lues = écrites (444 parties, 72 860 métriques, 788 constats),
  bruts 81,6 Mo → 10,1 Mo, 13,5 s.
- Import de `crawl.db` : 33 770 parties, 131 891 joueurs, 5 217 673 historiques, lus = écrits ; bruts
  4,16 Go → 496 Mo (×8,4), 21 min 32 s.
- Recalcul du coaching depuis `games` : 432 parties analysées, 12 passées. `game_metrics` : 72 860
  lignes, 0 écart à 1e-9. `game_findings` : 789 recalculés contre 788 importés, 1 écart.

**L'écart** : la partie 8042584642 (top, 2026-11-10) n'a aucun constat dans la base Python, ses
métriques si. Le Rust y trouve un constat positif `damage_per_min` (z 1,445, norme sur 41 parties). Le
Python actuel, rejoué sur une copie en mémoire de `db.db`, trouve le même constat : grille et seuil
inchangés depuis le 2026-09-29, l'écart vient de la base. Cause probable : `analyze_game` écrit les
métriques puis les constats en deux écritures validées séparément ; une interruption entre les deux
laisse la partie sans constat, et elle n'est jamais reprise (une partie est « analysée » dès qu'elle a
des métriques). Le Rust écrit les deux dans une transaction (`store_game_analysis`). Bug Python non
corrigé (ADR-005 : sans gêne d'usage, un constat sur 789).

**Entraînement de bout en bout (critère 6)** : `ls-train --crawl <import>/crawl.db` contre
`report(Path("data/crawl.db"))` du Python, tous deux sans a priori de draft (un `--crawl` ou un chemin
le met à 0 des deux côtés) : 254 882 images d'entraînement, 63 313 de validation ; Brier 0,1542 sans
l'or, 0,1520 avec, 0,1547 en validation croisée, écarts par décile 2,2 / 3,0 / 1,6 pts, identiques à 4
décimales. Identifiants différents (`wp-a9fe8531` contre `wp-0c532ef4`) : SHA-256 contre SHA-1, voir la
spec §8. Durée Python 27 min 23 s. Pour mémoire, le Python avec le draft de `db.db` donne 0,1528 /
0,1505 / 0,1525.

**Scrape réel (critère 7)** : `ls-update --out <import>/import.db` : 343 pages planifiées, 859 ok, 0
en échec, 57 355 matchups et 48 837 synergies, 0 avertissement, 95 s ; puis `champion_scores` (511
lignes), shrink K (2 tables), `pick_order` (10 picks) et `lane_indices` (32 400 parties top) recalculés.
