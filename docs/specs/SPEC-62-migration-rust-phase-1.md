# SPEC-62 — Migration Rust, phase 1 : `ls-db`, schéma repensé, dépôts, importeur des données personnelles

**Statut** : ✅ Terminée le 2026-12-09 (tâches 313 à 320), arbitrages validés par @pj35 le 2026-12-09
(§2) ; import à blanc sur `data/db.db` sans perte ni avertissement
([IMPORT_DRY_RUN.md](../migration/IMPORT_DRY_RUN.md)). Écarts : `chrono`
(non maintenu selon `cargo deny`) remplacé par `jiff` ; licences BSD-2/3-Clause de `zstd` ajoutées à la
liste blanche ; rôles de pool `mid`/`adc` ramenés à `middle`/`bottom` comme `src/pool_manager.py` ;
parité des prédictions sur la fonction de découpage (`parity.db` n'a pas les colonnes personnelles).

**Origine** : @pj35, 2026-12-09 — phase 1 de l'[ADR-005](../adr/ADR-005-migration-rust.md) : « `ls-db` :
schéma, migrations `sqlx`, dépôts, importeur des données personnelles (inventaire exact des tables) ».

**Effort** : ~4 jours, 8 tâches (§5, 27 pts).

---

## 1. Constat

Mesuré le 2026-12-09 sur `a6227df`, en lecture seule (`file:…?mode=ro`).

- **`ls-db`** est vide : `rust/crates/ls-db/src/lib.rs` ne contient que sa doc de module, seule dépendance
  `ls-domain`. `ls-domain` n'expose que `champion_name` ; pas encore de module `config`.
- **`data/db.db`** : 125 Mo, Alembic head `c4e9a1f7b2d3`, 23 tables. Trois familles :

  | Famille | Tables (lignes) | Recréable ? |
  |---|---|---|
  | Référentiel | `champions` (173), `champion_lanes` (865), `matchups` (57 153), `synergies` (49 383), `champion_scores` (508) | Oui, par le scrape |
  | Suivi et caches | `db_meta` (13), `parsing_sessions` (1), `parsing_progress` (171), `pool_ban_recommendations` (1 298), `alembic_version`, `sqlite_sequence` | Oui, par le scrape ou le recalcul |
  | Personnel | `game_records` (435), `predictions` (469), `rank_snapshots` (723), `coaching_goals` (34), `goal_verdicts` (663), `game_findings` (769), `game_metrics` (71 340), `game_impact` (154 925), `game_plans` (51) | Non |

- **`data/crawl.db`** : 1,7 Go, `crawl_frontier`, `crawl_games`, `crawl_histories` (crawl `winprob`, purgé à
  chaque patch). Hors de cette phase (SPEC-61 §7).
- **Fichiers personnels** (`get_user_data_path`, `src/pool_manager.py:37`, racine du dépôt en dev) :
  `champion_pools.json` (15 pools, clés `name`, `champions`, `description`, `role`, `created_by` toujours
  `user`, `tags` toujours vides), `user_prefs.json` (12 clés : 3 booléens d'auto-action, `pool_name`,
  `pools_by_role`, `motion`, `active_strategy`, `strategies`, `pool_swipe`, `pool_exclusions`, `meta_lane`,
  `scrape_tier`), `calibration.json` (absent aujourd'hui, `src/calibration_overrides.py:19`),
  `data/winprob_model.json` (1,9 Ko : `inputs`, `mean`, `scale`, `weights`, `meta`). `data/client_assets/`
  est un cache DDragon, recréable.
- **Formes héritées** à repenser :
  - `predictions.ally_champions`, `enemy_champions`, `ally_lanes` : listes CSV de 5 valeurs
    (`'68,131,157,526,24'`), sur les 469 lignes ;
  - `puuid` en clair, répété dans `game_records`, `predictions`, `rank_snapshots` (3 comptes distincts,
    jamais NULL) ;
  - horodatages texte en deux formes : `'2026-12-09 12:17:23'` (naïf, UTC : `captured_utc` 13:05 pour un
    fichier modifié à 14:09 heure de Paris) et `'2026-11-15T19:24:42+00:00'` (avec ou sans microsecondes) ;
  - bruts JSON des parties (`raw_game`, `raw_timeline`, `raw_eog`) : 79,8 Mo en texte ;
  - `matchups`, `synergies` : clé `id` de substitution, `lane` nullable mais jamais NULL ;
  - `champion_scores.lane` vaut `'all'` (173 lignes) ou un poste.
- **Intégrité** : 75 prédictions pointent un `game_id` absent de `game_records` ; aucune ligne orpheline dans
  `goal_verdicts`, `game_findings`, `game_metrics`. Tous les noms de champions des JSON se résolvent sur
  `champions.key`, et `pool_name` comme chaque valeur de `pools_by_role` désigne un pool existant.
- **Énumérations observées** : postes `top`, `jungle`, `middle`, `bottom`, `support` ; files
  `RANKED_SOLO_5x5`, `RANKED_FLEX_SR` ; `coaching_goals.origin` ∈ {`player`, `proposed`}, `status` ∈
  {`active`, `acquired`, `dropped`}, `reference` ∈ {`norm`, `objective`, `fixed`} ; `game_findings.polarity`
  ∈ {`positive`, `negative`}.
- **Banc de parité** (SPEC-61) : `tests/fixtures/parity/parity.db` (patch 14 : champions, postes, matchups,
  synergies, scores, `db_meta`, prédictions sans `puuid`), `scripts/parity/dump.py`, crate `ls-parity`.
- **Licences** : `directories` (imposé par `.claude/rules/rust.md`) tire `option-ext`, sous MPL-2.0, absente
  de la liste blanche de `rust/deny.toml`.

## 2. Objectif et arbitrages

Donner à la version Rust sa propre base, au schéma repensé, et un importeur qui y transfère sans perte les
données personnelles de @pj35 : à la fin de la phase, un import à blanc sur la vraie `data/db.db` rapporte
zéro écart.

| Sujet | Décision |
|---|---|
| Périmètre des dépôts | **Validé (@pj35, 2026-12-09)** : minimal. Écriture et lecture brutes de chaque table (ce qu'il faut au convertisseur, à l'importeur et aux tests). Chaque phase suivante ajoute les requêtes de ses consommateurs, avec leurs sondes de parité |
| Tables de coaching dérivées | **Validé (@pj35, 2026-12-09)** : importées telles quelles (`game_metrics`, `game_impact`, `game_findings`, `goal_verdicts`) : historique figé de ce qui a été montré |
| Profondeur du schéma | **Validé (@pj35, 2026-12-09)** : profond. Tables `STRICT`, clés étrangères, énumérations en `CHECK`, listes CSV éclatées en table fille, table `accounts` à la place du `puuid` répété, horodatages en entiers (ms UTC), bruts JSON compressés en zstd, nommage revu (§4.3) |
| Tables schématisées en phase 1 | **Validé (@pj35, 2026-12-09)** : référentiel et toutes les données personnelles. Suivi du scrape en phase 2, crawl en phase 3, cache des bans et `db_meta` avec leur consommateur, chacun par sa migration |
| Emplacement et fichiers JSON | **Validé (@pj35, 2026-12-09)** : dossier de données de l'OS via `directories`, surchargeable par variable d'environnement. Pools, préférences, calibration et modèle `winprob` deviennent des tables |
| Modèle et calibration | **Validé (@pj35, 2026-12-09)** : JSON brut versionné dans une table d'artefacts ; la phase 3 choisit la forme typée |
| Données de test de l'importeur | **Validé (@pj35, 2026-12-09)** : base source synthétique construite par les tests depuis le DDL réel (commité en `.sql`), puis import à blanc sur `data/db.db` lancé par @pj35, rapport collé dans la session |
| Licence d'`option-ext` | **Validé (@pj35, 2026-12-09)** : exception `cargo-deny` ciblée sur `option-ext` (MPL-2.0, utilisé sans modification) ; la liste blanche générale ne change pas |

## 3. Approches considérées

**Accès SQL.**

| Approche | Pour | Contre |
|---|---|---|
| **A. `sqlx` en mode hors ligne, cache `.sqlx/` commité** (retenue) | Requêtes vérifiées à la compilation (règle Rust de la phase 0), CI sans base | `cargo sqlx prepare` à relancer après chaque requête ou migration ; `sqlx-cli` en CI pour `--check` |
| B. `DATABASE_URL` vers une base créée par `build.rs` | Pas de cache à commiter | `build.rs` qui écrit hors de `OUT_DIR` ou bricolé ; compilation plus lente ; écarté par l'usage |
| C. `rusqlite` | API synchrone simple | Pas de vérification à la compilation ; conflit de `libsqlite3-sys` avec `sqlx` si les deux coexistent |

**Lecture de la base Python.** Le schéma source n'est pas celui contre lequel `query!` compile. Le module
`legacy` lit donc par `sqlx::query_as` à l'exécution, avec des chaînes `&'static str` paramétrées (jamais
`format!`). C'est l'unique exception à la règle « macros seulement », écrite dans `.claude/rules/rust.md`.
Écarté : un second `DATABASE_URL` pour l'ancien schéma, que `sqlx` ne sait pas gérer par module.

**Convertisseur du banc.** L'ADR-005 prévoit un convertisseur des fixtures vers la base Rust. Il n'est pas
un outil à part : c'est l'importeur, appelé avec le seul périmètre « référentiel » sur `parity.db`. Un seul
code de correspondance, éprouvé deux fois.

## 4. Détail

### 4.1 Dépendances (`rust/Cargo.toml`, `[workspace.dependencies]`)

Dernières versions stables au moment de la tâche 313, épinglées en mineure :

- `sqlx` : features `runtime-tokio`, `sqlite`, `macros`, `migrate` (SQLite embarqué par `libsqlite3-sys`,
  `STRICT` exige SQLite ≥ 3.37) ;
- `tokio` : features `rt-multi-thread`, `macros` ;
- `thiserror`, `tracing`, `directories`, `zstd`, `chrono` (sans feature `clock` superflue), `tempfile`
  (dev) ; `clap` (feature `derive`) pour le binaire.
- `rust/deny.toml` : `[[licenses.exceptions]]` `{ crate = "option-ext", allow = ["MPL-2.0"] }`, avec un
  commentaire qui renvoie à cette spec. Toute autre licence non permissive fait échouer la tâche.

### 4.2 Socle (`ls-domain::config`, `ls-db::Db`)

- `rust/crates/ls-domain/src/config.rs` (nouveau module) :
  - `APP_NAME: &str = "LeagueStatsCoach"` (dossier de données) ;
  - `DB_FILENAME: &str = "leaguestats.db"` ;
  - `DATA_DIR_ENV: &str = "LSC_DATA_DIR"` (surcharge, tests et Linux headless) ;
  - `RAW_ZSTD_LEVEL: i32 = 3` (niveau par défaut de zstd ; la tâche 320 rapporte le ratio obtenu).
- `rust/crates/ls-domain/src/role.rs` : `enum Role { Top, Jungle, Middle, Bottom, Support }`, avec
  `as_str()` et `FromStr` sur les chaînes du Python (`top`…`support`) ; `ChampionId(u32)` (identifiant
  numérique Riot, celui de `champions.id` côté Python).
- `rust/crates/ls-db/src/lib.rs` :
  - `pub struct Db { pool: SqlitePool }` ;
  - `Db::open(path: &Path) -> Result<Db, DbError>` : crée le fichier au besoin, `foreign_keys = ON`,
    `journal_mode = WAL`, applique `sqlx::migrate!("./migrations")` ;
  - `Db::open_in_memory() -> Result<Db, DbError>` (tests) ;
  - `pub fn default_path() -> Result<PathBuf, DbError>` : `$LSC_DATA_DIR/leaguestats.db` si la variable
    est posée, sinon `ProjectDirs::from("", "", APP_NAME).data_dir()/leaguestats.db` (Windows :
    `%APPDATA%\LeagueStatsCoach\data\`, Linux : `~/.local/share/leaguestatscoach/`).
- `DbError` (`thiserror`) : `Sqlx`, `Migrate`, `Io`, `NoDataDir`, `Zstd`.
- **Hors ligne** : `rust/.sqlx/` commité ; `SQLX_OFFLINE=true` dans `rust/.cargo/config.toml` (`[env]`) pour
  que `cargo build` n'exige jamais de base. Régénération documentée dans `.claude/rules/rust.md` :
  `cargo sqlx prepare --workspace` avec `DATABASE_URL` pointant une base créée par
  `sqlx database setup --source crates/ls-db/migrations`.
- **CI** (`.github/workflows/rust.yml`, job `lint`) : installer `sqlx-cli` (`taiki-e/install-action`), créer
  la base depuis les migrations, puis `cargo sqlx prepare --workspace --check`. Le job `test` ne change pas.

### 4.3 Schéma (`rust/crates/ls-db/migrations/`)

Conventions : tables au pluriel en `snake_case`, toutes `STRICT` ; clés étrangères `<table>_id` ;
horodatages `<nom>_ms` en `INTEGER` (ms depuis l'époque Unix, UTC) ; booléens `INTEGER CHECK (x IN (0, 1))` ;
postes `TEXT CHECK (role IN ('top','jungle','middle','bottom','support'))`.

**Les données personnelles ne portent pas de clé étrangère vers le référentiel** (`champions`) : le scrape
réécrit le référentiel, et un `ON DELETE CASCADE` y effacerait l'historique. Les identifiants de champions y
sont des `ChampionId` Riot, stables.

`0001_reference.sql` :

| Table | Colonnes (clé) | Origine Python |
|---|---|---|
| `champions` | **`id`**, `slug` UNIQUE, `name`, `title` | `champions` sans `created_at`/`updated_at` (jamais lus par le draft) ; `key` → `slug` |
| `champion_roles` | **`champion_id`, `role`**, `share` | `champion_lanes` |
| `matchups` | **`champion_id`, `enemy_id`, `role`**, `winrate`, `delta1`, `delta2`, `pickrate`, `games` ; `WITHOUT ROWID` | `matchups` sans `id`, `lane` NOT NULL |
| `synergies` | **`champion_id`, `ally_id`, `role`**, mêmes mesures ; `WITHOUT ROWID` | `synergies` |
| `champion_scores` | **`champion_id`, `scope`**, `avg_delta2`, `variance`, `coverage`, `peak_impact`, `volatility`, `target_ratio` (nullables) ; `scope` = poste ou `'all'` | `champion_scores` (`id` → `champion_id`, `lane` → `scope`) |

Clés étrangères du référentiel vers `champions(id)` avec `ON DELETE CASCADE`. Index : ceux dont le Python se
sert pour lire par champion ou adversaire et poste (`matchups(enemy_id, role)`, `synergies(ally_id, role)`) ;
les index par `pickrate` attendent leur consommateur (phase 4).

`0002_personal.sql` :

| Table | Colonnes (clé) | Origine Python |
|---|---|---|
| `accounts` | **`id`**, `puuid` UNIQUE NOT NULL | `puuid` distincts des trois tables |
| `games` | **`id`** (game id Riot), `account_id` → `accounts`, `queue_id`, `created_ms`, `duration_s`, `participant_id`, `captured_ms`, `raw_game` BLOB NOT NULL, `raw_timeline` BLOB, `raw_eog` BLOB | `game_records` ; bruts compressés zstd |
| `predictions` | **`id`**, `account_id` (nullable : extrait anonymisé), `created_ms`, `game_id` (sans clé étrangère : 75 parties jamais enregistrées), `strategy`, `model_version`, `probability`, `outcome` 0/1 nullable, `recommended_champion_id`, `picked_champion_id`, `adherence_gap_pts` | `predictions` |
| `prediction_picks` | **`prediction_id`, `side`, `slot`**, `champion_id`, `role` (nullable : postes inconnus côté ennemi) ; `side` ∈ {`ally`, `enemy`}, `slot` 0 à 4 | Listes CSV `ally_champions`, `ally_lanes`, `enemy_champions`, ordre conservé |
| `rank_snapshots` | **`id`**, `account_id`, `captured_ms`, `queue` ∈ {`RANKED_SOLO_5x5`, `RANKED_FLEX_SR`}, `tier`, `division` nullable, `lp`, `wins`, `losses`, `lp_delta`, `game_id` (sans clé étrangère) | `rank_snapshots` |
| `coaching_goals` | **`id`**, `metric`, `role`, `target`, `origin`, `status`, `reference` (CHECK sur les valeurs de §1), `started_ms`, `acquired_ms` | `coaching_goals` |
| `goal_verdicts` | **`goal_id`, `game_id`**, `value`, `held` 0/1 | `goal_verdicts` ; clés étrangères vers `coaching_goals` et `games` |
| `game_findings` | **`game_id`, `metric`**, `polarity`, `z`, `reference`, `rank` | `game_findings` ; → `games` |
| `game_metrics` | **`game_id`, `participant_id`, `metric`**, `is_player`, `role`, `champion_id`, `value`, `norm_mean`, `norm_sd`, `norm_n`, `z_norm`, `objective_value`, `objective_sd`, `objective_source`, `z_objective`, `grid_version` | `game_metrics` ; → `games` |
| `game_impacts` | `game_id`, `participant_id`, `event_ms`, `event_type`, `delta_p`, `model_version` ; index sur `game_id` | `game_impact` ; → `games` |
| `game_plans` | **`id`**, `champion_id`, `role`, `opponent_id` (0 = plan général, NOT NULL pour que l'unicité tienne), `identity`, `power_spikes`, `prio_1..3` ∈ {`moi`,`lui`,`egal`}, `prio_note`, `wave_plan` (CHECK du Python), `wave_note`, `threats`, `mid_game`, `source`, `updated_ms` ; UNIQUE (`champion_id`, `role`, `opponent_id`) | `game_plans` |
| `pools` | **`id`**, `name` UNIQUE, `role` nullable, `description` | `champion_pools.json` sans `created_by` ni `tags` (constants) |
| `pool_champions` | **`pool_id`, `position`**, `champion_id` ; UNIQUE (`pool_id`, `champion_id`) | ordre de la liste conservé |
| `settings` | **`id`** = 1 (CHECK), `auto_hover`, `auto_accept_queue`, `auto_ban_hover`, `active_pool_id` → `pools` nullable, `motion`, `active_strategy`, `meta_role`, `scrape_tier` | scalaires de `user_prefs.json` ; `active_strategy` sans clé étrangère (« Arbre » est intégré au code) |
| `role_pools` | **`role`**, `pool_id` → `pools` | `pools_by_role` |
| `strategies` | **`name`**, `force`, `duel`, `other`, `synergy`, `mastery`, `search` 0/1 | `strategies` |
| `pool_exclusions` | **`role`, `champion_id`** | `pool_exclusions` |
| `pool_swipes` | **`role`, `champion_id`**, `data_version_ms` | `pool_swipe.passed` et `pool_swipe.version` |
| `model_artifacts` | **`name`, `version`**, `content` (TEXT, JSON valide : `CHECK (json_valid(content))`), `created_ms` ; `name` ∈ {`winprob`, `calibration`} | `data/winprob_model.json` (version = `meta.trained`, date d'entraînement ; l'identifiant `wp-<sha1>` de `src/winprob/model.py:66` dépend de la sérialisation JSON de Python et sera recalculé par la phase 3), `calibration.json` (version = son `MODEL_VERSION`) |

### 4.4 Dépôts minimaux (`ls-db/src/repo/`)

Un module par famille : `reference`, `games`, `predictions`, `ranks`, `coaching`, `plans`, `pools`,
`settings`, `artifacts`. Pour chaque table : une struct de ligne (`#[derive(Debug, Clone, PartialEq,
sqlx::FromRow)]`), `insert_<table>(tx, &[Row])` dans une transaction fournie, `list_<table>(&Db) ->
Vec<Row>` trié par clé. Les bruts de `games` se lisent par `Db::raw_game(id) -> Option<RawGame>` (trois
`String` décompressées). Aucune requête métier : elles arrivent avec leur consommateur.

### 4.5 Importeur (`ls-db/src/legacy/`, binaire `rust/tools/import-legacy`)

- `pub async fn import(src: &LegacySource, dst: &Db, scope: Scope) -> Result<ImportReport, ImportError>` ;
  `LegacySource { db: PathBuf, json_dir: Option<PathBuf>, model: Option<PathBuf> }` ;
  `Scope { reference: bool, personal: bool }`.
- Source ouverte en lecture seule (`SqliteConnectOptions::read_only(true)`, `immutable` non utilisé : le
  Live Coach peut écrire). Si `alembic_version` existe et ne vaut pas `c4e9a1f7b2d3` : refus. Pour chaque
  table lue, les colonnes attendues sont vérifiées (`pragma_table_info`) ; une colonne manquante fait échouer
  avec le nom de la table et de la colonne. `parity.db`, sans `alembic_version` ni `puuid`, passe par ce
  même contrôle.
- La destination doit être vide pour le périmètre importé (sinon refus) ; tout l'import tient dans **une
  transaction** : une erreur n'écrit rien.
- Horodatages : RFC 3339 (`+00:00`, microsecondes facultatives) ou `%Y-%m-%d %H:%M:%S%.f` naïf lu en UTC. Une
  valeur illisible fait échouer l'import avec table, clé et valeur.
- Listes CSV : exactement 5 éléments, sinon échec (aucune ligne réelle n'en a un autre nombre).
- Noms de champions des JSON → `ChampionId` par `champions.slug` de la destination (le référentiel doit y
  être, importé dans la même passe ou déjà scrapé ; sinon refus). Un nom inconnu, un pool désigné par
  `pool_name` ou `pools_by_role` mais absent, un `tags` non vide ou un `created_by` autre que `user` :
  avertissement dans le rapport, valeur ignorée.
- `ImportReport` : par table, lignes lues et écrites ; avertissements ; taille des bruts avant et après
  compression ; durée.
- `import-legacy --db <db.db> [--json-dir <dir>] [--model <winprob_model.json>] [--out <fichier>]
  [--dry-run] [--reference] [--personal]` : sans `--out`, écrit dans `Db::default_path()` ; `--dry-run`
  importe dans un fichier temporaire, imprime le rapport et l'efface. Sortie sans emoji (`[OK]`, `[ALERTE]`,
  `[INFO]`, `[ERREUR]`, `[DATA]`). Sans `--reference` ni `--personal`, les deux.

### 4.6 Données de test

- `rust/crates/ls-db/tests/fixtures/legacy_schema.sql` : DDL (tables et index) des 23 tables de `data/db.db`
  à l'Alembic head, extrait de `sqlite_master` en lecture seule, trié par nom ; aucune ligne de données.
  Commité avec en tête la date et le head Alembic.
- `rust/crates/ls-db/tests/import.rs` : chaque test crée une base source dans un `tempfile` depuis ce DDL, y
  insère des lignes écrites à la main, et des JSON dans un dossier temporaire. Cas couverts, un test chacun :
  1. aller-retour complet : chaque table personnelle relue par `list_*` égale les lignes sources converties ;
  2. les deux formes d'horodatage, avec et sans microsecondes ; une valeur illisible → erreur, destination
     vide ;
  3. prédiction dont le `game_id` n'existe pas dans `game_records` : importée ;
  4. `puuid` répétés → un seul compte par valeur ;
  5. brut de partie de 1 Mo : relu à l'identique après compression ;
  6. nom de champion inconnu dans un pool, `tags` non vide, `pool_name` sans pool → avertissements ;
  7. `calibration.json` absent → aucun artefact `calibration`, pas d'erreur ;
  8. `alembic_version` différent → refus ; colonne attendue absente → refus nommant table et colonne ;
  9. destination non vide → refus ;
  10. référentiel absent de la source et de la destination avec `--personal` seul → refus.
- `rust/crates/ls-db/tests/schema.rs` : migrations appliquées sur une base vide ; violation de chaque
  `CHECK` de poste et d'énumération refusée ; suppression d'un champion qui efface ses `matchups` mais aucune
  ligne personnelle.

### 4.7 Parité du référentiel

- Sonde `reference_tables` dans `scripts/parity/dump.py` : pour chaque table du référentiel de `parity.db`,
  nombre de lignes, et par poste : nombre, somme de `games`, sommes de `winrate`, `delta1`, `delta2`,
  `pickrate`, `share` ou des six scores ; plus les 10 premières et 10 dernières lignes triées par clé.
  Tolérance du cas : `float_abs` 1e-6 sur les sommes (57 k termes, ordre de sommation différent), 1e-9
  sinon (deux cas distincts).
- Sonde `predictions_split` : pour chaque prédiction de `parity.db`, les listes `ally`, `enemy`, `roles`
  telles que le Python les découpe (`src/repositories/predictions.py:181-182`).
- `rust/crates/ls-db/tests/parity.rs` : importe `parity.db` (périmètre référentiel et prédictions) dans une
  base en mémoire, recalcule les mêmes agrégats par `list_*`, compare par `ls-parity`.

## 5. Tâches

| # | Tâche | Pts | Dépend de |
|---|---|---|---|
| 313 | Socle : dépendances, exception `option-ext` dans `deny.toml`, `ls-domain::config` et `Role`, `Db::open`/`open_in_memory`/`default_path`, mode hors ligne `.sqlx/`, étape `sqlx prepare --check` dans `rust.yml`, exception `legacy` et commande `prepare` dans `.claude/rules/rust.md` | 3 | — |
| 314 | Migration `0001_reference.sql`, dépôt `reference`, tests de schéma du référentiel | 3 | 313 |
| 315 | Migration `0002_personal.sql` (parties, prédictions, rangs, coaching, plans), dépôts et compression zstd des bruts, tests de schéma | 5 | 313 |
| 316 | Tables des réglages (pools, préférences, stratégies, exclusions, swipes, artefacts) dans `0002_personal.sql`, dépôts, tests | 3 | 315 |
| 317 | `legacy` : lecture contrôlée de la source, import des tables SQL, `ImportReport` ; `legacy_schema.sql` ; tests 1 à 5, 8 à 10 de §4.6 | 5 | 314, 316 |
| 318 | `legacy` : import des JSON (pools, préférences, modèle, calibration) ; binaire `import-legacy` ; tests 6 et 7 | 3 | 317 |
| 319 | Parité : sondes `reference_tables` et `predictions_split` dans `dump.py`, cas régénérés, `tests/parity.rs` | 3 | 317 |
| 320 | Import à blanc sur `data/db.db` lancé par @pj35, rapport dans `docs/migration/IMPORT_DRY_RUN.md` (lignes par table, avertissements, tailles et ratio zstd, durée) ; clôture : statuts, ADR-005, `TODO.md`, index | 2 | 318, 319 |

## 6. Critères d'acceptation

1. Dans `rust/` : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` et
   `cargo test --workspace` passent, sans `DATABASE_URL` posé.
