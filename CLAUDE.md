# LeagueStats Coach

Outil perso d'analyse et de coaching de draft pour League of Legends (173 champions, ~57 000 matchups sur cinq postes). Rust (workspace `rust/`), Tauri v2 et Leptos, SQLite par `sqlx`. Mainteneur : @pj35.

La version Python a été supprimée le 2026-12-27 ([ADR-005](docs/adr/ADR-005-migration-rust.md)) ; elle se relit au tag `python-final`.

## Commandes

Depuis `rust/` (règles détaillées dans `.claude/rules/rust.md`) :

```bash
cargo test --workspace                                   # tests (Windows et Linux en CI : rust.yml)
cargo clippy --workspace --all-targets -- -D warnings    # lint (fmt appliqué par un hook après chaque édition .rs)
cargo xtask layers                                       # dépendances entre crates
cargo deny check                                         # licences et advisories
cargo xtask dist                                         # exe portable dans LeagueStatsCoach_Release/
cargo run --release -p ls-update                         # scrape et recalculs (~100 s), comme l'écran Données
cargo run --release -p ls-train -- --save                # réentraîne la win chance depuis crawl.db
```

Données : `%APPDATA%\LeagueStatsCoach\data` (`leaguestats.db`, `crawl.db`, `logs/`). Le dossier `data/` du dépôt est l'ancienne base Python, à supprimer par @pj35 seulement.

## Décisions tranchées (ne pas rouvrir)

- SQLite seul, outil mono-utilisateur : pas de backend distant (Neon, FastAPI décommissionnés).
- Cloudflare ne bloque plus : pas de Playwright. Détails dans `docs/ROADMAP_2026.md`.
- Pas de mise à jour automatique nocturne : les mises à jour sont manuelles.
- Évaluation du modèle : probabilités au Brier et à la calibration, classement de pick sur les décisions qu'il change (`docs/adr/ADR-004-evaluation-a-deux-etages.md`).

## Code

- Toute valeur de réglage vit dans `rust/crates/ls-domain/src/config.rs` et `config/` (seuils, délais, tailles), pas dans le code.
- SQL par les macros `sqlx::query!`, jamais de `format!` dans une requête.
- Documentation (`///`) sur les éléments publics ; `rustfmt` et `clippy` font foi pour le style.
- Sorties console et journal sans emoji : `[OK]`, `[ALERTE]`, `[INFO]`, `[ERREUR]`, `[DATA]`.
- Boucle de draft du Live Coach : tout ajout est best-effort, aucune erreur ne doit interrompre le monitoring en pleine partie.
- Tests hermétiques : jamais la vraie base, ni ses journaux, ni le vrai client League of Legends (`tempfile`, fixtures de `rust/tests/fixtures/`).
- Un bug corrigé = un test dans le `tests/regression.rs` du crate, vérifié rouge avant le fix, vert après, commités ensemble.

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
- **Fichier de constantes** : `rust/crates/ls-domain/src/config.rs` (et `config/`).
- **Fichiers souvent partagés** (jamais dans la même vague) : `rust/crates/ls-domain/src/config.rs`, `rust/crates/ls-domain/src/view/`, `rust/Cargo.toml`, `rust/.sqlx/`.
- **Tâches réservées au modèle principal** : boucle de draft du Live Coach (`ls-live`), migration `sqlx`.
- **Modèle de task-implementer** : `sonnet` (Sonnet 5.6) pour toute tâche qui touche `rust/` ; Haiku 5.5 (défaut de l'agent) sinon (docs).
- **Fichiers protégés** : aucun.
- **Checks de fin de lot** : depuis `rust/`, `cargo fmt --all --check` puis `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy -p ls-ui --target wasm32-unknown-unknown -- -D warnings` si le lot touche `ls-ui`, et `cargo test --workspace` en fin de spec.
- **Suite complète** (étape 0 de `/release`) : `cargo test --workspace` depuis `rust/`, lancée directement ; l'agent `test-runner` ne connaît que les suites Python.
- **Version** : `rust/Cargo.toml` (`workspace.package.version`) et `README.md`.
- **Version majeure** : action manuelle requise de l'utilisateur sur sa base (les migrations `sqlx` passent seules à l'ouverture).
- **Étapes de release en plus** : application fermée, `cargo xtask dist` depuis `rust/`, puis `LeagueStatsCoach_Release/LeagueStatsCoach.exe --check` sort 0 (ouvre la base et vérifie les migrations, sans fenêtre ; depuis Bash, PowerShell perd le code de sortie).

## Comportement attendu

- Continue jusqu'à ce que tout ce qui est demandé soit fait ; ne t'arrête que si tu es bloqué ou avant une action risquée.
- Quand le travail demandé est fait et vérifié, arrête-toi et rapporte. N'ajoute ni fonctionnalité, ni test, ni doc, ni refactor non demandés ; propose-les à la fin.
- Avant de dire « terminé » sur du code exécutable, lance un vrai check qui exerce le changement (`cargo test -p <crate>` ciblé). Un `cargo check` seul ne compte pas.
- Pas de revue par sous-agents sauf demande ; seul `/implement` (agents `task-implementer` en Haiku 5.5, Sonnet 5.6 pour Rust, relu avant chaque commit, puis `spec-verifier`) en lance d'office. `/code-review` à la demande de @pj35.
- Fin de tâche : 3 à 6 lignes (fait, chiffre clé, question). Le détail va dans le CHANGELOG ou le commit.

## Où chercher

- `TODO.md` backlog et sprints ; `docs/specs/` specs ; `docs/adr/` décisions ; `rust/crates/ls-db/migrations/` schéma.
- `CHANGELOG.md` : une entrée sous `[Unreleased]` par changement visible.
- `docs/PROJECT_STRUCTURE.md` pour l'arborescence des crates ; `docs/archive/` pour les docs de la version Python.
