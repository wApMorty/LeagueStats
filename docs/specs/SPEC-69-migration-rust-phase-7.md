# SPEC-69 — Migration Rust, phase 7 : bascule, exécutable, suppression du Python

**Statut** : 🟠 Tâches 375 à 380 faites le 2026-12-27, release 10.0.0 à lancer par @pj35 (`/release`). Rédigée le 2026-12-11, arbitrages validés par @pj35 le 2026-12-11 (§2).

**Origine** : @pj35, 2026-12-11 — « Migration Rust Phases 3 à 7, dans des specs séparées » ; phase 7 de
l'[ADR-005](../adr/ADR-005-migration-rust.md) : « import définitif des données personnelles, exécutable,
suppression de `src/`, `tests/`, Alembic, docs et règles réécrites ».

**Effort** : ~4 jours, 6 tâches (§5, 17 pts), plus deux semaines d'usage.

---

## 1. Constat

Mesuré le 2026-12-11 sur `7612efb`.

- **Python** : `src/` 47 000 lignes environ (ADR-005), `tests/` 51 000, `alembic/`, `lol_coach.py`,
  `build_app.py` (PyInstaller → `LeagueStatsCoach_Release/`), `scripts/` (pipeline, études, banc de
  parité), `requirements*.txt`, `.github/workflows/ci.yml` (dette mypy/bandit renvoyée à cette phase,
  SPEC-61 §2).
- **Données** : `data/db.db` (127 Mo), `data/crawl.db` (1,77 Go), `data/winprob_model.json`, JSON de pools
  et préférences (`pool_manager.get_user_data_path`), 3 sauvegardes `data/db.backup-*.db`. Import à blanc
  validé le 2026-12-09 (SPEC-62 : 24 tables lues = écrites, 0 avertissement) ; crawl importé à blanc en
  phase 3.
- **Règles et skills** : `CLAUDE.md` (sections Python, « Paramètres des skills » : fichier de constantes
  `src/config_constants.py`, checks `black` et `pylint`, version dans `src/__init__.py` et `README.md`,
  étapes de release `build_app.py`), `.claude/rules/` (règles Python et `rust.md`), hook Black.
- **Release** : 9.0.1 (`7612efb`).

## 2. Objectif et arbitrages

Faire de l'application Rust la seule version : données de @pj35 importées, exécutable distribué, Python
supprimé, documentation et règles réécrites.

