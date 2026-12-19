# SPEC-61 — Migration Rust, phase 0 : socle, banc de parité, spike scraping, mesures de référence

**Statut** : ✅ Terminée le 2026-12-19 : implémentée le 2026-12-09 (tâches 305 à 312), `rust.yml` vert sous
Windows et Linux le 2026-12-19 (critère 4). Chronos manuels de §4.7 non pris, clôture sans eux décidée par @pj35 le
2026-12-09. Rédigée le 2026-12-07, arbitrages validés par @pj35 le 2026-12-07 (§2).

**Origine** : @pj35, 2026-12-07 — phase 0 de l'[ADR-005](../adr/ADR-005-migration-rust.md) : « mesures de
référence, spike scraping, squelette du workspace, CI, banc de parité, règles Rust ».

**Effort** : ~3,5 jours, 8 tâches (§5, 24 pts).

---

## 1. Constat

Mesuré le 2026-12-07 sur `e9496bf`.

- **Aucun code Rust** dans le dépôt. Toolchain disponible : `rustc 1.97.0`, `cargo 1.97.0`.
- **CI** : un seul workflow, `.github/workflows/ci.yml` (jobs `quality`, `tests`, `performance`, `build`,
  `ci-status`). Le job `quality` est rouge sur `master` (`1c162a9`, puis la PR #47) : mypy, 462 erreurs dans
  115 fichiers ; bandit, 1 alerte High et 10 Medium.
- **Chronométrage existant** : `src/draft/tick_timer.py` écrit `logs/draft_monitor_ticks.log` (rotation
  1 Mo × 3, `config_constants.py:461-465`). Deux formes de ligne :
  `tour {total} s phase={phase} | {étape} {durée} …` pour les tours au-delà de `TICK_SLOW_S` = 3 s (étapes
  ≥ 0,5 s seulement), et `draft vue {s} s après l'entrée en champ select` à chaque draft. Rien ne sépare le
  calcul de la requête au client dans l'étape `draft` (`docs/RECETTE_2026_11.md` §2).
- **Pipeline** : `scripts/update_all.py` n'écrit aucune durée. Les « ~45 min » de `CLAUDE.md` ne sont pas
  mesurés.
- **Scraping des matchups** : `src/parser.py:177-300`. Le carrousel est virtualisé (~19 cases rendues à la
  fois) et chargé au défilement : `window.scrollTo` puis `scrollLeft` sur le parent de la piste.
- **Réseau** : depuis l'environnement cloud de Claude, `lolalytics.com` est refusé par le proxy (HTTP 000,
  2026-12-07). Le spike doit tourner sur le PC de @pj35.
- **Dépôt public** (`gh api repos/wApMorty/LeagueStats` → `private: false`). Colonnes personnelles en base :
  `predictions.puuid`, `game_records.puuid`, `rank_snapshots.puuid`
  (`alembic/versions/f3a8c2d61e57_account_and_adherence.py`, `b52d1e7c9a40_rank_snapshots_puuid.py`).
- **Base de test** : `tests/conftest.py` isole déjà la base, les journaux et les données utilisateur.
  `data/` et `logs/` n'existent pas dans un clone.

## 2. Objectif et arbitrages

Poser tout ce dont les phases 1 à 7 ont besoin pour avancer sans retour en arrière : un workspace Cargo qui
compile et se vérifie en CI, un banc qui compare Python et Rust sur des données réelles, le verdict sur le
scraping sans navigateur, et une référence chiffrée de la fluidité actuelle.

| Sujet | Décision |
|---|---|
| Mesures de référence | **Validé (@pj35, 2026-12-07)** : journaux existants seuls (`draft_monitor_ticks.log`) et chronos manuels du démarrage et du pipeline. Aucun code Python ajouté pour mesurer |
| Données du banc de parité | **Validé (@pj35, 2026-12-07)** : extrait réel anonymisé de `data/db.db`, commité. Liste blanche de tables et de colonnes, aucun `puuid` |
| Lieu du spike scraping | **Validé (@pj35, 2026-12-07)** : binaire Rust écrit par Claude, lancé par @pj35 sur son PC, rapport collé dans la session |
| CI | **Validé (@pj35, 2026-12-07)** : workflow `rust.yml` séparé ; la dette mypy/bandit de `ci.yml` reste jusqu'à la phase 7 |
| Taille de l'extrait | **Validé (@pj35, 2026-12-07)** : la patch courante entière si `parity.db` fait 20 Mo ou moins ; au-delà, uniquement les champions des pools et tous leurs matchups et synergies |
| Plateformes | **Validé (@pj35, 2026-12-07)** : tout le code Rust compile et passe ses tests sous Windows **et** Linux. `cargo test` en matrice `windows-latest` + `ubuntu-latest` ; `fmt`, `clippy` et `deny` sur `ubuntu-latest` |
| Sonde témoin du banc | **Validé (@pj35, 2026-12-07)** : `src/champion_name_normalization.py` (144 lignes, 3 fonctions pures) porté dans `ls-domain`, pour éprouver la chaîne de bout en bout avant la phase 1 |

