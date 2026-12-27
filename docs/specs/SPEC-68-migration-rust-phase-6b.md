# SPEC-68 — Migration Rust, phase 6b : écrans hors partie du Client LeagueStats

**Statut** : ✅ Close le 2026-12-27 : code livré le 2026-12-18 (368 à 374), recette de @pj35 par l'usage, trois actualisations réelles ; arrêt d'une actualisation non vérifié en réel ([BASCULE.md](../migration/BASCULE.md)). Rédigée le 2026-12-11, arbitrages validés par @pj35 le 2026-12-11 (§2).

**Origine** : @pj35, 2026-12-11 — « Migration Rust Phases 3 à 7, dans des specs séparées » ; seconde moitié
de la phase 6 de l'[ADR-005](../adr/ADR-005-migration-rust.md), après [SPEC-67](SPEC-67-migration-rust-phase-6a.md).

**Effort** : ~6 jours, 7 tâches (§5, 29 pts).

---

## 1. Constat

Mesuré le 2026-12-11 sur `7612efb`.

- **Écrans restants** (routes de `src/client/app.py`) :
  - Données : `/donnees`, `/donnees/actualiser`, `/donnees/elo`, `/donnees/etat` (`donnees.py` 326,
    `UpdateJob` qui lance `run_pipeline`) ;
  - Préparer : `/pool`, `/pool/arbre`, `/pool/suggestions`, `/pool/{action}` (`pools.py`, `pool_tree.py`,
    `pool_swipe.py` 450, `pool_swipe.js`), `/meta/*` (6 routes, `meta_poste.py`), `/strategies/*`
    (`strategies.py`), `plans.html` (`game_plans.py` 373), `/blindabilite` ;
  - Progresser : `/parties`, `/parties/{game_id}`, `/parties/{game_id}/lp`, `/postgame` (`review.py` 565,
    `charts.py` 384), `/progression`, `/rang` (`classement.py`), `/calibration`, `/calibration/appliquer` ;
  - Client : `/profil`, `/historique`, `/historique/{game_id}` (`historique.py`), `/collection`,
    `/lobby/*` (5 routes, `lobby.py` 271, `lobby.js`), `/social` ;
  - Système : `/prefs/motion`, `/_motion` (`motion_bench.html`, `motion.js`, `motion_bench.js`,
    `transition.js`).
- **Graphiques** : `charts.py` dessine en SVG côté serveur (384 lignes), sans bibliothèque JS.
- **Scrape** : `ls-scrape::run` émet `ScrapeEvent` et lit un drapeau d'arrêt (SPEC-63 §4.5), prévus pour
  l'écran Données.

## 2. Objectif et arbitrages

Porter tous les écrans restants à l'identique, pour que l'application Rust couvre l'usage complet du
client Python.

| Sujet | Décision |
|---|---|
| Écrans | **Validé (@pj35, 2026-12-11)** : tous, groupe « Client » compris (Profil, Historique, Collection, Lobby, Social), à l'identique |
| Recette | **Validé (@pj35, 2026-12-11)** : captures headless aux deux tailles (`cargo xtask shots`, SPEC-67), puis recette manuelle |
| Graphiques | **Validé (@pj35, 2026-12-11)** : SVG produit en Rust par une fonction pure par graphique (`ls-ui::charts`), port direct de `charts.py`, testé par instantané `insta` |
| Actualisation des données | **Validé (@pj35, 2026-12-11)** : `ls-scrape::run` puis `ls_model::refresh::after_scrape` dans une tâche `tokio` de `ls-app`, progression par événement, bouton Arrêter qui pose le drapeau ; un seul run à la fois |
| Banc d'animations (`/_motion`) | **Validé (@pj35, 2026-12-11)** : porté (outil de réglage des transitions, SPEC-21) |

## 3. Approches considérées

