# TODO — LeagueStats Coach

**Mis à jour** : 2026-12-27 (bascule vers Rust, puis thème Cercle : chantier 3.7, mené avant 1.1), 2026-11-10 d'après la roadmap de [`docs/AUDIT_2026_11.md`](docs/AUDIT_2026_11.md) §9.
**Cap** (retenu par @pj35 le 2026-11-10) : consolider puis pivoter vers un « coach de résultats ».
Le moteur de draft est gelé, hors les deux expériences de l'horizon 2.

Ce qui est livré n'est plus ici : voir `CHANGELOG.md`, `docs/specs/` et l'historique git de ce
fichier (version complète jusqu'à `080d024`). Recette groupée des 31 specs (0.1) validée en bloc
par @pj35 le 2026-11-10 (`docs/RECETTE_2026_11.md`).

Points Fibonacci, 5 ≈ une journée. Chaque chantier devient une spec par `/spec`, dans l'ordre des
horizons.

---

## Horizon 0 — Savoir si ça marche (≈ 1 semaine)

[SPEC-57](docs/specs/SPEC-57-horizon-0-savoir-si-ca-marche.md) (✅ livrée le 2026-11-10) couvre 0.2 à 0.4.
Tous les arbitrages validés par @pj35 le 2026-11-10.

| # | Tâche | Chantier | Pts | Dépend de | État |
|---|---|---|---:|---|---|
| 283 | Migration : `puuid` dans `game_records` et `predictions`, colonnes d'adhérence, historique rattaché | 0.2 | 3 | — | ✅ |
| 284 | Écriture du compte : capture, prédiction | 0.2 | 2 | 283 | ✅ |
| 285 | Lecture par compte : coaching, norme (`GRID_VERSION` 3), maîtrise, calibration, client, régression | 0.2 | 5 | 283 | ✅ |
| 286 | Alerte de base en retard sur la tête Alembic, régression | 0.2 | 2 | 283 | ✅ |
| 287 | Journal d'adhérence : n° 1 avant le lock, pick, écart | 0.3 | 3 | 284 | ✅ |
| 288 | `src/coaching/results.py` : sessions, tableaux de l'audit §3.2, adhérence | 0.4 | 3 | 285, 287 | ✅ |
| 289 | Écran Résultats à l'accueil, axes en dessous | 0.4 | 3 | 288 | ✅ |
| 290 | Clôture : CHANGELOG, statuts ; `alembic upgrade head` et recette à @pj35 | — | 1 | 286, 289 | ✅ (migration et recette à faire) |

## Horizon 1 — Coach de résultats (≈ 3 semaines)

| # | Chantier | Pts | Sortie | État |
|---|---|---:|---|---|
| 1.1 | **Garde-fou de session** : bandeau au lobby après 3 parties ou 2 défaites, avec ses propres chiffres ; rien de bloquant | 3 | Winrate des parties 4+ remesuré à 100 parties | ⬜ |
| 1.2 | **Étude « après 15 min »**, sur le modèle de SPEC-35 : impact ΔP avant et après 20 min, conversion d'une avance comparée à la population, win chance maximale atteinte dans les défaites | 8 | Une à trois métriques de fin de partie adoptées, ou l'hypothèse écartée | ⬜ |
| 1.3 | **Grille étendue** aux métriques adoptées en 1.2 ; axes à cible progressive (un axe acquis relève sa cible au lieu de revenir). Absorbe la révision de la grille de SPEC-19 (`scripts/explore_gameplay.py`, `GRID_VERSION`) | 5 | Plus aucun axe acquis en moins de 5 parties | ⬜ |
| 1.4 | **Discipline de pool** : bilan par champion et par compte, coût chiffré des champions à moins de 45 %, profil de durée par champion calculé sur `crawl.db` | 5 | Avis « ce champion te coûte X pts » sur l'écran Pool | ⬜ |
| 1.5 | **Maîtrise révisée** : variante à norme par champion rejugée, mélange avec le winrate personnel rétréci, budget d'apprentissage pour un champion neuf | 5 | Shen et Ambessa cohérents avec leurs résultats, ou statu quo motivé | ⬜ |
| 1.6 | **Plans de jeu** ([SPEC-58](docs/specs/SPEC-58-plans-de-jeu-par-champion-et-matchup.md)) : fiche par champion et par matchup (prio niv. 1-3, plan de vagues, menaces, mid game), indices mesurés sur `crawl.db`, en draft et en partie ; après 1.1 | 22 | Plan affiché en draft et en partie pour le pool top | ⬜ |

### SPEC-58 — Plans de jeu (chantier 1.6)

Rédigée le 2026-11-15 ; tous les arbitrages validés par @pj35 le 2026-11-15.

| # | Tâche | Pts | Dépend de | État |
|---|---|---:|---|---|
| 291 | Migration `game_plans`, dépôt `src/repositories/game_plans.py`, tests | 3 | — | ✅ |
| 292 | `src/analysis/lane_indices.py`, étape 4d du pipeline, `GamePlanConfig`, tests | 5 | — | ✅ (gain cs_5 top +14,0 %, 13 215 parties) |
| 293 | Écran « Plans de jeu » : routeur, templates, navigation, tests | 5 | 291, 292 | ✅ |
| 294 | Draft : `/draft/plan`, fragment compact chargé par `runes.js`, tests | 3 | 291, 292 | ✅ (rendu JS à recetter) |
| 295 | En partie : `FinalAnalysis.plan`, bloc « Plan de jeu », tests | 3 | 291, 292 | ✅ (rendu à recetter aux deux tailles) |
| 296 | Fiches de départ : brouillons résumés des guides TLA du pool top, @pj35 connecté lui-même (aucun code) | 2 | 293 | ✅ (51 fiches champion top, Reference Points résumés) |
| 297 | Clôture : CHANGELOG, statuts ; `alembic upgrade head` et recette à @pj35 | 1 | 294, 295, 296 | ⬜ |

### SPEC-59 — Duel OneTricks dans le plan de jeu (complément de 1.6)

[SPEC-59](docs/specs/SPEC-59-duel-onetricks-dans-le-plan-de-jeu.md), rédigée le 2026-11-25 ; arbitrages
validés par @pj35 le 2026-11-25. Lit `matchupSummary` dans la page du duel déjà en cache : aucune requête
en plus (ADR-003).

| # | Tâche | Pts | Dépend de | État |
|---|---|---:|---|---|
| 298 | `duel_summary.py`, `_trim` et verrou de `get_page`, constantes, fixture, vérification des tranches, tests | 3 | — | ✅ six tranches vérifiées sur la page, or à 15 min = gd15 (553,6 contre 554) |
| 299 | `duel_view`, `plan_view(duel=)`, `duel_of`, `/draft/plan`, `plan_compact.html`, tests | 3 | 298 | ✅ |
| 300 | En partie : `_plan_of`, `plan_block`, `en_partie_stage.html`, tests | 3 | 298, 299 | ✅ rendu vérifié en 1280 × 800 et 1906 × 972 (page de test, navigateur intégré) |
| 301 | Clôture : CHANGELOG, statuts, recette en draft réelle à @pj35 | 1 | 300 | ⬜ (CHANGELOG et statuts faits ; recette en draft réelle à @pj35) |

### SPEC-60 — Trois builds OneTricks dans le shop

[SPEC-60](docs/specs/SPEC-60-trois-builds-onetricks-au-ratio-du-duel.md), rédigée le 2026-11-29 ; arbitrages
validés par @pj35 le 2026-11-29. Trois sets « LS », un par onglet OneTricks (premier objet), classés au ratio part
au duel ÷ part générale ; variantes du set et affinage des objets au duel retirés ; aucune requête en plus (ADR-003).

| # | Tâche | Pts | Dépend de | État |
|---|---|---:|---|---|
| 302 | `loadout.py` : `_trim` avec onglets, `ItemSet`, `rank_builds`, `_set_blocks`, affinage des objets retiré ; constantes, fixtures, tests, scripts | 5 | — | ✅ Malphite contre Nasus 3075, 6662, 3110 ; Teemo contre Darius 2510, 3087, 6653 (fixtures du 2026-11-29) |
| 303 | `loadout_lcu.py` (trois sets) et `loadout_import.py` (rapport) ; tests ; modèle principal (boucle de draft) | 3 | 302 | ✅ |
| 304 | Clôture : CHANGELOG, statuts, recette en draft réelle à @pj35 | 1 | 303 | ⬜ (CHANGELOG et statuts faits ; recette en draft réelle à @pj35) |

## Migration Rust ([ADR-005](docs/adr/ADR-005-migration-rust.md))

Close le 2026-12-27 : bascule actée par @pj35 ([BASCULE.md](docs/migration/BASCULE.md)), Python supprimé (tag
`python-final`), version 10.0.0 publiée. Le gel des fonctionnalités est levé.

| Phase | Contenu | Spec | État |
|---|---|---|---|
| 0 | Socle, banc de parité, spike scraping, mesures de référence | SPEC-61 | ✅ |
| 1 | `ls-db` : schéma, migrations `sqlx`, dépôts, importeur des données personnelles | SPEC-62 | ✅ |
| 2 | `ls-scrape` : scrape Lolalytics par GET vers la base Rust | SPEC-63 | ✅ |
| 3 | `ls-model` : analysis, winprob, coaching | SPEC-64 | ✅ |
| 4 | `ls-draft` : moteur de draft, recommandations, loadout | SPEC-65 | ✅ |
| 5 | `ls-lcu` + `ls-live` : client LCU, boucle du Live Coach | SPEC-66 | ✅ |
| 6a | `ls-ui` + `ls-app` : socle Tauri + Leptos, écrans de partie, overlay | SPEC-67 | ✅ |
| 6b | Écrans hors partie | SPEC-68 | ✅ |
| 7 | Bascule : import des données, exécutable, suppression du Python | SPEC-69 | ✅ |

### SPEC-61 — Phase 0 : socle, banc de parité, spike scraping, mesures de référence

[Spec](docs/specs/SPEC-61-migration-rust-phase-0.md). Arbitrages validés par @pj35 le 2026-12-07 ;
code Rust portable Windows et Linux.

| # | Tâche | Pts | Dépend de | État |
|---|---|---:|---|---|
| 305 | Workspace `rust/` : 9 crates, toolchain, lints, `deny.toml`, `xtask layers` | 3 | — | ✅ |
| 306 | CI `rust.yml` (lint ubuntu, test en matrice windows + ubuntu) | 2 | 305 | ✅ vert sous Windows et Linux le 2026-12-19 |
| 307 | Règles : `.claude/rules/rust.md`, section Rust de `CLAUDE.md`, hook `rustfmt` | 2 | 305 | ✅ |
| 308 | Extrait de parité anonymisé et son test ; lancé par @pj35 | 3 | — | ✅ 6,4 Mo, patch 14 entière, aucun `puuid` |
| 309 | Banc : `dump.py`, `ls-parity`, sonde témoin `champion_names` | 5 | 305, 308 | ✅ 178 cas |
| 310 | Spike `spike-lolalytics`, lancé par @pj35 ; verdict | 5 | 305, 309 | ✅ GET seul (état Qwik), 0,23 s contre 15,3 s |
| 311 | `baseline.py`, mesures de @pj35, `docs/migration/BASELINE.md` | 2 | — | ✅ draft vue : médiane 1,0 s, p90 4,9 s (chronos manuels écartés par @pj35) |
| 312 | Clôture : statuts, ADR-005, `TODO.md`, index | 2 | 306, 307, 310, 311 | ✅ |

### SPEC-62 — Phase 1 : `ls-db`, schéma repensé, dépôts, importeur des données personnelles

[Spec](docs/specs/SPEC-62-migration-rust-phase-1.md). Arbitrages validés par @pj35 le 2026-12-09 : schéma
profond (STRICT, comptes, horodatages en ms, bruts zstd), dépôts minimaux, dérivées de coaching importées
telles quelles, JSON personnels en tables, base dans le dossier de données de l'OS.

| # | Tâche | Pts | Dépend de | État |
|---|---|---:|---|---|
| 313 | Socle : dépendances, exception `option-ext`, `ls-domain::config`, `Db`, `.sqlx/` hors ligne, `sqlx prepare --check` en CI | 3 | — | ✅ (`chrono` non maintenu remplacé par `jiff`) |
| 314 | Migration du référentiel, dépôt `reference`, tests de schéma | 3 | 313 | ✅ |
| 315 | Migration des données personnelles (parties, prédictions, rangs, coaching, plans), bruts zstd, dépôts | 5 | 313 | ✅ |
| 316 | Tables des réglages (pools, préférences, stratégies, artefacts du modèle), dépôts | 3 | 315 | ✅ |
| 317 | Importeur `legacy` des tables SQL, `legacy_schema.sql`, tests synthétiques | 5 | 314, 316 | ✅ |
| 318 | Importeur des JSON, binaire `import-legacy` | 3 | 317 | ✅ |
| 319 | Parité du référentiel et du découpage des prédictions | 3 | 317 | ✅ (10 cas `reference_tables`, 469 `predictions_split`) |
| 320 | Import à blanc sur `data/db.db` par @pj35, `docs/migration/IMPORT_DRY_RUN.md`, clôture | 2 | 318, 319 | ✅ 24 tables lues = écrites, 0 avertissement, bruts zstd ×8,05, 18 s |

### SPEC-63 — Phase 2 : `ls-scrape`, scrape Lolalytics par GET vers la base Rust

[Spec](docs/specs/SPEC-63-migration-rust-phase-2.md). Arbitrages validés par @pj35 le 2026-12-09 : synergies par
l'API `build-team` après mesure (repli headless sinon), scrape seul écrit en une transaction, pickrate ≥ 0,5 %,
4 requêtes en parallèle à 250 ms, binaire `ls-update` avec progression ; scrape croisé : ≥ 98 % des paires, écart médian de winrate ≤ 0,5 pt.

| # | Tâche | Pts | Dépend de | État |
|---|---|---:|---|---|
| 321 | Mesure de l'API des coéquipiers et de la page sans `lane` (spike `--team`, lancé par @pj35), fixtures | 3 | — | ✅ `build-team` par GET (200, 0,20 s hors navigateur) : 324 retenue, 329 tombe ; poste par défaut relu avec `lane` |
| 322 | Socle : dépendances, constantes, `Source`/`HttpSource` (débit, essais), DDragon | 3 | — | ✅ (`reqwest` 0.13 en `rustls` : licences ISC, MIT-0, CDLA-Permissive-2.0) |
| 323 | Décodage Qwik et règles (postes, un adversaire par ligne, complétude), tests | 5 | 321, 322 | ✅ (fixture : 164 adversaires top pour Malphite, Wukong par la ligne jungle) |
| 324 | Synergies par l'API `build-team`, tests | 3 | 321, 323 | ✅ |
| 325 | Orchestrateur `run`, migration `scrape_runs`, `replace_scraped`, tests de bout en bout | 5 | 323, 324 | ✅ (6 cas de bout en bout ; ids absents de DDragon écartés et journalisés) |
| 326 | Binaire `ls-update` | 2 | 325 | ✅ |
| 327 | Parité : sondes `one_per_opponent`, `select_lanes`, `completeness` | 3 | 323 | ✅ (25, 177 et 4 cas) |
| 328 | Scrape croisé par @pj35, `SCRAPE_PARITY.md`, clôture | 3 | 326, 327 | ✅ close sans scrape croisé : scraper Python hors service, quatre scrapes Rust réels |
| 329 | Conditionnelle (si 321 échoue, remplace 324) : synergies en headless | 5 | 321, 323 | ➖ sans objet (321 réussie) |

### SPEC-64 — Phase 3 : `ls-model`, analysis, winprob, coaching

[Spec](docs/specs/SPEC-64-migration-rust-phase-3.md). Arbitrages validés par @pj35 le 2026-12-11 : code LCU dans `ls-live` (phase 5), entraînement porté (coefficients à 1e-6, Brier à 1e-4), `crawl.db` en fichier Rust séparé importé, table `derived_values`, OneTricks dans `ls-scrape`, identifiant du modèle, modules sans appelant non portés.

| # | Tâche | Pts | Dépend de | État |
|---|---|---:|---|---|
| 330 | Extrait : `crawl_parity.db` et 40 parties personnelles anonymisées, test d'anonymisation ; lancé par @pj35 | 3 | — | ✅ extrait du 2026-12-11 : 40 parties personnelles, 500 parties du crawl (3 147 historiques) |
| 331 | Socle : modules, constantes, `MatchupMatrix`, `derived_values`, `stats.rs` ; sondes `mt_random` | 3 | — | ✅ 22 cas `mt_random` (pool et ensemble de `sample`) |
| 332 | Cœur : agrégation, shrink, scoring, `champion_scores`, calibration ; sondes `shrink`, `champion_scores` | 5 | 331 | ✅ 415 cas (`shrink` 18, `champion_scores` 173, `scoring` 220, `calibration` 4) |
| 333 | Évaluation : maîtrise, `GameEvaluator`, stratégies, exposition, anticipation ; sondes `game_eval`, `mastery`, `strategy` | 5 | 332 | ✅ 515 cas (`game_eval` 200, `mastery` 21, `strategy` 228, `exposure` 66) |
| 334 | Pools et ordre : blindabilité, ordre de pick, pools, trios, bans, recommandations, tier list, équipe, lane restante ; sondes | 5 | 333 | ✅ 223 cas (`blindability` 1, `pick_order` 21, `pool` 80, `bans` 34, `recommend` 87) |
| 335 | `winprob` inférence : état, `WinModel`, forme, impact, draft, live, pending ; sondes `winprob_state`, `winprob_infer`, `form`, `impact` | 5 | 330, 331 | ✅ 135 cas (`winprob_state` 41, `winprob_infer` 12, `form` 64, `impact` 18) ; postes de `metrics` et rapport d'impact avancés ici |
| 336 | Crawl : migrations `migrations_crawl`, `CrawlDb`, dépôt, fonctions pures de `crawl.py`, import à blanc ; `lane_indices` et sa sonde | 5 | 330, 335 | ✅ 69 cas `lane_indices` ; import à blanc de `crawl_parity.db` : 500 parties et 3 147 historiques lus = écrits, bruts zstd ×8,5 |
| 337 | Entraînement : `fit`, `train`, `report`, binaire `ls-train` ; sonde `winprob_fit` | 3 | 335, 336 | ✅ 12 cas `winprob_fit`, coefficients au bit près ; rapport sur `crawl_parity.db` égal au Python (Brier 0,1401), 0,8 s contre 39,8 s |
| 338 | `ls-scrape::onetricks` (page, décodage `__NEXT_DATA__`) ; coaching : métriques, grille, constats ; sondes `coaching_metrics`, `grid`, `coaching_findings` | 5 | 335 | ✅ 63 cas (`coaching_metrics` 50, `grid` 12, `coaching_findings` 1 : 37 parties analysées, 58 constats) |
| 339 | Coaching : progression, objectifs, rapport, résultats, rang ; sondes `progression`, `results` | 3 | 338 | ✅ 19 cas (`progression` 12 dont un scénario d'objectifs et de bilan, `results` 7) ; `libm` (MIT) pour `erf` |
| 340 | Recalculs après scrape dans `ls-update` (`refresh::after_scrape`), couches | 2 | 334, 336 | ✅ sur `parity.db` et `crawl_parity.db` importés : 508 scores, 2 K, 10 picks, 479 parties top ; `crawl.db` absent : indices sautés, aucun fichier créé |
| 341 | Bench, recalcul du coaching sur l'import à blanc (§6, critère 8), clôture : BASELINE.md, ADR-005, statuts, `TODO.md`, index | 3 | 337, 339, 340 | ✅ bench (`BASELINE.md`, phase 3 : draft ×7, entraînement ×39) ; recette de @pj35 le 2026-12-11 : import à blanc (444 parties, crawl 33 770), recalcul du coaching 0 écart de métrique et 1 constat manquant côté Python (`IMPORT_DRY_RUN.md`), `ls-train` et `ls-update` réels |

### SPEC-65 — Phase 4 : `ls-draft`, moteur de draft, recommandations, loadout

[Spec](docs/specs/SPEC-65-migration-rust-phase-4.md). Arbitrages validés par @pj35 le 2026-12-11 : seuil bloquant 200 ms p90 par recommandation, I/O LCU en phase 5, corpus de parité (469 + 219 drafts), console non portée.

| # | Tâche | Pts | Dépend de | État |
|---|---|---:|---|---|
| 342 | État : `DraftState`, phases, `parse_session`, rôles, pool et préférences en lecture ; sonde `draft_parse` | 5 | SPEC-64 | ✅ 50 cas `draft_parse` (sessions `lcu_forms`, régression cellule 0, 40 synthétiques) |
| 343 | Moteur : scoring, `DraftSearch`, `Context`, `recommend` ; sonde `draft_recommend` sur le corpus | 5 | 342 | ✅ 478 drafts de `parity.db`, 4 138 préfixes, top-n complet égal au Python (1e-9) ; `SEARCH_TOP_N` = 8 (Python) |
| 344 | Bans : conseil de ban, cache `pool_bans`, migration, recalcul après scrape ; sonde `draft_bans` | 3 | 343 | ✅ 121 cas `draft_bans` ; `pool_bans` porte aussi meilleure réponse, valeur, matchups (cache Python) ; recalcul vérifié par `after_scrape` sur `parity.db` (82 et 71 menaces) |
| 345 | Fin de draft : analyse finale, vérification des postes, rapprochement des prédictions, avis de calibration ; sonde `final_analysis` | 5 | 343 | ✅ 74 cas `final_analysis` (`analysis` 26, `reality` 24, `outcome` 9, `calibration` 15) ; calcul pur, console et écritures en phase 5 |
| 346 | Conseils et instantané : `snapshot`, place de pick, échange de rôle, duel ; sondes | 3 | 343 | ✅ 356 cas (`pick_advice` 160, `swap_advice` 120, `duel_summary` 46, `snapshot` 30) ; victoire par champion libre et conseil de phase portés |
| 347 | Loadout : sélection de build, décision de cible ; sondes `loadout_build`, `loadout_target` | 5 | 342, SPEC-64 (338) | ✅ 253 cas (`loadout_build` 243, `loadout_target` 10) ; chargement des pages et écriture dans le client en phase 5 |
| 348 | Corpus `crawl_parity.db` dans le dump, bench bloquant, `baseline.py --draft` | 5 | 343 | ✅ 219 drafts crawl (1 200 préfixes, 159 avec réponse du vis-à-vis), 697 drafts au total ; p90 `recommend` 0,28 ms Rust contre 14,1 ms Python (seuil 200 ms) |
| 349 | Clôture : BASELINE.md, ADR-005, statuts, `TODO.md`, index | 2 | 344 à 348 | ✅ BASELINE.md « Phase 4 » (p90 0,28 ms contre 14,1 ms), ADR-005, statut 🟠, écarts en §8 ; recette de @pj35 à faire (critère 6 réel, 20 drafts réelles) |

### SPEC-66 — Phase 5 : `ls-lcu` et `ls-live`, boucle du Live Coach

[Spec](docs/specs/SPEC-66-migration-rust-phase-5.md). Arbitrages validés par @pj35 le 2026-12-11 : crate `ls-live`, enregistreur Python sur ~10 parties réelles, tâches longues en `tokio`, interrogation à 1 s, certificat épinglé.

| # | Tâche | Pts | Dépend de | État |
|---|---|---:|---|---|
| 350 | Enregistreur `record_lcu.py`, anonymisation, ~10 parties par @pj35 | 3 | — | ✅ close : enregistreur livré, parties réelles non enregistrées (Python supprimé) |
| 351 | `ls-lcu` : découverte (Windows, Linux), `LcuClient` épinglé, méthodes, Live Client API, `trait Lcu`, `ReplayLcu` | 5 | — | ✅ 50 tests sur serveurs locaux, certificat auto-signé refusé, racine Riot vérifiée sur le vrai client (port 2999 à vérifier en partie) |
| 352 | `ls-lcu` : WebSocket, reconnexion, tests sur un serveur `tokio-tungstenite` local | 3 | 351 | ✅ flux `events`, reconnexion de 1 à 30 s, racine Riot seule, 10 tests |
| 353 | `ls-live` : crate, couches, ADR-005 amendé ; `Monitor`, cycle de vie, phase, journal des tours, `Event` | 5 | 351, SPEC-65 | ✅ 14 tests et 9 sur les requêtes `ls-db` ; tâches rejouées après un `panic` sans perdre leur état, journal relu par `baseline.py` |
| 354 | Draft dans la boucle : analyse, survol, ban, build OneTricks, rapprochement, vérification des postes | 5 | 353 | ✅ 7 tests de boucle ; sonde `blind_pick` : 92 cas, 0 écart ; survol du ban actif (code mort en Python) |
| 355 | Après-partie : capture, veille, LP, constats, prédictions en attente | 5 | 353 | ✅ 15 tests ; écran de fin relu entre les étapes longues, secrets jamais rangés |
| 356 | Crawl et éclaireur en tâches `tokio`, partie en cours (`ingame.rs`) | 5 | 353 | ✅ 43 tests (collecte 18, éclaireur 14, partie 11) ; travail cédé à la draft remis, jamais compté en échec |
| 357 | Rejeu : sonde `live_replay`, `tests/replay.rs`, cas synthétiques | 5 | 350, 354 à 356 | ✅ 38 décisions identiques au Python sur 2 enregistrements synthétiques, 7 cas limites |
| 358 | Binaire `ls-coach`, vérification réelle par @pj35 sur 3 parties, BASELINE.md (durée des tours), clôture | 1 | 357 | ✅ boucle éprouvée sur 32 parties avec l'application |

### SPEC-67 — Phase 6a : socle Tauri + Leptos, écrans de partie, overlay

[Spec](docs/specs/SPEC-67-migration-rust-phase-6a.md). Arbitrages validés par @pj35 le 2026-12-11 : phase 6 en deux specs, écrans à l'identique, overlay en seconde fenêtre, captures headless aux deux tailles puis recette, draft vue ≤ 1 s p90, Leptos CSR, `Backend` à deux implémentations.

| # | Tâche | Pts | Dépend de | État |
|---|---|---:|---|---|
| 359 | Socle : Tauri v2, Leptos CSR, `trunk`, cible WASM en CI, licences, `ls-domain::view`, `Backend` et `DemoBackend` | 5 | SPEC-66 | ✅ exécutable de 22,6 Mo construit sous Windows, front compilé en WASM dans ses deux sources, 4 tests ; démarrage sans client vérifié par la CI Linux le 2026-12-19 |
| 360 | Fenêtre et navigation : `shell.rs`, routeur, `style.css`, polices, cache DDragon, état client, erreur | 5 | 359 | ✅ 29 tests ; navigation et transition vérifiées dans Chrome headless (page invisible après un clic sur l'écran courant : corrigé) ; gestes de la fenêtre à voir en recette |
| 361 | Pont `ls-live` → front (événements), commandes de base, accueil | 3 | 360 | ✅ rejeu des décisions du Python toujours vert, ordres appliqués au tour suivant ; accueil identique au Python sur 9 cas, vu dans Chrome headless aux deux tailles |
| 362 | Draft (1/2) : vue, actions, grimoire, logique de ban (sonde `client_draft`, 31 cas) | 5 | 361 | ✅ |
| 363 | Draft (2/2) : loadout, runes et `rune_logic`, skins, échanges, plan (sonde `client_loadout`, 298 cas) | 5 | 362 | ✅ |
| 364 | File, partie trouvée, en partie (sonde `client_ingame`, 71 cas) | 5 | 361 | ✅ |
| 365 | Overlay : seconde fenêtre, clics traversants (Windows), absente sous Linux | 3 | 364 | ✅ texte et décisions testés, fond transparent vérifié en capture ; jamais ouvert en vrai : clics et premier plan à voir en recette |
| 366 | `cargo xtask shots` (Rust et Python, deux tailles) et données `demo/` des écrans 6a | 5 | 360 | ✅ 9 scènes du client Python, dump reproductible, 36 captures aux deux tailles ; accueil identique des deux côtés |
| 367 | Mesure de la draft vue, recette de @pj35, BASELINE.md, ADR-005, statuts, `TODO.md`, index | 3 | 362 à 366 | ✅ 36 drafts : affichée à 1,9 s au p90, seuil de 1 s levé par @pj35 ; recette par l'usage |

### SPEC-68 — Phase 6b : écrans hors partie

[Spec](docs/specs/SPEC-68-migration-rust-phase-6b.md). Arbitrages validés par @pj35 le 2026-12-11 : tous les écrans, groupe Client compris, graphiques SVG en Rust, actualisation en tâche, banc d'animations porté.

| # | Tâche | Pts | Dépend de | État |
|---|---|---:|---|---|
| 368 | Données : écran, actualisation en tâche, progression, arrêt, Elo | 5 | SPEC-67 | ✅ |
| 369 | Préparer (1/2) : pool, arbre, suggestions à swiper | 5 | SPEC-67 | ✅ |
| 370 | Préparer (2/2) : méta du poste, stratégies, plans, blindabilité | 3 | 369 | ✅ |
| 371 | Progresser : parties, détail, LP, après-partie, graphiques SVG | 5 | SPEC-67 | ✅ |
| 372 | Progresser : progression, rang, calibration et son application | 3 | 371 | ✅ |
| 373 | Client : profil, historique, collection, lobby, social ; banc d'animations | 5 | SPEC-67 | ✅ |
| 374 | Captures `demo/` et paires de tous les écrans 6b, recette de @pj35, statuts, ADR-005, `TODO.md`, index | 3 | 368 à 373 | ✅ recette par l'usage ; arrêt d'une actualisation non vérifié en réel |

### SPEC-69 — Phase 7 : bascule, exécutable, suppression du Python

[Spec](docs/specs/SPEC-69-migration-rust-phase-7.md). Arbitrages validés par @pj35 le 2026-12-11 : suppression après 2 semaines ou 20 parties en Rust seul, exe portable, version 10.0.0, cas de parité gelés, `data/` laissé intact, scripts d'étude supprimés.

| # | Tâche | Pts | Dépend de | État |
|---|---|---:|---|---|
| 375 | `import-legacy --final` (garde anti double import, crawl), `--check` de l'exécutable | 3 | SPEC-68 | ✅ (`settings.imported_from`, migration 0007 ; crawl vérifié vide avant toute écriture) |
| 376 | `cargo xtask dist`, version 10.0.0, binaires Windows et Linux | 3 | 375 | ✅ (binaire Linux et `--check` des deux en CI, `rust.yml`) |
| 377 | Import définitif, scrape et entraînement Rust par @pj35 ; début de `BASCULE.md` | 1 | 376 | ✅ 2026-12-18 : import écrits = lus (1 alerte, pool `custom`), scrape 843 pages en 93 s, modèle `wp-321ece3f` |
| 378 | Période d'usage (2 semaines ou 20 parties), incidents corrigés au fil de l'eau | 2 | 377 | ✅ 32 parties, incident n° 1 clos par @pj35 le 2026-12-27 |
| 379 | Tag `python-final`, suppression du Python, cas de parité déplacés, CI Python retirée | 5 | 378 | ✅ `parity.db` gardée pour les tests |
| 380 | Docs et règles réécrites, ADR-005 terminé, `TODO.md`, CHANGELOG ; release 10.0.0 par `/release` | 3 | 379 | ✅ |

## Horizon 2 — Modèle : deux expériences, puis gel (≈ 1 semaine)

| # | Chantier | Pts | Sortie | État |
|---|---|---:|---|---|
| 2.1 | **Archive de draft multi-patch** avant la purge de `crawl.db` (champions, postes, issue, patch, composantes du logit à K = 1 : < 1 Ko par partie) | 5 | Puissance cumulée d'un patch à l'autre | ⬜ |
| 2.2 | **Palier Diamant+ contre Master+** : un scrape sur une base à part, un backtest | 3 + 1 scrape | Palier retenu sur l'IC du gain de Brier | ⬜ |
| 2.3 | **Affichage honnête** : une décimale, écart au n° 1, marqueur « équivalents » sous le seuil de bruit, une raison par carte (le reste au survol) | 2 | Cartes lisibles en 5 secondes | ⬜ |
| 2.4 | **Élagage des stratégies** : ne garder que celles dont l'effet sur le n° 1 est mesurable | 2 | Rangée de stratégies réduite ou retirée de l'écran de draft | ⬜ |

## Horizon 3 — Dette et surface (au fil de l'eau)

| # | Chantier | Pts | État |
|---|---|---:|---|
| 3.1 | Découper `client/app.py` (1 157 lignes, 65 routes) en routeurs par groupe d'écrans ; ramener les dix autres fichiers sous 500 lignes | 8 | ❌ sans objet depuis la bascule |
| 3.2 | Trancher la console : retirer les menus 4, 5, 6, `ChampionScorer`, `TeamAnalyzer`, `champion_scores`, ou les porter dans le client ; libellé « 7. Client (en construction) » du menu | 5 | ❌ sans objet depuis la bascule : la console n'est pas portée |
| 3.3 | Supprimer `cloudflare_detector.py`, `parallel_parser_legacy.py`, `scripts/auto_update_db.py`, `setup_auto_update.ps1`, `test_auto_update.py`, après vérification des appelants ; trier les 17 scripts d'études closes | 3 | ✅ supprimés avec le Python |
| 3.4 | Trancher le groupe « Client » de la navigation (Profil, Historique, Collection, Lobby, Social) et regrouper : Jouer · Progresser · Préparer · Système (audit §5.4) | 3 | ⬜ |
| 3.5 | Scrape : expliquer 109 → 163 min, livrer les 4 workers mesurés (×3,9) ; renommer `CURRENT_PATCH = "14"` (fenêtre de 14 jours, pas un patch) | 3 | ✅ 94 à 101 s en Rust |
| 3.6 | Docs : index des specs en une ligne par spec, `ROADMAP_2026.md` archivé, durée de scrape corrigée dans `CLAUDE.md`, seuil de couverture relevé à 80 %, `CHANGELOG.md` scindé par version majeure, `data/winprob_model.backup-*.json` ignoré par git | 3 | ⬜ |
| 3.7 | **Thème « Cercle d'invocation »** ([SPEC-70](docs/specs/SPEC-70-theme-cercle-d-invocation.md)) : second thème, par défaut à la clôture, draft en grand cercle. Fait maintenant, avant 1.1 (@pj35, 2026-12-27) | 26 | 🟡 livré le 2026-12-28, recette en attente |

Mineurs relevés par l'audit, à glisser dans un chantier voisin : police à 13 px minimum pour tout
texte porteur d'un chiffre (64 déclarations ≤ 12 px), focus clavier visible, captures du README
du 16 octobre, cinq `execute(f"...")` sur identifiants en liste blanche.

### SPEC-70 — Thème « Cercle d'invocation » (chantier 3.7)

Rédigée le 2026-12-27 ; arbitrages validés par @pj35 le 2026-12-27.

| # | Tâche | Pts | Dépend de | État |
|---|---|---:|---|---|
| 381 | Jetons : couleurs de `style.css` et de `runes.rs` nommées, camp et valeur séparés, test `theme.rs` ; captures « avant » d'abord | 5 | — | ✅ |
| 382 | Sélecteur : `theme.js`, `ThemeMode`, choix au pied de la navigation, `localStorage`, tests | 2 | — | ✅ |
| 383 | Couleurs des graphiques (`themed`) et palette de `motion.js` lue dans `--fx-*`, tests | 3 | 381, 382 | ✅ |
| 384 | Palette Cercle : bloc de jetons, règles propres au thème, tests de complétude et de contraste | 3 | 381, 382 | ✅ |
| 385 | `cargo xtask shots` : `--theme`, clic, contrôle des chevauchements ; variantes de scènes, tests | 5 | 382 | ✅ |
| 386 | Draft en grand cercle : `slot_logic.rs`, `data-slot`, `--p`, CSS, tests | 5 | 384, 385 | ✅ |
| 387 | Animations vérifiées, Cercle par défaut, CHANGELOG, statuts ; recette à @pj35 | 3 | 383, 386 | ✅ |

---

## Ce que cette roadmap refuse

- Tout nouveau terme du moteur de draft avant 2.1 : il ne serait pas mesurable.
- Toute nouvelle spec d'interface hors roadmap.
- Les décisions déjà tranchées (voir plus bas).

## Reliquats des lots précédents

| Reliquat | Origine | Statut |
|---|---|---|
| Recalcul de l'impact sur la base réelle (rattrapage joué sur copie seulement) | SPEC-22 tâche 60 | ⬜ @pj35 |
| Réentraînement de la win chance branché au Live Coach (processus détaché, `.exe` figé à trancher) | SPEC-20 phase 2 | ⬜ à revalider |
| Draft lente : 11 drafts sur 212 vues après plus de 6 s (max 21,8 s), étape `draft` > 6 s à 38 reprises (max 28,7 s le 2026-11-07) | SPEC-28, `docs/RECETTE_2026_11.md` §2 | ✅ en Rust : draft vue en 0,1 s au plus sur 36 drafts |
| Backtest du modèle de draft à écrire en Rust (l'outil Python est au tag `python-final`) : préalable à 2.1, 2.2 et à tout changement du modèle (SPEC-43) | Bascule, 2026-12-27 | ⬜ |
| Alertes de draft : une seule à la fois, la suivante efface la précédente | Relecture du repli LoLalytics, 2026-12-19 | ⬜ mineur |
| Échec LoLalytics relu par l'aperçu, « 3 pages » et la boucle : site muet, les délais de 5 s s'additionnent | Relecture du repli LoLalytics, 2026-12-19 | ⬜ mineur |
| Aperçu de build avant l'écriture : poste attribué par le client, alors que la boucle prend le poste inféré | Relecture du repli LoLalytics, 2026-12-19 | ⬜ mineur |

## Gelé ou reporté

| Sujet | Rouvrir quand |
|---|---|
| Débit de la collecte, SPEC-23 tâches 63 à 67 (pool de threads, débit en partie, bench, spike, docs) | Après 2.1, si l'archive multi-patch manque encore de puissance |
| Synergies personnelles, forme, maîtrise par matchup | Après 2.1 (mémoire du projet : mesurées sans puissance) |
| Modèle de win chance plus riche (arbre boosté, réseau) | La logistique laisse une marge mesurée (SPEC-20 §13) |
| Moteur d'optimisation des builds, phase A (WPA Coachless) | Coachless donne son autorisation écrite (SPEC-16 §2) |
| Conseil de swap d'ordre | Une recherche qui chaîne la racine (SPEC-24 §4.6) |
| Intégration de sites de draft externes (DraftLol) | Spike du WebSocket DraftLol (`docs/archive/DRAFT_SITES_INTEGRATION_RESEARCH.md`) |

## Hors périmètre (tranché)

- ❌ Backend distant (Neon, API FastAPI, SaaS multi-utilisateurs), scraping en datacenter / GitHub Actions
- ❌ Migration Playwright : Cloudflare n'oppose plus de challenge
- ❌ i18n, multi-plateforme
- ⏸️ Automatisation nocturne : mise à jour manuelle assumée
- ❌ Draft au seul matchup 2v2 : mesuré le 2026-10-20, le poids 2/1 reste
- ❌ Axe « Moneyball » du début de partie : mesuré le 2026-10-20 (SPEC-35 §8), rien d'adopté
- ✅ A priori de draft dans la win chance en partie : adopté le 2026-11-01 (`wp-d819a71d`)

---

## Suivi (audit §10)

| Métrique | Aujourd'hui | Cible H0 | Cible H1 |
|---|---|---|---|
| Specs en attente de recette | 0 | 0 | 0 |
| Parties rattachées à un compte | 0 % | 100 % | 100 % |
| Drafts avec adhérence journalisée | 0 | toutes | ≥ 100 |
| Winrate des parties 4+ d'une session | 43 % (91) | mesuré en continu | remesuré à 100 parties |
| Winrate des parties de 32 min et plus | 41 % (63) | mesuré en continu | remesuré à 60 parties |
| Champions joués sur 100 parties | ~20 | mesuré | décision de pool prise |
| Fichiers de plus de 500 lignes | 11 | — | ≤ 3 |
| Durée du scrape | 101 s (163 min en Python) | — | ≤ 60 min |

La métrique qui juge l'ensemble : le LP du compte principal à 200 parties du début de l'horizon 1.
