# SPEC-64 — Migration Rust, phase 3 : `ls-model` (analysis, winprob, coaching)

**Statut** : 🟠 Implémentée le 2026-12-11 (330 à 341, écarts en §8). Rédigée le 2026-12-11, arbitrages
validés par @pj35 le 2026-12-11 (§2). Reste la recette de @pj35 : import à blanc de la vraie base et de
`crawl.db`, recalcul du coaching (critère 8), `ls-train` de bout en bout, scrape réel par `ls-update`
(critère 7).

**Origine** : @pj35, 2026-12-11 — « Migration Rust Phases 3 à 7, dans des specs séparées » ; phase 3 de
l'[ADR-005](../adr/ADR-005-migration-rust.md) : « `ls-model` : analysis, winprob, coaching ».

**Effort** : ~7 jours, 12 tâches (§5, 47 pts).

---

## 1. Constat

Mesuré le 2026-12-11 sur `7612efb`.

- **Code Python à porter** : `src/analysis` 5 172 lignes (29 fichiers), `src/winprob` 2 514 (14),
  `src/coaching` 2 119 (12). Un parcours des imports depuis `src/client/*` et `src/pipeline.py`
  (script jetable, AST) laisse de côté `analysis/pool_statistics.py`, `coaching/moneyball.py` et
  `winprob/retrain.py` : aucun appelant hors scripts d'étude.
- **Fonctions pures sur le brut LCU** : `winprob/state.py`, `winprob/form.py`, `coaching/metrics.py`
  (docstrings : « Fonctions pures »). Les modules qui parlent au LCU (`winprob/crawl.py`,
  `winprob/scout.py`, `coaching/capture.py`, `coaching/post_game_watcher.py`) importent `LCUClient`.
- **Couches** (`rust/xtask/src/main.rs:11`) : `ls-model` dépend de `ls-domain` et `ls-db` seulement ; aucun
  crate de produit sauf `ls-app` ne voit `ls-lcu`.
- **Dépendances croisées Python** : `coaching/grid.py:16` lit les pages OneTricks par
  `draft/loadout.fetch_page` (HTTP) ; `coaching/progression.py:13` prend `binomial_tail` dans
  `draft/loadout.py` ; `coaching/capture.py:31` prend `_to_points` dans `draft/final_analysis.py`.
- **Recalculs après scrape** (`src/pipeline.py:393` à `:470`) : `champion_scores`, bans des pools (phase 4),
  shrink K (`refresh_shrink_k`), ordre de pick (`compute_blindability` puis `pick_order`, best-effort),
  indices par poste (`lane_indices.compute(crawl.db)`, best-effort). Les trois derniers s'écrivent dans
  `db_meta`, sans table Rust (SPEC-62 §7 : « `db_meta` avec son consommateur »).
- **Modèle `winprob`** : `train.py:64` tire les images par `random.Random(seed).random() < keep` (seed 0)
  puis ajuste par Newton (`model.py:111`, `fit`) ; l'identifiant `wp-<sha1>` (`model.py:66`) hache
  `json.dumps` de Python, non reproductible tel quel (SPEC-62 §4).
- **`crawl.db`** : 1,77 Go, 33 770 parties dont 33 753 lues (`crawl_games.raw` non NULL), tables
  `crawl_frontier`, `crawl_games`, `crawl_histories`. Absent de l'extrait de parité (SPEC-61 §7 : liste
  blanche à étendre en phase 3 après anonymisation). `data/db.db` : 444 parties personnelles
  (`game_records`), absentes de `parity.db` aussi.
- **Base Rust** : `model_artifacts` a un `CHECK (name IN ('winprob', 'calibration'))`
  (`0002_personal.sql:203`), les tables de coaching dérivées (`game_metrics`, `game_findings`,
  `game_impacts`) sont importées telles quelles (SPEC-62 §2).

## 2. Objectif et arbitrages

Porter en Rust tout le calcul de `src/analysis`, `src/winprob` et `src/coaching` atteint par le client,
prouvé égal au Python par le banc de parité, sans aucun accès au LCU.

