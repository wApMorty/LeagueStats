# TODO — LeagueStats Coach

**Mis à jour** : 2026-11-10, d'après la roadmap de [`docs/AUDIT_2026_11.md`](docs/AUDIT_2026_11.md) §9.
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

Réécriture complète en parallèle de la version Python, gelée pendant toute la migration : aucune
fonctionnalité nouvelle, horizons 2 et 3 compris. Une spec par phase.

| Phase | Contenu | Spec | État |
|---|---|---|---|
| 0 | Socle, banc de parité, spike scraping, mesures de référence | SPEC-61 | 🟠 CI à confirmer au push |
| 1 | `ls-db` : schéma, migrations `sqlx`, dépôts, importeur des données personnelles | SPEC-62 | 🟠 CI (`sqlx prepare --check`) à confirmer au push |
| 2 | `ls-scrape` : scrape Lolalytics par GET vers la base Rust | SPEC-63 | 🟠 implémentée, scrape croisé à faire |
| 3 | `ls-model` : analysis, winprob, coaching | — | ⬜ |
| 4 | `ls-draft` : moteur de draft, recommandations, loadout | — | ⬜ |
| 5 | `ls-lcu` : client LCU, boucle du Live Coach | — | ⬜ |
| 6 | `ls-ui` + `ls-app` : Client LeagueStats en Leptos et Tauri | — | ⬜ |
| 7 | Bascule : import des données, exécutable, suppression du Python | — | ⬜ |

### SPEC-61 — Phase 0 : socle, banc de parité, spike scraping, mesures de référence

[Spec](docs/specs/SPEC-61-migration-rust-phase-0.md). Arbitrages validés par @pj35 le 2026-12-07 ;
code Rust portable Windows et Linux.

| # | Tâche | Pts | Dépend de | État |
|---|---|---:|---|---|
| 305 | Workspace `rust/` : 9 crates, toolchain, lints, `deny.toml`, `xtask layers` | 3 | — | ✅ |
| 306 | CI `rust.yml` (lint ubuntu, test en matrice windows + ubuntu) | 2 | 305 | ✅ (vert à confirmer au push) |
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
| 328 | Scrape croisé par @pj35, `SCRAPE_PARITY.md`, clôture | 3 | 326, 327 | ⬜ |
| 329 | Conditionnelle (si 321 échoue, remplace 324) : synergies en headless | 5 | 321, 323 | ➖ sans objet (321 réussie) |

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
| 3.1 | Découper `client/app.py` (1 157 lignes, 65 routes) en routeurs par groupe d'écrans ; ramener les dix autres fichiers sous 500 lignes | 8 | ⬜ |
| 3.2 | Trancher la console : retirer les menus 4, 5, 6, `ChampionScorer`, `TeamAnalyzer`, `champion_scores`, ou les porter dans le client ; libellé « 7. Client (en construction) » du menu | 5 | ⬜ |
| 3.3 | Supprimer `cloudflare_detector.py`, `parallel_parser_legacy.py`, `scripts/auto_update_db.py`, `setup_auto_update.ps1`, `test_auto_update.py`, après vérification des appelants ; trier les 17 scripts d'études closes | 3 | ⬜ |
| 3.4 | Trancher le groupe « Client » de la navigation (Profil, Historique, Collection, Lobby, Social) et regrouper : Jouer · Progresser · Préparer · Système (audit §5.4) | 3 | ⬜ |
| 3.5 | Scrape : expliquer 109 → 163 min, livrer les 4 workers mesurés (×3,9) ; renommer `CURRENT_PATCH = "14"` (fenêtre de 14 jours, pas un patch) | 3 | ⬜ |
| 3.6 | Docs : index des specs en une ligne par spec, `ROADMAP_2026.md` archivé, durée de scrape corrigée dans `CLAUDE.md`, seuil de couverture relevé à 80 %, `CHANGELOG.md` scindé par version majeure, `data/winprob_model.backup-*.json` ignoré par git | 3 | ⬜ |

Mineurs relevés par l'audit, à glisser dans un chantier voisin : police à 13 px minimum pour tout
texte porteur d'un chiffre (64 déclarations ≤ 12 px), focus clavier visible, captures du README
du 16 octobre, cinq `execute(f"...")` sur identifiants en liste blanche.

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
| Draft lente : 11 drafts sur 212 vues après plus de 6 s (max 21,8 s), étape `draft` > 6 s à 38 reprises (max 28,7 s le 2026-11-07) | SPEC-28, `docs/RECETTE_2026_11.md` §2 | ⏸️ reporté par @pj35 le 2026-11-10 |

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
| Durée du scrape | 163 min | — | ≤ 60 min |

La métrique qui juge l'ensemble : le LP du compte principal à 200 parties du début de l'horizon 1.