## 3. Approches considérées

**Banc de parité.**

| Approche | Pour | Contre |
|---|---|---|
| **A. Cas JSON figés produits par Python** (retenue) | La CI Rust ne dépend pas de Python ; les cas sont relus en diff ; Python est gelé, donc les cas aussi | Régénérer les cas si l'extrait change |
| B. Rust appelle Python en sous-processus pendant les tests | Toujours à jour | La CI Rust doit installer Python et ses dépendances ; tests lents et couplés |
| C. Comparaison via PyO3 | Appel direct | Écartée par l'ADR-005 (option A) |

**Spike scraping.** `chromiumoxide` pilote Chrome en headless par CDP. Le spike écoute le domaine `Network`
pendant le défilement du carrousel, comme `src/parser.py`. Si une réponse JSON contient les matchups,
la phase 2 les récupère par `reqwest` sans navigateur. Sinon, elle lit le DOM en headless. Alternative
écartée : capturer à la main dans les outils de développement de Chrome. Pas reproductible, et pas de
mesure du temps par page.

**Règle de dépendance entre crates.** Une tâche `cargo xtask layers` qui lit `cargo metadata` (le motif
xtask est l'idiome Rust pour l'outillage du dépôt). Écartés : un script Python, ou `cargo deny`, qui ne
contrôle pas les dépendances internes.

## 4. Détail

### 4.1 Workspace (`rust/`)

```
rust/
  Cargo.toml            workspace, resolver 3, edition 2024, [workspace.lints], [workspace.dependencies]
  rust-toolchain.toml   channel = "1.97.0", components rustfmt et clippy
  rustfmt.toml          max_width = 100 (aligné sur Black)
  deny.toml             licences permissives, advisories, doublons en warning
  crates/
    ls-domain/  ls-db/  ls-scrape/  ls-model/  ls-draft/  ls-lcu/  ls-ui/  ls-app/
    ls-parity/          dev-dependency seulement, publish = false
  tools/
    spike-lolalytics/   binaire, publish = false
  xtask/                binaire, publish = false
```

