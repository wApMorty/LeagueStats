---
paths:
  - "rust/**"
---

# Rust

Workspace `rust/` de la migration ([ADR-005](../../docs/adr/ADR-005-migration-rust.md)). Le Python reste l'oracle gelé jusqu'à la phase 7.

- Réglages (seuils, délais, tailles) dans `ls-domain::config`, jamais en dur.
- Erreurs : `thiserror` dans les bibliothèques, `anyhow` dans les binaires (`xtask`, `tools/*`, `ls-app`).
- Pas d'`unwrap`/`expect` hors tests (`clippy::unwrap_used = deny` ; `#[allow(clippy::unwrap_used)]` sur le module `#[cfg(test)]`).
- Logs par `tracing` ; sorties console sans emoji, mêmes préfixes que le Python : `[OK]`, `[ALERTE]`, `[INFO]`, `[ERREUR]`, `[DATA]`.
- SQL par les macros `sqlx::query!` seulement (à partir de la phase 1), jamais de `format!` dans une requête. Seule exception : `ls-db/src/legacy/`, qui lit la base Python (schéma hors des migrations) par `sqlx::query_as` à l'exécution, avec des chaînes `&'static str` paramétrées.
- Cache hors ligne `rust/.sqlx/` commité (`SQLX_OFFLINE=true` dans `rust/.cargo/config.toml`) : à régénérer après tout ajout ou changement de requête ou de migration, depuis `rust/`, avec `sqlx-cli` 0.9.1 :
  ```bash
  export DATABASE_URL=sqlite:$TEMP/sqlx-lsc.db   # base jetable, jamais data/
  sqlx database reset -y --source crates/ls-db/migrations
  sqlite3 "$TEMP/sqlx-lsc.db" < crates/ls-db/migrations_crawl/0001_crawl.sql   # base du crawl, mêmes tables dans la base jetable
  cargo sqlx prepare --workspace -- --all-targets
  ```
  La base jetable reçoit aussi `migrations_crawl` (préfixe `crawl_`, sans collision de tables), mais par `sqlite3` : `sqlx migrate run` refuse le second jeu, dont la version 1 recouvre `0001_reference`.
  La CI (`rust.yml`, job `lint`) rejoue `cargo sqlx prepare --workspace --check -- --all-targets` sur la même base.
- Couches : `cargo xtask layers` fait foi ; `ls-domain` ne dépend d'aucun crate interne, `ls-parity` seulement en dev-dependency.
- Tests hermétiques : `tempfile`, jamais `data/` ni `logs/`, ni vrai client League of Legends.
- Parité : un comportement porté du Python a sa sonde dans `scripts/parity/dump.py` et ses cas dans `tests/fixtures/parity/cases/<sonde>/` ; un écart est un bug Rust, ou un bug Python documenté et corrigé côté Rust seulement.
- Régression : `tests/regression.rs` du crate, rouge avant le correctif, vert après, commités ensemble.
- Boucle du Live Coach : best-effort, aucune erreur ne remonte jusqu'à interrompre le monitoring.
- Interface (SPEC-67) : `ls-app` construit les vues (textes formatés), types dans `ls-domain::view` aux noms de champs du client Python, `ls-ui` les dessine et n'appelle que `api.rs`. `listen` une seule fois, depuis la racine. Outils : `cargo install --locked trunk@0.22.2 tauri-cli@2.13.0` :
  ```bash
  cd rust/crates/ls-ui && trunk build               # écrans seuls (dist/, hors git)
  cd rust/crates/ls-app && cargo tauri build --no-bundle   # application (target/release/leaguestats)
  cargo clippy -p ls-ui --target wasm32-unknown-unknown -- -D warnings
  ```
- Aucune fenêtre de l'application ouverte sur le poste de @pj35 sans son accord : captures headless.
- Portabilité Windows et Linux : chemins par `std::path` et le crate `directories`, jamais de séparateur en dur ; tout `#[cfg(windows)]` a son pendant `#[cfg(unix)]` et un test qui tourne sur les deux.
- Nouvelle licence de dépendance : l'ajouter à `rust/deny.toml` seulement si elle est permissive, et le dire dans le commit.