2. `cargo deny check` passe ; `rust/deny.toml` n'a qu'une exception de licence, `option-ext`.
3. `cargo xtask layers` passe (`ls-db` → `ls-domain` seul ; `ls-parity` en dev-dependency).
4. `cargo sqlx prepare --workspace --check` passe sur une base créée depuis les migrations ; l'étape figure
   dans le job `lint` de `rust.yml`.
5. `rg -n "format!" rust/crates/ls-db/src` ne trouve aucune construction de requête ; `rg -n
   "sqlx::query(_as)?\(" rust/crates/ls-db/src` ne trouve d'appels qu'à `legacy/`.
6. `sqlite3 <base créée> "SELECT name, strict FROM pragma_table_list WHERE schema='main' AND name NOT LIKE
   'sqlite_%' AND name <> '_sqlx_migrations'"` : toutes les tables à `strict = 1`.
7. `cargo test -p ls-db --test import` passe avec les 10 cas de §4.6 ; `cargo test -p ls-db --test schema`
   passe.
8. `cargo test -p ls-db --test parity` passe ; changer une valeur `output` d'un cas `reference_tables` le
   fait échouer avec le chemin JSON de l'écart.
9. `docs/migration/IMPORT_DRY_RUN.md` montre, pour chaque table personnelle de §1, autant de lignes écrites
   que lues, les 15 pools et les 12 clés de préférences repris, et zéro avertissement non expliqué.