- Chaque crate de produit : `src/lib.rs` avec une doc de module qui dit son rôle (repris de l'ADR) et rien
  d'autre. `ls-ui` et `ls-app` restent des bibliothèques vides : Leptos et Tauri arrivent en phase 6.
- `[workspace.lints]` : `unsafe_code = "forbid"`, `missing_docs = "warn"`, `clippy::pedantic = "warn"`,
  `clippy::unwrap_used = "deny"` (autorisé dans les tests par `#[cfg(test)]` et `allow`).
- **Couches autorisées** (lues par `xtask layers`) : `ls-domain` ← tout ; `ls-db` → domain ; `ls-scrape` →
  domain, db ; `ls-model` → domain, db ; `ls-draft` → domain, db, model ; `ls-lcu` → domain ; `ls-ui` →
  domain ; `ls-app` → tout. Toute autre arête interne fait échouer `cargo xtask layers` avec le nom des
  deux crates.

### 4.2 CI (`.github/workflows/rust.yml`)

Déclenché sur `push` et `pull_request` avec `paths: ["rust/**", "tests/fixtures/parity/**",
".github/workflows/rust.yml"]`. Jobs : `lint` (ubuntu : `cargo fmt --check`, `cargo clippy --workspace
--all-targets -- -D warnings`, `cargo deny check`, `cargo xtask layers`) et `test` (matrice `windows-latest`, `ubuntu-latest` : `cargo test --workspace`, `fail-fast: false`). Cache `Swatinem/rust-cache`. `ci.yml` n'est pas modifié.

### 4.3 Règles Rust

- `.claude/rules/rust.md` (frontmatter `paths: ["rust/**"]`) :
  - réglages dans `ls-domain::config`, jamais en dur ;
  - erreurs : `thiserror` dans les bibliothèques, `anyhow` dans les binaires ;
  - pas d'`unwrap`/`expect` hors tests ;
  - logs par `tracing`, sorties console sans emoji avec les mêmes préfixes `[OK]`/`[ALERTE]`… ;
  - SQL par les macros `sqlx::query!` seulement (phase 1) ;
  - tests hermétiques (`tempfile`, jamais `data/` ni `logs/`) ;
  - régression : `tests/regression.rs` du crate, rouge avant le correctif, vert après ;
  - boucle du Live Coach best-effort (aucune erreur ne remonte) ;
  - portabilité Windows et Linux : chemins par `std::path` et le crate `directories`, jamais de séparateur
    en dur ; tout `#[cfg(windows)]` a son pendant `#[cfg(unix)]` et un test qui tourne sur les deux.
- `CLAUDE.md` : section « Rust » avec les commandes (`cargo test --workspace`, `cargo clippy …`,
  `cargo xtask layers`) et un renvoi à la règle. Les règles Python restent jusqu'à la phase 7.
- `.claude/hooks/rustfmt_fmt.py` : sur le modèle de `black_fmt.py`, lance `rustfmt --edition 2024` sur un
  `.rs` édité ; branché dans `.claude/settings.json` à côté du hook Black.

### 4.4 Extrait de parité (`scripts/parity/extract_fixture.py`)

- Ouvre `data/db.db` en lecture seule (`file:…?mode=ro`, `uri=True`) et écrit `tests/fixtures/parity/parity.db`
  et `tests/fixtures/parity/manifest.json` (patch, date, nombre de lignes par table, sha256 de `parity.db`).
- **Liste blanche** dans le script : `champions`, `champion_lanes`, `matchups`, `synergies`,
  `champion_scores`, `db_meta` ; `predictions` réduite à `ally_champions`, `ally_lanes`, `enemy_champions`,
  `strategy`, `model_version`, `predicted_probability`, `outcome`, `recommended_champion_id`,
  `picked_champion_id`, sans `id`, `puuid`, `game_id`, `created_utc` ni `adherence_gap_pts`. Les pools
  (`champion_pools.json`, listes de champions seules) sont copiés en `tests/fixtures/parity/pools.json`.
- Une table ou une colonne absente de la liste blanche n'est jamais copiée. Le script échoue si une colonne
  attendue manque.
- Lancé par @pj35 sur son PC. Claude relit `manifest.json` et le diff avant de commiter.
- Test `tests/test_parity_extract.py` : sur une base du `conftest` enrichie d'un `puuid`, l'extrait ne
  contient que la liste blanche, aucune valeur de `puuid`, et la base source est intacte (sha256 avant et
  après).

### 4.5 Cas de parité et comparateur

- Format d'un cas : `tests/fixtures/parity/cases/<sonde>/<nn>.json` =
  `{"probe": str, "input": any, "output": any, "tolerance": {"float_abs": 1e-9}}`.
- `scripts/parity/dump.py` : registre `PROBES: dict[str, Callable[[sqlite3.Connection], Iterable[tuple[input,
  output]]]]`, une entrée par sonde. Il réécrit le dossier de la sonde de façon déterministe (tri, `json.dumps`
  avec `sort_keys` et `indent=1`).
- Crate `ls-parity` : `fn cases(probe: &str) -> Vec<Case>` et `fn assert_parity(expected: &Value, actual:
  &Value, tol: &Tolerance)`. Entiers, chaînes et ordre des tableaux comparés strictement, flottants à
  `float_abs` près. En cas d'écart, le message donne le chemin JSON (`$.output[3].score`).
- Sonde témoin `champion_names` : chaque nom de `parity.db.champions`, plus les cas limites des tests
  existants, passé dans les 3 fonctions de `src/champion_name_normalization.py`. Port dans
  `ls-domain::champion_name` ; test `rust/crates/ls-domain/tests/parity.rs`.

### 4.6 Spike scraping (`rust/tools/spike-lolalytics`)

- `spike-lolalytics --champion malphite --lane top [--headful]` : ouvre la page du champion (URL construite
  par `ls-domain::champion_name`), active `Network`, reproduit le défilement de `src/parser.py:170-300`
  (pas et délais repris de `scraping_config` et notés en constantes du binaire), journalise chaque réponse
  XHR/fetch (URL, statut, type, taille, présence de noms de champions adverses).
- Rapport `spike_lolalytics_<champion>.md` : réponses candidates avec un extrait, matchups lus dans le DOM,
  temps total de la page. Dernière section : comparaison avec les mêmes matchups lus par le Python sur la
  même patch (`--compare parity.db`).
- Verdict consigné dans `docs/migration/SPIKE_LOLALYTICS.md` : API directe (URL, paramètres, forme du
  JSON) ou headless obligatoire, avec la preuve.

### 4.7 Mesures de référence (`scripts/parity/baseline.py`)

- Lit `logs/draft_monitor_ticks.log*` et produit : nombre de drafts ; médiane, p90 et max de « draft vue » ;
  nombre de tours lents par phase ; pour chaque étape, nombre d'apparitions, médiane et max.
- @pj35 ajoute à la main : démarrage du Client LeagueStats (lancement jusqu'à l'accueil affiché, 3 mesures)
  et durée de `scripts/update_all.py` (1 mesure, chronomètre).
- Le tout va dans `docs/migration/BASELINE.md`, avec la date et le commit mesurés.
- Aucune constante ajoutée dans `src/config_constants.py` : le Python est gelé.

## 5. Tâches

| # | Tâche | Pts | Dépend de |
|---|---|---|---|
| 305 | Workspace `rust/` : 9 crates, `rust-toolchain.toml`, `rustfmt.toml`, lints, `deny.toml` ; `xtask layers` et son test (arête interdite → échec) | 3 | — |
| 306 | CI `.github/workflows/rust.yml` (lint ubuntu, test en matrice windows + ubuntu) | 2 | 305 |
| 307 | Règles : `.claude/rules/rust.md`, section Rust de `CLAUDE.md`, hook `rustfmt_fmt.py` | 2 | 305 |
| 308 | `scripts/parity/extract_fixture.py` et son test ; extrait lancé par @pj35, commité après relecture | 3 | — |
| 309 | Banc : `dump.py`, crate `ls-parity`, sonde témoin `champion_names` portée dans `ls-domain` | 5 | 305, 308 |
| 310 | Spike `spike-lolalytics`, lancé par @pj35 ; verdict dans `docs/migration/SPIKE_LOLALYTICS.md` | 5 | 305, 309 |
| 311 | `scripts/parity/baseline.py` ; mesures de @pj35 ; `docs/migration/BASELINE.md` | 2 | — |
| 312 | Clôture : statuts, ADR-005 (verdict du spike), `TODO.md`, index des specs | 2 | 306, 307, 310, 311 |

## 6. Critères d'acceptation

1. Dans `rust/` : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` et
   `cargo test --workspace` passent.
2. `cargo deny check` passe.
3. `cargo xtask layers` passe ; son test prouve qu'une arête `ls-domain → ls-db` le fait échouer.
4. `rust.yml` est vert sur la PR de la phase, job `test` vert sous Windows et sous Linux ; `ci.yml` est inchangé (`git diff master -- .github/workflows/ci.yml` vide).
5. `python -m pytest tests/test_parity_extract.py -v` passe.
6. `sqlite3 tests/fixtures/parity/parity.db "SELECT name FROM pragma_table_list"` ne liste que la liste
   blanche ; aucune colonne `puuid` (`SELECT * FROM pragma_table_info(t)` sur chaque table).
7. `cargo test -p ls-domain --test parity` passe ; changer une valeur `output` d'un cas le fait échouer avec
   le chemin JSON de l'écart.
8. `docs/migration/SPIKE_LOLALYTICS.md` donne un verdict et sa preuve (URL et extrait de réponse, ou
   absence de réponse exploitable sur la page entière).
9. `docs/migration/BASELINE.md` donne les chiffres de §4.7 avec date et commit.
10. `python -m pytest tests/ -v` reste vert : aucun fichier de `src/` modifié (`git diff master -- src` vide).
11. `.claude/rules/rust.md`, la section Rust de `CLAUDE.md` et le hook sont en place ; éditer un `.rs` mal
    formaté le reformate.
12. Statut de cette spec, `docs/specs/README.md`, `TODO.md` et ADR-005 à jour. Pas d'entrée `CHANGELOG.md` :
    rien de visible pour l'utilisateur.

**Vérification de bout en bout** : `cd rust && cargo xtask layers && cargo test --workspace` sur le PC de
@pj35 (Windows) et dans l'environnement cloud (Linux). Puis `spike-lolalytics --champion malphite --lane top --compare ../tests/fixtures/parity/parity.db`,
dont le rapport retrouve les matchups de Malphite top présents en base.

## 7. Hors périmètre

- ❌ Schéma Rust, `sqlx`, convertisseur de fixtures vers la base Rust : phase 1.
- ❌ Données du crawl `winprob` (`crawl_*`, identifiants de joueurs tiers) dans l'extrait : la spec de la
  phase 3 étendra la liste blanche après anonymisation.
- ❌ Instrumentation fine du Python (calcul contre LCU dans l'étape `draft`) : écartée par @pj35 ; la version
  Rust aura ses propres `tracing` spans.
- ❌ Correction de la dette mypy/bandit de `ci.yml` : disparaît avec `src/` en phase 7.
- ❌ Leptos, Tauri, cible `wasm32` : phase 6.
