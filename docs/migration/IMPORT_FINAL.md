# Import définitif des données Python (SPEC-69, tâche 377)

**Date** : 2026-12-18, au commit `c62916e` (version 10.0.0). Sources : `data/db.db` (125,5 Mo),
`data/crawl.db` (1,77 Go), `data/winprob_model.json` et les JSON personnels de la racine. Destination :
le dossier de données de l'OS (`%APPDATA%\LeagueStatsCoach\data`). Les sources sont seulement lues ;
`data/` reste intact (SPEC-69 §2).

## Déroulé

L'import ne s'est pas fait en une seule commande `--final`. Voici les quatre passes, toutes lancées
depuis `rust/` :

1. `--final` refusé avant toute écriture : la base du crawl de la recette 6b contenait déjà 20 parties.
   Les deux bases de la recette ont été renommées `leaguestats.recette-6b.db` et `crawl.recette-6b.db`.
   Leurs 20 parties sont toutes dans `data/db.db`, et leur seule prédiction est un essai du 2026-12-13.
2. `--final` relancé : la base principale est écrite, mais pas le crawl. `data/crawl.db` avait encore un
   journal chaud (`crawl.db-journal`, 18:38), laissé par une transaction Python interrompue. Une source
   ouverte en lecture seule ne peut pas le rejouer : erreur SQLite 776 (`READONLY_ROLLBACK`). C'est le
   cas limite décrit dans `import_final`. Une ouverture en écriture par `sqlite3` a annulé la transaction ;
   seules les données validées restent.
3. `--crawl ../data/crawl.db` seul : crawl importé (tableau ci-dessous).
4. La passe 2 avait pris `--json-dir ../data` au lieu de `..` : pools, préférences et stratégies
   manquaient. Cette base, qui n'avait servi à rien d'autre, a été renommée
   `leaguestats.import-sans-json.db`. L'import a été refait sans `--final` :

   ```
   cargo run --release -p import-legacy -- --db ../data/db.db --json-dir .. --model ../data/winprob_model.json
   ```

   L'origine `settings.imported_from = '2026-12-18 c62916e'` a ensuite été écrite par `sqlite3`,
   avec la même requête que `--final`.

## Base principale : lignes par table

Pour chaque table, le nombre de lignes écrites est égal au nombre de lignes lues.

| Table | Lues | Écrites |
|---|---:|---:|
| champions | 173 | 173 |
| champion_roles | 865 | 865 |
| matchups | 57 153 | 57 153 |
| synergies | 49 383 | 49 383 |
| champion_scores | 508 | 508 |
| accounts | 3 | 3 |
| games | 462 | 462 |
| predictions | 494 | 494 |
| prediction_picks | 4 940 | 4 940 |
| rank_snapshots | 769 | 769 |
| coaching_goals | 34 | 34 |
| goal_verdicts | 663 | 663 |
| game_findings | 818 | 818 |
| game_metrics | 75 740 | 75 740 |
| game_impacts | 164 209 | 164 209 |
| game_plans | 51 | 51 |
| pools | 16 | 16 |
| pool_champions | 85 | 85 |
| role_pools | 5 | 5 |
| pool_exclusions | 137 | 137 |
| pool_swipes | 12 | 12 |
| settings | 1 | 1 |
| strategies | 2 | 2 |
| model_artifacts | 1 | 1 |

Bruts de parties : 84,8 Mo avant compression, 10,5 Mo après zstd (ratio 8,05). Durée : 15 s.

## Crawl : lignes par table

| Table | Lues | Écrites |
|---|---:|---:|
| crawl_games | 37 745 | 37 745 |
| crawl_players | 135 929 | 135 929 |
| crawl_histories | 5 412 350 | 5 412 350 |

Bruts de parties : 4,65 Go avant compression, 555 Mo après (ratio 8,4). Durée : 41 min 39 s.

## Messages

- **Un avertissement** (`[ALERTE]`) : le pool « YORICK » a le rôle `custom`, qui n'est pas un poste.
  Il est importé sans poste, avec ses champions. Ce pool est apparu après l'import à blanc du
  2026-12-09 (15 pools alors, 16 aujourd'hui). Le critère 1 de la SPEC-69 (« 0 avertissement ») n'est
  donc pas tenu à la lettre ; aucune donnée n'est perdue.
- `calibration.json absent` : comme à l'import à blanc, la version Python n'en a jamais écrit.
- `préférences reprises (12)` : `auto_hover`, `auto_accept_queue`, `auto_ban_hover`, `pool_name`,
  `pools_by_role`, `motion`, `active_strategy`, `strategies`, `pool_swipe`, `pool_exclusions`,
  `meta_lane`, `scrape_tier`.

## Fichiers mis de côté

Dans `%APPDATA%\LeagueStatsCoach\data`, ces fichiers sont à supprimer à la main après la période
d'usage : `leaguestats.recette-6b.db`, `crawl.recette-6b.db` et `leaguestats.import-sans-json.db`.
Les fichiers `leaguestats.db-wal` et `-shm` appartiennent à la base en service : il ne faut pas les
supprimer.