10. `git diff master -- src tests/conftest.py` vide : le Python reste gelé ; `python -m pytest tests/ -v`
    reste vert.
11. `.claude/rules/rust.md` documente l'exception `legacy` et la régénération de `.sqlx/`.
12. Statut de cette spec, `docs/specs/README.md`, `TODO.md` et ADR-005 à jour. Pas d'entrée `CHANGELOG.md` :
    rien de visible pour l'utilisateur.

**Vérification de bout en bout** : sur le PC de @pj35,
`cargo run -p import-legacy -- --db ../data/db.db --json-dir .. --model ../data/winprob_model.json --dry-run`
depuis `rust/`, puis le même import vers un fichier, relu par `sqlite3` : comptes par table égaux à ceux de
§1, `SELECT count(*) FROM accounts` = 3, `SELECT count(*) FROM prediction_picks` = 469 × 10.

## 7. Hors périmètre

- ❌ Suivi du scrape (`parsing_sessions`, `parsing_progress`), `db_meta`, `pool_ban_recommendations` : phases
  2 et 4, avec leur consommateur.
- ❌ `crawl.db` (`crawl_*`, identifiants de joueurs tiers) : phase 3.
- ❌ Requêtes métier (matchups d'un champion, prédictions d'un compte…) : chaque phase écrit les siennes.
- ❌ Recalcul des tables de coaching dérivées par le modèle Rust : possible plus tard depuis `games`.
- ❌ Import définitif et abandon des JSON du Python : phase 7. Cette phase ne fait qu'un import à blanc.
- ❌ Cache DDragon (`data/client_assets/`) : recréable, phase 6.
- ❌ Mesure de fluidité : rien d'interactif ne change en phase 1 ; la durée de l'import est rapportée,
  sans comparaison avec `BASELINE.md`.
