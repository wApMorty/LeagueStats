# LeagueStats Coach

Outil perso d'analyse et de coaching de draft pour League of Legends (173 champions, ~25 000 matchups par rôle). Python 3.13, SQLite + Alembic, Selenium, PyInstaller. Mainteneur : @pj35.
<!-- Version : src/__init__.py. Règles scopées : .claude/rules/. Procédures /spec, /implement, /release et leurs agents : partagés dans ~/.claude/skills/ et ~/.claude/agents/, paramétrés par la section « Paramètres des skills ». -->

## Commandes

```bash
python lol_coach.py                              # point d'entrée (menus)
python -m pytest tests/ -v                       # suite complète
python -m black src/ tests/ scripts/             # formatage (aussi appliqué par un hook après chaque édition .py)
python -m alembic upgrade head                   # migrations
python scripts/update_all.py                     # pipeline de données (scrape ~45 min)
python build_app.py                              # exe PyInstaller
```

## Rust

Migration en cours ([ADR-005](docs/adr/ADR-005-migration-rust.md)) : workspace `rust/`, règles dans `.claude/rules/rust.md`. Les règles Python ci-dessous restent valables pour `src/` jusqu'à la phase 7.

```bash
cd rust
cargo test --workspace                                   # tests (Windows et Linux en CI : rust.yml)
cargo clippy --workspace --all-targets -- -D warnings    # lint (fmt appliqué par un hook après chaque édition .rs)
cargo xtask layers                                       # dépendances entre crates
cargo deny check                                         # licences et advisories
python -m scripts.parity.dump                            # régénère les cas de parité (depuis la racine)
```

## Décisions tranchées (ne pas rouvrir)

- SQLite seul, outil mono-utilisateur : pas de backend distant (Neon, FastAPI décommissionnés).
- Cloudflare ne bloque plus : pas de Playwright. Détails dans `docs/ROADMAP_2026.md`.
- Pas de mise à jour automatique nocturne : les mises à jour sont manuelles.
- Évaluation du modèle : probabilités au Brier et à la calibration, classement de pick sur les décisions qu'il change (`docs/adr/ADR-004-evaluation-a-deux-etages.md`).

## Code

- Toute valeur de réglage vit dans `src/config_constants.py` (seuils, délais, tailles), pas dans le code.
- SQL toujours paramétré (`?`), jamais de f-string.
- Type hints et docstring sur les fonctions publiques ; Black (ligne 100) fait foi pour le style.
- Sorties console sans emoji : `[OK]`, `[ALERTE]`, `[INFO]`, `[ERREUR]`, `[DATA]` (la console Windows cp1252 lève `UnicodeEncodeError` sur sortie redirigée).
- Boucle de draft du Live Coach : tout ajout est best-effort, aucune exception ne doit interrompre le monitoring en pleine partie.
- Tests hermétiques : jamais `data/db.db`, ni `logs/` réels, ni vrai client League of Legends (fixtures de `tests/conftest.py`).
- Un bug corrigé = un test de régression dans `tests/regression/`, vérifié rouge avant le fix, vert après, commités ensemble.
- Une « 1 error » en fin de suite pytest = Live Coach ouvert qui a touché `data/db.db` ou `logs/` (voir `.claude/rules/tests.md`), pas un bug du test.

## Workflow

- Travail direct sur `master` à jour. Une branche reste possible pour un chantier long.
- Commits atomiques, format `<gitmoji> Type: description` (✨ Feature, 🐛 Fix, ♻️ Refactor, ✅ Test, 📝 Docs, 🔧 Chore, ⚡ Perf, 🔒 Security, 🎨 Style, 🚀 Deploy, 🗃️ Database). Pas de ligne `Co-Authored-By`.
- IMPORTANT : ne jamais pousser sans validation explicite de @pj35. Un push passe par `/release`, dont l'appel par @pj35 vaut validation.
- Décision d'architecture non triviale : proposer 2-3 approches avec leurs compromis et attendre le choix de @pj35.
- Specs : `/spec <sujet>` rédige la spec et met à jour le `TODO.md` ; `/implement SPEC-NN tâches a-b` l'exécute (un commit par tâche, jamais de push).
- Release : la proposer sans attendre à la fin d'une spec ou d'un sprint du `TODO.md`, ou dès 8 entrées sous `[Unreleased]` ; la procédure est `/release`.

## Paramètres des skills

Lus par les skills partagés `/spec`, `/implement`, `/release` et leurs agents.

- **Doc des décisions** : `docs/ROADMAP_2026.md` et `docs/adr/`. Un constat se vérifie sur le code ou la base (`sqlite3`, bench).
- **Fichier de constantes** : `src/config_constants.py`.
- **Fichiers souvent partagés** (jamais dans la même vague) : `src/config_constants.py`, `tests/conftest.py`, les modules partagés de `src/`.
- **Tâches réservées au modèle principal** : boucle de draft du Live Coach, migration Alembic.
- **Modèle de task-implementer** : `sonnet` (Sonnet 5.5) pour toute tâche qui touche `rust/` ; Haiku 5.5 (défaut de l'agent) sinon.
- **Fichiers protégés** : aucun.
- **Checks de fin de lot** : `python -m black --check src/ tests/ scripts/`, puis `python -m pylint src/ --fail-under=8.0` ; si le lot touche `rust/`, depuis `rust/` : `cargo test --workspace` puis `cargo clippy --workspace --all-targets -- -D warnings`. La suite pytest (test-runner) seulement si le lot touche `src/`, `tests/` ou `scripts/`.
- **Version** : `src/__init__.py` et `README.md`.
- **Version majeure** : migration Alembic ou scrape complet requis de l'utilisateur.
- **Étapes de release en plus** : `python build_app.py`, puis `echo 8 | ./LeagueStatsCoach.exe` dans `LeagueStatsCoach_Release/` pour vérifier qu'il démarre (8 = Quitter ; 7 ouvre la fenêtre du client).

## Comportement attendu

- Continue jusqu'à ce que tout ce qui est demandé soit fait ; ne t'arrête que si tu es bloqué ou avant une action risquée.
- Quand le travail demandé est fait et vérifié, arrête-toi et rapporte. N'ajoute ni fonctionnalité, ni test, ni doc, ni refactor non demandés ; propose-les à la fin.
- Avant de dire « terminé » sur du code exécutable, lance un vrai check qui exerce le changement (pytest ciblé puis suite complète). Un `py_compile` seul ne compte pas.
- Pas de revue par sous-agents sauf demande ; seuls `/implement` (agents `task-implementer` en Haiku 5.5, Sonnet 5.5 pour Rust, relu avant chaque commit, puis `spec-verifier`) et `/release` (agent `test-runner`) en lancent d'office. `/code-review` à la demande de @pj35.
- Fin de tâche : 3 à 6 lignes (fait, chiffre clé, question). Le détail va dans le CHANGELOG ou le commit.

## Où chercher

- `TODO.md` backlog et sprints ; `docs/specs/` specs ; `docs/adr/` décisions ; `docs/alembic_guide.md` migrations.
- `CHANGELOG.md` : une entrée sous `[Unreleased]` par changement visible.
- `docs/PROJECT_STRUCTURE.md` pour l'arborescence (`src/analysis`, `src/draft`, `src/ui`, `src/pipeline.py`).