| Sujet | Décision |
|---|---|
| Quand supprimer le Python | **Validé (@pj35, 2026-12-11)** : après la recette de la phase 6b, 2 semaines ou 20 parties en Rust seul sans régression bloquante ; le Python reste lançable en secours pendant ce temps ; tag git avant suppression |
| Livrable | **Validé (@pj35, 2026-12-11)** : exe portable Tauri (`--no-bundle`), WebView2 du système, données dans le dossier de l'OS ; binaire Linux à côté |
| Version | **Validé (@pj35, 2026-12-11)** : 10.0.0 (majeure : nouvelle base, scrape complet requis selon « Paramètres des skills ») |
| Banc de parité après suppression | **Validé (@pj35, 2026-12-11)** : `scripts/parity/` et `parity.db` supprimés ; les cas JSON de `tests/fixtures/parity/cases/` déplacés sous `rust/` et gardés comme tests gelés (`ls-parity` reste) |
| Données Python après import | **Validé (@pj35, 2026-12-11)** : `data/` laissé intact (lecture seule pour l'import), à supprimer par @pj35 à la main après la période d'usage |
| Scripts d'étude | **Validé (@pj35, 2026-12-11)** : supprimés avec `src/` (leurs résultats sont dans `docs/` et la mémoire) ; aucun portage |

## 3. Approches considérées

| Approche | Pour | Contre |
|---|---|---|
| **A. Import, usage 2 semaines, puis suppression en un commit après tag** (retenue) | Secours possible, historique lisible | Deux versions sur le disque pendant 2 semaines |
| B. Suppression dès la recette | Plus court | Aucun secours hors tag |
| C. `src/` déplacé dans `legacy/` sans suppression | Secours permanent | Dette morte, CI à maintenir |

## 4. Détail

### 4.1 Import définitif

`import-legacy --final` : refuse si la base Rust cible contient déjà des données personnelles (pas de
double import), importe `db.db`, les JSON et `crawl.db` (bruts zstd), écrit `settings.imported_from` (date,
commit Python) ; rapport dans `docs/migration/IMPORT_FINAL.md`. Puis `ls-update` (scrape complet) et
`ls-train --save` pour un référentiel et un modèle produits par le Rust.

### 4.2 Exécutable

`cargo xtask dist` : `cargo tauri build --no-bundle --release`, copie dans `LeagueStatsCoach_Release/`
(`LeagueStatsCoach.exe` sous Windows, `leaguestats-coach` sous Linux), version lue de
`rust/Cargo.toml` (`workspace.package.version` = 10.0.0). Le dossier reste ignoré par git. Le démarrage se
vérifie par `LeagueStatsCoach.exe --check` (ouvre la base, vérifie les migrations, sort 0) : remplace le
`echo 8 | ./LeagueStatsCoach.exe` des étapes de release.

### 4.3 Période d'usage

`docs/migration/BASCULE.md` : date de début, parties jouées, incidents (gravité, correctif). Fin quand 14
jours ou 20 parties sont passés sans incident bloquant ouvert.

### 4.4 Suppression

Tag `python-final` sur le commit d'avant. Supprimés : `src/`, `tests/` (sauf les cas de parité déplacés),
`alembic/`, `alembic.ini`, `lol_coach.py`, `build_app.py`, `*.spec` PyInstaller, `scripts/` (sauf ce que
`xtask` ne couvre pas, à lister), `requirements*.txt`, `pyproject.toml`, `ci.yml`, hook Black,
`.claude/rules/` propres à Python. `rust/` reste à sa place (déplacement à la racine écarté : historique
et chemins de CI).

### 4.5 Docs et règles

- `CLAUDE.md` réécrit : commandes `cargo`, règles Rust promues (contenu de `.claude/rules/rust.md`),
  « Paramètres des skills » : fichier de constantes `rust/crates/ls-domain/src/config.rs`, checks de fin
  de lot `cargo fmt --check` puis `cargo clippy --workspace --all-targets -- -D warnings`, version dans
  `rust/Cargo.toml` et `README.md`, étapes de release `cargo xtask dist` puis `--check`.
- `README.md`, `docs/PROJECT_STRUCTURE.md`, `docs/alembic_guide.md` (supprimé), ADR-005 (statut
  « Terminé »), `TODO.md` (section Migration close), CHANGELOG 10.0.0.

## 5. Tâches

| # | Tâche | Pts | Dépend de |
|---|---|---|---|
| 375 | `import-legacy --final` (garde anti double import, crawl), `--check` de l'exécutable | 3 | SPEC-68 |
| 376 | `cargo xtask dist`, version 10.0.0, binaires Windows et Linux | 3 | 375 |
| 377 | Import définitif, scrape et entraînement Rust par @pj35 ; début de `BASCULE.md` | 1 | 376 |
| 378 | Période d'usage (2 semaines ou 20 parties), incidents corrigés au fil de l'eau | 2 | 377 |
| 379 | Tag `python-final`, suppression du Python, cas de parité déplacés, CI Python retirée | 5 | 378 |
| 380 | Docs et règles réécrites, ADR-005 terminé, `TODO.md`, CHANGELOG ; release 10.0.0 par `/release` | 3 | 379 |

## 6. Critères d'acceptation

1. `IMPORT_FINAL.md` : tables lues = écrites, 0 avertissement ; relancer `--final` échoue sans rien écrire.
2. `LeagueStatsCoach_Release/LeagueStatsCoach.exe --check` sort 0 ; le binaire Linux aussi.
3. `BASCULE.md` montre 14 jours ou 20 parties sans incident bloquant ouvert.
4. `git tag -l python-final` existe ; `git ls-files "*.py"` ne liste que ce que §4.4 garde (vide si rien).
5. Dans `rust/` : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
   `cargo test --workspace` (cas de parité gelés compris) passent ; CI verte sous Windows et Linux.
6. `rg -n "pytest|alembic|black|pylint|src/config_constants" CLAUDE.md .claude/` ne trouve rien.
7. ADR-005 « Terminé », `TODO.md`, index, CHANGELOG 10.0.0 à jour.

**Vérification de bout en bout** : la release 10.0.0 par `/release`, puis une partie classée avec
l'exécutable de `LeagueStatsCoach_Release/` sur le PC de @pj35.

## Écarts d'implémentation

- **`parity.db` et `crawl_parity.db` gardées**, contre §2 : les tests Rust les importent comme base de référence.
  Tout le dossier est dans `rust/tests/fixtures/`, avec les fixtures `onetricks_*`, `spike_gameplay` et
  `lcu_forms/styles.json` que les tests lisent aussi.
- **Cas gelés retouchés une fois** : la commande d'entraînement affichée « En partie » devient `ls-train --save`.
- **`cargo xtask shots`** ne capture plus que l'application Rust.
- **`.claude/hooks/rustfmt_fmt.py`** reste le seul fichier `.py` du dépôt.
- **Docs Python** : `alembic_guide.md` supprimé, les six autres guides archivés dans `docs/archive/`.
- **Backtest du modèle de draft** (`scripts/backtest_draft_model.py`) supprimé sans portage, comme décidé : il
  faudra l'écrire en Rust avant l'horizon 2 (`TODO.md`).

## 7. Hors périmètre

- ❌ Installeur (NSIS, MSI, `.deb`) : exe portable retenu.
- ❌ Suppression de `data/` du Python : à la main par @pj35.
- ❌ Tri du groupe « Client », nouvelle navigation, horizons 2 et 3 du `TODO.md` : après la bascule.
- ❌ Mise à jour automatique de l'application : non demandée.