| Approche | Pour | Contre |
|---|---|---|
| **A. Un écran Leptos par gabarit, commandes Tauri dédiées** (retenue, même modèle qu'en 6a) | Uniforme, testable en `demo` | Volume |
| B. Fusionner les écrans proches (Parties et Historique) | Moins de code | Change l'interface pendant le gel |

Graphiques : SVG en Rust (retenu) plutôt qu'une bibliothèque JS (`charts.py` n'en utilise pas ; une
dépendance JS romprait le « tout Rust » de l'ADR).

## 4. Détail

| Python | Rust (`ls-ui/src/screens/`) | Commandes `ls-app` |
|---|---|---|
| `donnees.py`, `donnees.html` | `data.rs` | `data_status`, `data_refresh`, `data_stop`, `data_elo` ; événement `scrape` |
| `pools.py`, `pool_tree.py`, `pool_swipe.py`, `pool.html`, `pool_swipe.js` | `pool/` | lecture et écriture des pools (`ls-db`), arbre et suggestions (`ls-model::pool`) |
| `meta_poste.py`, `meta_poste.html` | `meta.rs` | 6 commandes, `ls-model::pool::generator` |
| `strategies.py`, `strategies.html` | `strategies.rs` | liste, active, ajout, suppression |
| `game_plans.py`, `plans.html` | `plans.rs` | plans par champion et matchup |
| `/blindabilite` | `blindability.rs` | `ls-model::blindability` |
| `review.py`, `charts.py`, `parties.html`, `partie.html` | `games/`, `charts.rs` | parties, détail, LP, après-partie |
| `progression.html`, `classement.py`, `rang.html`, `calibration.html` | `progress.rs`, `rank.rs`, `calibration.rs` | `ls-model::coaching`, `ls-model::calibration` |
| `profil.py`, `historique.py`, `collection.py`, `lobby.py`, `social.py` | `client/` | proxy LCU (`ls-lcu`) : lectures, création et sortie de lobby, postes |
| `motion_bench.html`, `motion.js`, `transition.js` | `motion.rs` | préférence `prefs_motion` |

Données `demo/` pour chaque écran et état (vide, normal, erreur). Tests : instantanés `insta` des SVG,
`cargo test -p ls-ui` sur la logique portée de `pool_swipe.js` et `lobby.js`.

## 5. Tâches

| # | Tâche | Pts | Dépend de |
|---|---|---|---|
| 368 | Données : écran, actualisation en tâche, progression, arrêt, Elo | 5 | SPEC-67 |
| 369 | Préparer (1/2) : pool, arbre, suggestions à swiper | 5 | SPEC-67 |
| 370 | Préparer (2/2) : méta du poste, stratégies, plans, blindabilité | 3 | 369 |
| 371 | Progresser : parties, détail, LP, après-partie, graphiques SVG | 5 | SPEC-67 |
| 372 | Progresser : progression, rang, calibration et son application | 3 | 371 |
| 373 | Client : profil, historique, collection, lobby, social ; banc d'animations | 5 | SPEC-67 |
| 374 | Captures `demo/` et paires de tous les écrans 6b, recette de @pj35, statuts, ADR-005, `TODO.md`, index | 3 | 368 à 373 |

## 6. Critères d'acceptation

1. Dans `rust/` : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
   `cargo clippy -p ls-ui --target wasm32-unknown-unknown -- -D warnings` et `cargo test --workspace`
   passent sous Windows et Linux.
2. Chaque route GET de `src/client/app.py` a son écran ou son état dans `ls-ui` : la table de
   correspondance de `docs/migration/RECETTE_6B.md` liste les 69 routes (66 annoncées : `game_plans.py`
   en déclare 3 de plus par son propre routeur), aucune sans destination.
3. `cargo xtask shots --all` produit les paires de tous les écrans aux deux tailles.
4. Sous Linux, l'exécutable sert tous les écrans hors partie ; les écrans du groupe Client affichent
   « client absent ».
5. « Actualiser » sur l'écran Données remplit la base Rust (statut `ok` dans `scrape_runs`, recalculs faits)
   ; « Arrêter » laisse le référentiel intact.
6. Recette de @pj35 consignée dans `docs/migration/RECETTE_6B.md`.
7. `git diff master -- src tests/conftest.py` vide ; `python -m pytest tests/ -v` reste vert.
8. ADR-005, statut de cette spec, `docs/specs/README.md`, `TODO.md` à jour. Pas d'entrée `CHANGELOG.md`.

**Vérification de bout en bout** : une semaine d'usage de l'application Rust seule par @pj35 sans
retour au client Python pour un écran manquant ; tout recours est consigné dans RECETTE_6B.md.

## 7. Hors périmètre

- ❌ Tri du groupe « Client » et nouvelle navigation (TODO 3.4) : après la bascule.
- ❌ Paquet, import définitif, suppression du Python : phase 7.

## 8. Écarts d'implémentation

Décidés au plan validé par @pj35, ou constatés à la vérification (2026-12-18) :

- **Graphiques** : `bar_chart`, `reliability_chart` et `diverging` vivent dans `ls-app::views::charts`, à côté
  de `sparkline` et `line_chart` de la 6a, et non dans `ls-ui::charts`. Pas d'instantané `insta` : les sondes
  `client_games` et `client_progress` comparent le SVG au Python au caractère près, preuve plus forte.
- **Données `demo/`** : un état normal par écran (plus Données en cours et le choix de file du lobby). Les états
  vide, erreur et « client fermé » sont couverts par les tests de `ls-app` et les cas des sondes, pas par une
  scène ni une capture ; ils sont dans la grille de recette.
- **Version du modèle** des parties en SHA-256 côté Rust (SHA-1 en Python) : voir les écarts assumés de
  [RECETTE_6B.md](../migration/RECETTE_6B.md).