| Sujet | Décision |
|---|---|
| Code qui lit le LCU (crawl, éclaireur, capture, veille d'après-partie) | **Validé (@pj35, 2026-12-11)** : nouveau crate `ls-live` en phase 5 (SPEC-66). Ici, seules les fonctions pures qu'ils appellent (déballage, stockage, `form`, `impact`, `findings`) |
| Parité de l'entraînement | **Validé (@pj35, 2026-12-11)** : mêmes images tirées (MT19937 de Python reproduit), coefficients à 1e-6, Brier et calibration du rapport à 1e-4 ; inférence à 1e-9 |
| `crawl.db` | **Validé (@pj35, 2026-12-11)** : fichier Rust séparé (bruts zstd), importé à blanc ici, définitivement en phase 7 |
| Fluidité | **Validé (@pj35, 2026-12-11)** : rapportée ici (temps d'une évaluation de draft, d'un entraînement) ; seuil bloquant en phase 4 |
| Valeurs dérivées de `db_meta` (shrink K, ordre de pick, indices par poste) | **Validé (@pj35, 2026-12-11)** : table `derived_values` (clé en liste fermée, JSON, date de calcul) plutôt qu'élargir le `CHECK` de `model_artifacts` (reconstruction de table en SQLite) |
| Pages OneTricks lues par la grille | **Validé (@pj35, 2026-12-11)** : lecture HTTP dans `ls-scrape::onetricks` (dès cette phase, réutilisée par le loadout en phase 4), décodage en struct ; `ls-model` ne reçoit que la struct |
| Identifiant du modèle | **Validé (@pj35, 2026-12-11)** : `wp-` + 8 premiers hex du SHA-256 du JSON `serde_json` des entrées et poids ; les prédictions importées gardent leur ancien identifiant |
| Modules non portés | **Validé (@pj35, 2026-12-11)** : `pool_statistics.py`, `moneyball.py`, `retrain.py` (aucun appelant) |
| `binomial_tail`, `_to_points` | **Décidé ici** : dans `ls-model::stats` (fonctions pures), `ls-draft` les réutilise |

## 3. Approches considérées

**Accès aux données.**

| Approche | Pour | Contre |
|---|---|---|
| **A. Matrices chargées une fois en mémoire** (`MatchupMatrix`, port de `analysis/matchup_cache.py`), fonctions pures dessus (retenue) | Calcul sans I/O, testable sur des matrices synthétiques, rapide en draft | ~57 k matchups + 49 k synergies en mémoire (quelques Mo) |
| B. Requêtes `sqlx` à chaque calcul, comme le Python hors cache | Mémoire minimale | Lent en draft, I/O dans chaque test |

**Entraînement.** Porter `fit` en Rust (retenu) plutôt que garder le Python jusqu'à la phase 7 : le Python
disparaît, le modèle doit rester réentraînable. Le tirage reproduit MT19937 par le crate `rand_mt`
(`Mt::new_with_key`, `init_by_array` de CPython) plutôt qu'une réécriture maison.

## 4. Détail

### 4.1 Correspondance des modules

| Python | Rust (`rust/crates/ls-model/src/`) |
|---|---|
| `analysis/matchup_cache.py`, `aggregation.py`, `probability.py` | `matrix.rs` (`MatchupMatrix::load(&Db)`), `aggregate.rs` |
| `analysis/shrink.py`, `scoring.py`, `champion_scores.py`, `calibration.py` | `shrink.rs`, `scoring.rs`, `champion_scores.rs`, `calibration.rs` |
| `analysis/mastery.py`, `game_eval.py`, `strategy.py`, `exposure.py`, `one_ply_lookahead.py` | `mastery.rs`, `game_eval.rs` (`GameEvaluator`), `strategy.rs` (`Strategy`, `WeightedEvaluator`), `exposure.rs`, `lookahead.rs` |
| `analysis/blindability.py`, `pick_order.py`, `lane_indices.py`, `lane_restante.py`, `tier_list.py`, `team_analysis.py` | `blindability.rs`, `pick_order.rs`, `lane_indices.rs`, `lane_restante.rs`, `tier_list.rs`, `team.rs` |
| `analysis/pool_*.py`, `trio_*.py`, `ban_recommendations.py`, `recommendations.py` | `pool/` (`value`, `tree`, `generator`, `swipe`), `trio/`, `bans.rs`, `recommend.rs` |
| `winprob/state.py`, `model.py`, `train.py`, `report.py` | `winprob/state.rs`, `model.rs` (`WinModel`, `fit`, `score`, `evaluate`), `train.rs`, `report.rs` |
| `winprob/form.py`, `impact.py`, `draft.py`, `live.py`, `pending.py` ; fonctions pures de `crawl.py` (`unpack`, `store_*` hors I/O LCU) | `winprob/form.rs`, `impact.rs`, `draft.rs`, `live.rs`, `pending.rs`, `crawl.rs` |
| `coaching/metrics.py`, `findings.py`, `goals.py`, `grid.py`, `progression.py`, `report.py`, `results.py`, `ranked.py` | `coaching/` (même nom par fichier) |
| `draft/loadout.binomial_tail`, `draft/final_analysis._to_points` | `stats.rs` |

Chaque fonction publique garde le nom Python en `snake_case`, une doc `///` et des entrées typées
(`ChampionId`, `Role`, structs de `ls-domain`), jamais de dictionnaire libre. Le brut LCU se lit par des
structs `serde` partielles (`#[serde(default)]` sur les champs optionnels du Python).

### 4.2 Constantes

`analysis_config`, `winprob_config` (`src/config_winprob.py`), `coaching_config` (`src/config_coaching.py`)
et `game_plan_config` passent dans `ls-domain::config`, sous-modules `analysis`, `winprob`, `coaching`,
même nom en `SCREAMING_SNAKE_CASE`, même valeur, commentaire d'origine repris. Seules les constantes lues
par du code porté entrent (un `rg` du nom dans le code porté le vérifie).

### 4.3 Base

- `rust/crates/ls-db/migrations/0004_derived_values.sql` : `derived_values(key TEXT PRIMARY KEY CHECK (key IN
  ('shrink_k', 'pick_order', 'lane_indices')), value TEXT NOT NULL CHECK (json_valid(value)), computed_ms
  INTEGER NOT NULL) STRICT`. Dépôt `ls-db/src/repo/derived.rs` : `put_derived`, `get_derived`.
- **Crawl** : migrations séparées `ls-db/migrations_crawl/0001_crawl.sql` (`crawl_players`, `crawl_games`
  avec `raw_zst BLOB`, `crawl_histories`, STRICT, `puuid` en clé, aucune donnée personnelle de @pj35), type
  `CrawlDb` (`CrawlDb::default_path()` = `crawl.db` du dossier de données de l'OS), dépôt
  `ls-db/src/repo/crawl.rs`. La base jetable de `cargo sqlx prepare` reçoit les deux jeux de migrations
  (préfixe `crawl_` sans collision) : la règle de `.claude/rules/rust.md` est complétée en conséquence.
- **Import à blanc** : `import-legacy --crawl <data/crawl.db> --crawl-out <tmp>` (lecture seule, comptes lus
  = écrits, rapport dans `docs/migration/IMPORT_DRY_RUN.md`).

### 4.4 Recalculs après scrape

`ls-scrape::run` reste sans `ls-model` (couches). Le binaire `ls-update` appelle, après un run `ok` ou
`partial`, `ls_model::refresh::after_scrape(&Db, Option<&CrawlDb>) -> RefreshReport` : `champion_scores`
(remplacés en transaction), shrink K, ordre de pick, indices par poste. Les deux derniers sont best-effort
comme le Python (`[ALERTE]`, la valeur précédente reste) ; `crawl.db` absent → indices sautés (`[INFO]`).
`xtask layers` : `ls-update` gagne `ls-model`.

### 4.5 Entraînement (`rust/tools/ls-train/`)

`ls-train [--crawl <fichier>] [--save]` : rapport sur la console (comme `python -m src.winprob.train`), et
avec `--save` une ligne `model_artifacts` (`name = 'winprob'`, version = date d'entraînement). Tirage :
`rand_mt::Mt::new_with_key([seed])`, `random()` = `genrand_res53` de CPython ; une sonde `mt_random` (1 000
valeurs pour les seeds 0 et 42) le prouve.

### 4.6 Parité

- **Extrait** : `scripts/parity/extract_fixture.py` gagne `crawl_parity.db` (500 parties lues tirées au sort,
  seed fixe ; chaque `puuid` et pseudo remplacé par un jeton stable `p0001`…) et 40 parties personnelles
  anonymisées de la même façon dans `parity.db` (`game_records`, `raw_*`). Le test d'extrait vérifie
  qu'aucune chaîne de 78 caractères (forme d'un `puuid`) ne reste.
- **Sondes** (`scripts/parity/dump.py`, cas dans `tests/fixtures/parity/cases/<sonde>/`), une par groupe :
  `shrink`, `champion_scores`, `game_eval` (200 drafts tirées de `prediction_picks`), `mastery`, `strategy`,
  `blindability`, `pick_order`, `pool` (valeur, arbre, générateur, swipe sur `pools.json`), `bans`,
  `lane_indices`, `winprob_state`, `winprob_infer` (modèle courant sur 500 images), `winprob_fit`
  (tolérances de §2), `mt_random`, `form`, `impact`, `coaching_metrics`, `coaching_findings`, `grid`,
  `progression`, `results`.
- `ls-model/tests/parity_<groupe>.rs` compare par `ls-parity` ; égalité stricte des classements et entiers,
  1e-9 sur les flottants, sauf `winprob_fit`.

### 4.7 Tests

À côté de la parité, `ls-model/tests/` couvre ce que les cas réels n'exercent pas : matrice vide, champion
sans ligne, `proptest` sur `WinModel::predict` (probabilité dans ]0, 1[, symétrie bleu/rouge), partie de
moins de 5 min sans métrique (remake), seuils de `Thresholds` passés en argument comme en phase 2.

### 4.8 Bench

`ls-model/benches/` (Criterion non requis : un test `#[ignore]` chronométré suffit) : évaluation d'une draft
complète (`GameEvaluator`), chargement de `MatchupMatrix`, entraînement sur `crawl_parity.db`. Le Python
mesuré par `scripts/parity/baseline.py --model` sur les mêmes entrées. Résultats dans
`docs/migration/BASELINE.md`.

## 5. Tâches

| # | Tâche | Pts | Dépend de |
|---|---|---|---|
| 330 | Extrait : `crawl_parity.db` et 40 parties personnelles anonymisées, test d'anonymisation ; lancé par @pj35 | 3 | — |
| 331 | Socle : modules, constantes, `MatchupMatrix`, `derived_values`, `stats.rs` ; sondes `mt_random` | 3 | — |
| 332 | Cœur : agrégation, shrink, scoring, `champion_scores`, calibration ; sondes `shrink`, `champion_scores` | 5 | 331 |
| 333 | Évaluation : maîtrise, `GameEvaluator`, stratégies, exposition, anticipation ; sondes `game_eval`, `mastery`, `strategy` | 5 | 332 |
| 334 | Pools et ordre : blindabilité, ordre de pick, pools, trios, bans, recommandations, tier list, équipe, lane restante ; sondes | 5 | 333 |
| 335 | `winprob` inférence : état, `WinModel`, forme, impact (avec les postes de `coaching/metrics.py` et le rapport d'impact), draft, live, pending ; sondes `winprob_state`, `winprob_infer`, `form`, `impact` | 5 | 330, 331 |
| 336 | Crawl : migrations `migrations_crawl`, `CrawlDb`, dépôt, fonctions pures de `crawl.py`, import à blanc ; `lane_indices` et sa sonde | 5 | 330, 335 |
| 337 | Entraînement : `fit`, `train`, `report`, binaire `ls-train` ; sonde `winprob_fit` | 3 | 335, 336 |
| 338 | `ls-scrape::onetricks` (page, décodage `__NEXT_DATA__`) ; coaching : métriques, grille, constats ; sondes `coaching_metrics`, `grid`, `coaching_findings` | 5 | 335 |
| 339 | Coaching : progression, objectifs, rapport, résultats, rang ; sondes `progression`, `results` | 3 | 338 |
| 340 | Recalculs après scrape dans `ls-update` (`refresh::after_scrape`), couches | 2 | 334, 336 |
| 341 | Bench, recalcul du coaching sur l'import à blanc (§6, critère 8), clôture : BASELINE.md, ADR-005, statuts, `TODO.md`, index | 3 | 337, 339, 340 |

## 6. Critères d'acceptation

1. Dans `rust/` : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` et
   `cargo test --workspace` passent sous Windows et Linux, sans réseau ni `DATABASE_URL`.
2. `cargo deny check`, `cargo xtask layers` et `cargo sqlx prepare --workspace --check -- --all-targets`
   passent ; `ls-model` ne dépend que de `ls-domain` et `ls-db`.
3. `rg -n "sqlx::query" rust/crates/ls-model` ne trouve rien.
4. `cargo test -p ls-model` passe avec toutes les sondes de §4.6 ; changer une valeur `output` d'un cas
   `game_eval` le fait échouer avec le chemin JSON de l'écart.
5. `rg -n "puuid|summonerName|gameName" tests/fixtures/parity/` ne trouve aucune valeur réelle (le test
   d'extrait passe).
6. `cargo run -p import-legacy -- --crawl <crawl_parity.db> --crawl-out <tmp>/crawl.db`, puis
   `cargo run -p ls-train -- --crawl <tmp>/crawl.db` affiche Brier et calibration égaux au Python à 1e-4
   (`ls-train` lit le format Rust ; un `crawl.db` du Python est refusé sans être modifié).
7. `cargo run --release -p ls-update -- --out <tmp>` remplit `champion_scores` et les trois clés de
   `derived_values` (indices si `crawl.db` est présent).
8. Sur l'import à blanc de la vraie base par @pj35, `game_metrics` et `game_findings` recalculés en Rust
   depuis `games` égalent les lignes importées (comptes et valeurs à 1e-9), écarts listés dans
   `docs/migration/IMPORT_DRY_RUN.md`.
9. `git diff master -- src tests/conftest.py` vide ; `python -m pytest tests/ -v` reste vert.
10. BASELINE.md (section « Phase 3 »), ADR-005, statut de cette spec, `docs/specs/README.md`, `TODO.md` à
    jour. Pas d'entrée `CHANGELOG.md` : rien de visible.

**Vérification de bout en bout** : critère 8 sur la vraie base, puis
`cargo run --release -p ls-train -- --crawl <import à blanc de crawl.db>` : coefficients à 1e-6 de
`data/winprob_model.json` réentraîné le même jour par `python -m src.winprob.train`.

## 7. Hors périmètre

- ❌ Lecture du LCU (crawl, éclaireur, capture, veille d'après-partie) : `ls-live`, phase 5.
- ❌ Moteur de draft (`src/draft`) et cache des bans de pool : phase 4.
- ❌ `pool_statistics.py`, `moneyball.py`, `retrain.py` : sans appelant (§2).
- ❌ Import définitif de `crawl.db` : phase 7.
- ❌ Correction de bugs Python trouvés en route : consignés dans la spec et corrigés côté Rust (ADR-005).

## 8. Écarts d'implémentation

Consignés pendant `/implement` (tâches 330 à 334, 2026-12-11).

- **Extrait (330)** : `game_records` entre dans `parity.db`, son test vérifie l'anonymisation au lieu de
  l'absence. Clés anonymisées : `puuid`, `summonerId`, `accountId`, `currentAccountId`, `gameName`,
  `tagLine`, `summonerName`, `riotIdGameName`, `riotIdTagLine`, `riotIdTagline`, `multiUserChatId` ;
  `name` et `tag` seulement dans un objet joueur. La garde cherche aussi la forme UUID des `puuid` du LCU
  (36 caractères), en plus des 78 caractères de l'API Riot. Extrait réel lancé par @pj35 le 2026-12-11 :
  `parity.db` 14,2 Mo, `crawl_parity.db` 7,9 Mo, aucun identifiant réel au contrôle indépendant.
- **Sondes ajoutées à §4.6** : `scoring`, `calibration` (332), `exposure` (333), `recommend` (334) ;
  `mt_random` couvre aussi `randrange`, `choice` et `sample` (chemins du pool et de l'ensemble).
- **Scoring (332)** : `score_against_team` reçoit des `ChampionId` ; un nom inconnu se résout chez
  l'appelant (le score vaut 0 sans champion). `read_shrink_k` rend une erreur sur un JSON stocké illisible,
  là où le Python retombait en silence sur `CONFIDENCE_K`.
- **Docstring Python fausse (333)** : `WeightedEvaluator.contribution` à poids 1 n'égale pas
  `GameEvaluator` au bit près (30 drafts sur 200 : `sum()` compensé contre boucle simple). Le Rust
  reproduit le Python à 1e-9 ; l'égalité au bit près n'est testée que sur une matrice synthétique.
- **Bug Python corrigé côté Rust (334)** : `trio_tactics.analyze` n'imprime jamais « WEAK AGAINST » ni
  « NEUTRAL MATCHUPS » (`m.winrate` sur un tuple, `AttributeError` avalée). Le Rust les calcule
  (`delta2 < 0` parmi les 10 pires, 5 retenus ; neutres à `|delta2| < 1`), testé dans `pools.rs`.
- **Non portés** : `term_of` et `strategy_of` (gardes de `Mock` des tests Python), `draft_simple` (lit
  `input()`, lève `NameError`, sans appelant), `analyze_teams_interactive`. Les fonctions qui impriment
  rendent une struct ; `calculate_and_display_recommendations` devient `calculate_recommendations`.
- **Fixtures** : environ 6 Mo de cas pour 330 à 334 (`strategy` 2 Mo, `game_eval` 0,8 Mo, `pool` 0,8 Mo).

Consignés pendant `/implement` (tâches 335 à 341, 2026-12-11).

- **Découpage (335, 338, 339)** : `impact` lit les postes de `coaching/metrics.py`, portés avec 335 ainsi
  que le rapport d'impact ; la grille passe de 339 à 338 (les constats la lisent), les objectifs de 338 à
  339. Sonde ajoutée à §4.6 : `grid` (12 cas).
- **Lecture des parties de l'extrait (335)** : `legacy::import` personnel exige toutes les tables
  personnelles, absentes de `parity.db` ; `read_personal_games` (`ls-db/src/legacy/games.rs`) lit
  `game_records` seul, pour les sondes. `serde_json` passe en `float_roundtrip` au workspace.
- **Identifiant du modèle (335, 337)** : `wp-` + 8 hexa du SHA-256 de `(inputs, weights)` ; le Python
  prenait SHA-1, les identifiants diffèrent donc pour un même modèle (rapport de `crawl_parity.db` :
  `wp-1f409187` contre `wp-817188ea`, chiffres égaux par ailleurs).
- **Crawl (336)** : deux jeux de migrations en version 1 ; le schéma `migrations_crawl` est appliqué par
  `sqlite3` sur la base jetable de `.sqlx` et en CI (`rust.yml`, job `lint`). `created_ms` est tronqué à
  la seconde. Le JSON `lane_indices` n'a plus de `computed_utc` : la date est `derived_values.computed_ms`.
- **OneTricks (338)** : `Source::onetricks_page` a un corps par défaut qui rend une erreur ; la requête
  part avec l'agent et le délai de 20 s du scrape, là où le Python envoyait un agent Chrome 128 et 5 s.
  Les décodeurs Rust tolèrent plus d'entrées mal formées que le Python (champ absent : partie ignorée).
- **Normes du coaching (338)** : `norm_values` filtre par `account_id` (le compte de la partie) ; le
  Python filtrait par `puuid`, `NULL` valant tous les comptes. Égal sur l'extrait, à confirmer par le
  critère 8 sur la vraie base.
- **Non portés (339)** : `REVIEW_EVERY`, `RESULTS_QUEUE_IDS`, `RESULTS_LAST_GAMES`, lus seulement par
  l'interface et le Live Coach (phases 5 et 6). `statistics.mean` devient `py_sum` / n ; `erf` vient de
  `libm` (MIT).
- **Recalculs (340)** : `replace_champion_scores` vide la table puis la remplit, en transaction ; le
  Python gardait les lignes devenues incalculables. `pick_order` sur une matrice vide rend `Failed` avec
  une alerte, le Python ne disait rien. `crawl.db` est cherché à côté de la base `--out`, jamais créé.
- **K de shrink à l'import (341)** : l'importeur ne reporte pas `db_meta` (`shrink_k_*`) vers
  `derived_values` ; sans recalcul, `GameEvaluator::load` retombe sur `CONFIDENCE_K`. Le bench appelle
  `after_scrape` comme le pipeline ; la phase 7 (import définitif) devra soit les importer, soit lancer
  les recalculs.
- **Garde du format (341, vérificateur)** : `CrawlDb::open` refusait trop tard un `crawl.db` du Python
  (la migration échouait après avoir écrit dans le fichier). Il le détecte d'abord en lecture seule
  (`crawl_games` sans `_sqlx_migrations`) et rend `DbError::PythonCrawl`, fichier intact ; test dans
  `ls-db/tests/crawl.rs`. Le critère 6 est réécrit selon D5 : import d'abord, puis `ls-train`.
- **Bench (341)** : `ls-model/tests/bench.rs` et `python -m scripts.parity.baseline --model`, mêmes
  entrées ; résultats dans `docs/migration/BASELINE.md` (« Phase 3 »).
- **Critère 8 (341)** : `ls-model/tests/recompute_coaching.rs` (`#[ignore]`, `LSC_RECOMPUTE_DB`) recalcule
  sur une copie et compare à 1e-9 ; les objectifs OneTricks sont repris des lignes importées (la page a
  changé depuis). Éprouvé sur une base bâtie des 40 parties de l'extrait : 6 215 métriques et 32 constats,
  0 écart.
- **Fixtures** : environ 4,4 Mo de cas pour 335 à 339 ; `winprob_model.json` ajouté par `git add -f`
  (règle `.gitignore` du modèle réel).
