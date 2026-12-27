# Structure du projet

Mise à jour : 2026-12-27, à la bascule vers Rust ([ADR-005](adr/ADR-005-migration-rust.md)). La version Python
se relit au tag `python-final`.

## Racine

| Chemin | Contenu |
|---|---|
| `rust/` | Workspace Cargo : toute l'application |
| `docs/` | Specs, ADR, migration, design, images, archives |
| `specs/` | Specs et plans des chantiers cadrés hors `docs/specs/` |
| `.claude/` | Règles (`rules/rust.md`) et hook `rustfmt` |
| `.github/workflows/rust.yml` | CI Windows et Linux |
| `LeagueStatsCoach_Release/` | Exécutable construit par `cargo xtask dist` (hors git) |

## Crates (`rust/crates/`)

Dépendances vers le bas uniquement, vérifiées par `cargo xtask layers`.

| Crate | Rôle |
|---|---|
| `ls-app` | Application Tauri : commandes, vues formatées, images Data Dragon, overlay, actualisation |
| `ls-ui` | Écrans Leptos (WASM), scènes de démonstration dans `demo/` ; ne dépend que de `ls-domain` |
| `ls-live` | Live Coach : boucle de draft, builds au verrouillage, après-partie, collecte, éclaireur |
| `ls-draft` | Moteur de draft sans état : recommandations, bans, analyse finale, échange de place, loadout |
| `ls-model` | Analyse (matchups, synergies, pools, stratégies), win chance, coaching |
| `ls-scrape` | LoLalytics, OneTricks, Data Dragon |
| `ls-lcu` | Client LoL : découverte, certificat Riot, HTTP, WebSocket, Live Client API |
| `ls-db` | SQLite : migrations `sqlx`, dépôts, `crawl.db`, import de l'ancienne base (`legacy/`) |
| `ls-domain` | Types partagés, types des vues, réglages (`config.rs`, `config/`) |
| `ls-parity` | Comparateur des cas de parité gelés (dev-dependency seulement) |

## Outils

| Commande (depuis `rust/`) | Rôle |
|---|---|
| `cargo xtask layers`, `shots`, `dist` | Couches, captures des écrans, exécutable portable |
| `cargo run --release -p ls-update` | Scrape complet et recalculs |
| `cargo run --release -p ls-train -- --save` | Entraînement de la win chance |
| `cargo run --release -p ls-coach` | Live Coach en console |
| `cargo run --release -p import-legacy` | Import d'une base Python (fait le 2026-12-18) |
| `cargo run --release -p spike-lolalytics` | Sonde d'une page LoLalytics |

## Tests

- `src/` de chaque crate : tests unitaires ; `tests/` : intégration, régressions (`regression.rs`), parité (`parity_*.rs`).
- `rust/tests/fixtures/` : fixtures partagées. `parity/` contient les cas gelés, `parity.db` et `crawl_parity.db`
  (extraits anonymisés que les tests importent).

## Données

`%APPDATA%\LeagueStatsCoach\data` sous Windows, dossier de données du système ailleurs : `leaguestats.db`,
`crawl.db`, `client_assets/`, `logs/`.
