# SPEC-63 — Migration Rust, phase 2 : `ls-scrape`, scrape Lolalytics par GET vers la base Rust

**Statut** : ✅ Close le 2026-12-27 à la bascule, sans le scrape croisé (tâche 328) : le scraper Python ne tourne plus ; quatre
scrapes Rust réels sans page en échec ([BASCULE.md](../migration/BASCULE.md)). Implémentée le 2026-12-10 (tâches 321 à 327), arbitrages validés par @pj35 le 2026-12-09
(§2). 329 tombe : `build-team` répond en GET
(321). Écarts : `reqwest` 0.13 en `rustls` (la feature `rustls-tls` n'existe plus), licences ISC, MIT-0
et CDLA-Permissive-2.0 ajoutées ; chaque poste retenu, défaut compris, relu avec `lane` (page sans `lane`
non comparable, 321) ; lignes d'un adversaire ou allié absent de DDragon écartées et journalisées, sans
changer le statut ; `ls-update` ajouté à la table de `cargo xtask layers`.

**Origine** : @pj35, 2026-12-09 — phase 2 de l'[ADR-005](../adr/ADR-005-migration-rust.md) : « `ls-scrape` :
pipeline complet vers la base Rust ; parité sur les données d'un même patch ».

**Effort** : ~4 jours, 8 tâches (§5, 27 pts), plus une tâche de repli conditionnelle (5 pts).

---

## 1. Constat

Mesuré le 2026-12-09 sur `5595d25`.

- **`ls-scrape`** est vide : `rust/crates/ls-scrape/src/lib.rs` n'a que sa doc de module ; dépendances
  `ls-domain`, `ls-db`. `ls-domain` fournit déjà `Role`, `ChampionId` et `normalize_for_url`
  (`champion_name.rs`, `MonkeyKing` → `wukong`, validé par la sonde `champion_names`). `ls-db` a les tables
  `champions`, `champion_roles`, `matchups`, `synergies` (`migrations/0001_reference.sql`) et leurs
  `insert_*`/`list_*` (`src/repo/reference.rs`).
- **Pipeline Python** (`src/pipeline.py:243`, `run_pipeline`) : sauvegarde de la base, verrou fichier,
  champions par DDragon (`src/repositories/champions.py:100`, `name` = `key` DDragon), découverte des
  postes par GET et regex (`src/lane_discovery.py:33`, part > 5 %, repli sur le poste le plus joué), scrape
  Selenium d'une page par (champion, poste) (`src/multilane.py:53`), contrôle de complétude
  (`src/data_quality.py:96`), réparation, puis recalculs (scores, bans, shrink K, ordre de pick, indices
  de poste), `db_meta`, notifications (toast Windows, webhook Discord).
- **Règle « un adversaire par ligne »** (`src/parser.py:28`, `_one_per_opponent`) : pour un champion à un
  poste, l'adversaire du même poste l'emporte ; sinon la ligne au plus grand nombre de parties parmi les
  autres postes (comparaison stricte, premier rencontré dans l'ordre top → support). Les synergies
  n'ont pas de ligne directe (4 lignes, `range(2, 6)`).
- **Seuil de pickrate** : le carrousel s'arrête au premier adversaire sous 0,5 % mais garde tout le lot
  affiché. Dans `data/db.db` (scrape du 2026-11-25) : 2 491 matchups sur 57 153 et 1 925 synergies sur
  49 383 sont sous 0,5 % (minimum 0,1 et 0,09).
- **État Qwik de la page de build** (GET du 2026-12-09, Malphite, `lane=top`, 746 417 octets, 0,32 s) :
  - `enemy_h` = `["id", "wr", "d1", "d2", "pr", "n"]` : les en-têtes des lignes de `enemy.<poste>` ;
  - `nav.lanes` = `{"top": 85.4, "jungle": 6.2, "middle": 6.8, "bottom": 0.2, "support": 1.5}` : les mêmes
    valeurs que la regex de `lane_discovery.py` sur le même HTML ;
  - `header.defaultLane`, `header.lane`, `header.cid` (54), `header.n` (31 169 parties).
  La découverte des postes et les matchups tiennent donc dans la même page.
- **Synergies** : absentes de l'état Qwik (SPIKE_LOLALYTICS.md). Le module `build/q-CAHr5b0d.js` construit
  l'appel `https://${api}.lolalytics.com/mega/?ep=${ep}&v=${v}&patch=…&c=…&lane=…&tier=…&queue=…&region=…`,
  avec `ep` ∈ {`build-team`, `build-itemset`, `build-earlyset`} ; la page cite `https://a1.lolalytics.com/mega/`.
  L'appel lui-même n'a pas été fait (refusé par le mode auto de la session) : la tâche 321 le mesure.
- **Bug Python** (SPIKE_LOLALYTICS.md) : Wukong n'est jamais enregistré comme adversaire (0 ligne
  `enemy = 62`), le slug `wukong` étant cherché par nom. Le Rust lit l'`id` Riot. Corrigé côté Python le
  2026-12-09 (`a8a41de`, avant la rédaction de cette spec) : le scrape croisé (328) doit donc trouver
  Wukong des deux côtés, ce qui contredit la fin du critère 9 et le §7 (à trancher par @pj35 à la clôture).
- **Tables de suivi** : `parsing_sessions` et `parsing_progress` n'ont aucun lecteur dans `src/` (grep). La
  fraîcheur se lit dans `db_meta` (`last_scrape_lanes` par `src/client/donnees.py:216`).
- **Durée** : scrape Python complet 109 à 163 min (`TODO.md`, 3.5), jamais chronométré seul
  (BASELINE.md).

## 2. Objectif et arbitrages

Remplir la base Rust (référentiel : champions, postes, matchups, synergies) par un scrape HTTP sans
navigateur, prouvé équivalent au scrape Python sur des données du même jour.

| Sujet | Décision |
|---|---|
| Source des synergies | **Validé (@pj35, 2026-12-09)** : API `mega/?ep=build-team`, après une mesure lancée par @pj35 (tâche 321) |
| Si la mesure échoue | **Validé (@pj35, 2026-12-09)** : repli headless `chromiumoxide` (clic sur l'onglet), tâche 329 conditionnelle ; le reste de la spec ne change pas |
| Parité | **Validé (@pj35, 2026-12-09)** : sondes sur les fonctions pures Python et pages enregistrées en fixtures, puis scrape Python et Rust le même jour, comparés par un script |
| Seuils de la comparaison croisée | **Validé (@pj35, 2026-12-09)** : ≥ 98 % des paires Python (pickrate ≥ 0,5, hors Wukong) présentes côté Rust ; écart absolu médian de winrate ≤ 0,5 pt. Le scrape Python dure ~2 h et Lolalytics se met à jour pendant ce temps |
| Périmètre du pipeline | **Validé (@pj35, 2026-12-09)** : scrape seul (champions DDragon, postes, matchups, synergies), complétude avant écriture, nouvelles tentatives par requête, table `scrape_runs`. Écriture en une transaction : ni sauvegarde ni verrou. Recalculs en phases 3 et 4 ; pas de notifications ; pas de scrape restreint à un pool |
| Seuil de pickrate | **Validé (@pj35, 2026-12-09)** : le Rust ne garde que pickrate ≥ 0,5 %, filtre appliqué à chaque poste adverse avant la règle « un adversaire par ligne » ; la parité se compare sur ces lignes |
| Débit | **Validé (@pj35, 2026-12-09)** : 4 requêtes en parallèle, 250 ms d'attente avant chaque requête |
| Point d'entrée | **Validé (@pj35, 2026-12-09)** : binaire `ls-update` ; la bibliothèque émet des événements de progression et lit un drapeau d'arrêt, pour l'écran Données de la phase 6 |
| `champions.name` | **Décidé ici** : `id` DDragon (`MonkeyKing`), comme le Python et l'importeur ; le nom d'affichage attend la phase 6 |

## 3. Approches considérées

**Écriture en base.**

| Approche | Pour | Contre |
|---|---|---|
| **A. Tout en mémoire, complétude, puis une transaction** (retenue) | Une erreur ou un arrêt n'écrit rien : ni sauvegarde ni restauration ; deux runs simultanés ne se corrompent pas (le dernier remplace) | ~110 k lignes en mémoire (quelques Mo) |
| B. Écriture au fil de l'eau, comme le Python | Mémoire minimale | Exige sauvegarde, verrou et restauration : l'incident du 2026-06-01 (40 753 → 16 179 matchups) venait de là |
| C. Base de travail puis échange de fichiers | Isolation totale | Échange de fichier sous Windows avec le client ouvert ; données personnelles dans le même fichier |

**Accès réseau dans les tests.** Un trait `Source` (DDragon, page de build, coéquipiers) a une
implémentation HTTP et une implémentation de test qui lit des fixtures. Écarté : un serveur HTTP local dans
les tests (plus de code, aucun gain de couverture du décodage).

**Décodage HTML.** Le bloc `<script type="qwik/json">` se découpe par recherche de chaîne, puis
`serde_json`. Écarté : le crate `scraper` prévu par l'ADR-005, inutile pour un seul bloc.

## 4. Détail

### 4.1 Tâche 321 — mesure de l'API des coéquipiers (lancée par @pj35)

Étendre `rust/tools/spike-lolalytics` d'une option `--team` : charger la page de build en headless,
cliquer sur l'onglet « Common Teammates » (XPath du Python, `xpath_config.SYNERGIES_BUTTON_XPATH`), écouter
le domaine `Network`, relever l'URL complète de la requête `ep=build-team` (tous ses paramètres, dont `v`,
`queue`, `region`), son statut et son JSON ; lire le carrousel des synergies dans le DOM et compter les
valeurs retrouvées dans le JSON (comme la preuve 1 du spike). Seconde vérification : le GET sans `lane`
donne-t-il le même état Qwik (`enemy`, `nav.lanes`) que le GET avec `lane=<defaultLane>` ?

Livrables :
- section « Synergies (phase 2) » dans `docs/migration/SPIKE_LOLALYTICS.md` : URL, forme du JSON (chemin
  des lignes, en-têtes, référence au champion par `id`), concordance avec le DOM, temps par appel, verdict ;
- fixtures dans `rust/crates/ls-scrape/tests/fixtures/` : `malphite_top.html` réduit au seul bloc
  `qwik/json` enveloppé d'un `<html>` minimal, `malphite_top_team.json` brut, `ddragon_champion.json`
  réduit à 3 champions (Malphite, Jayce, MonkeyKing) ; en tête de `README.md` du dossier : date, URL, tier.

**Échec** (statut ≠ 200, JSON sans les 6 valeurs, blocage) : verdict consigné, tâche 324 remplacée par 329.

### 4.2 Constantes (`rust/crates/ls-domain/src/config.rs`)

| Constante | Valeur | Origine |
|---|---|---|
| `LOLALYTICS_WINDOW` | `"14"` | `config.CURRENT_PATCH` (fenêtre de 14 jours) |
| `DEFAULT_SCRAPE_TIER` | `"master_plus"` | `config.LOLALYTICS_TIER` ; `settings.scrape_tier` prime s'il existe |
| `SCRAPE_USER_AGENT` | UA Chrome 131 du spike | SPIKE_LOLALYTICS.md, preuve 2 |
| `SCRAPE_CONCURRENCY` | `4` | @pj35, 2026-12-09 |
| `SCRAPE_REQUEST_DELAY_MS` | `250` | @pj35, 2026-12-09 |
| `SCRAPE_TIMEOUT_S` | `20` | `LANE_DISCOVERY_TIMEOUT` |
| `SCRAPE_ATTEMPTS` | `3` | `stop_after_attempt(3)` de `lane_discovery.py` |
| `SCRAPE_BACKOFF_MIN_S`, `SCRAPE_BACKOFF_MAX_S` | `2`, `10` | `wait_exponential(min=2, max=10)` |
| `LANE_SHARE_THRESHOLD` | `5.0` | `LANE_PICKRATE_THRESHOLD` (SPEC-09 E2) |
| `MIN_PICKRATE` | `0.5` | `analysis_config.MIN_PICKRATE` |
| `MIN_TOTAL_MATCHUPS`, `MIN_TOTAL_SYNERGIES` | `20_000`, `15_000` | `data_quality_config` |
| `MIN_MATCHUPS_PER_CHAMPION`, `MIN_SYNERGIES_PER_CHAMPION` | `75`, `50` | `data_quality_config` |
| `MAX_INCOMPLETE_CHAMPIONS_RATIO` | `0.05` | `data_quality_config` |
| `DDRAGON_BASE_URL`, `LOLALYTICS_BASE_URL`, `LOLALYTICS_API_URL` | URL de base | `champions.py:106`, spike, tâche 321 |

### 4.3 Dépendances (`rust/Cargo.toml`)

- `reqwest` (dernière stable, `default-features = false`, features `rustls-tls`, `gzip`) ; `futures`
  (déjà dans le `Cargo.lock` par le spike) pour `buffer_unordered` ; `serde` (`derive`), `serde_json`.
- `cargo deny check` doit passer : une licence nouvelle n'entre dans `deny.toml` que si elle est
  permissive (CDLA-Permissive-2.0 de `webpki-roots`, par exemple), signalée dans le commit. Pas de
  `scraper`, pas de `chromiumoxide` hors tâche 329.

### 4.4 Décodage (`ls-scrape/src/qwik.rs`, `ls-scrape/src/team.rs`, `ls-scrape/src/ddragon.rs`)

```rust
pub struct BuildPage {
    pub champion_id: ChampionId,       // header.cid
    pub lane: Role,                    // header.lane
    pub default_lane: Role,            // header.defaultLane
    pub lane_shares: Vec<(Role, f64)>, // nav.lanes, les 5 postes
    pub enemies: [Vec<Stat>; 5],       // enemy.<poste>, ordre Role::ALL
}
pub struct Stat { pub id: ChampionId, pub winrate: f64, pub delta1: f64, pub delta2: f64, pub pickrate: f64, pub games: i64 }

pub fn parse_build_page(html: &str) -> Result<BuildPage, ScrapeError>;
pub fn parse_team(json: &str) -> Result<[Vec<Stat>; 5], ScrapeError>; // forme fixée par la tâche 321
pub fn parse_ddragon(json: &str) -> Result<Vec<ChampionRow>, ScrapeError>; // id = key numérique, slug = name = id DDragon
```

- Références Qwik : une chaîne `[0-9a-z]+` est un index base 36 dans `objs`, résolu récursivement ; l'objet
  de page est le premier qui porte `enemy` et `enemy_h`. Les colonnes se lisent par leur nom dans
  `enemy_h` (`id`, `wr`, `d1`, `d2`, `pr`, `n`) : une colonne absente → `ScrapeError::Decode` qui la nomme.
- `ls-scrape/src/rules.rs`, fonctions pures, portées du Python :
  - `select_lanes(shares: &[(Role, f64)], threshold: f64) -> Vec<Role>` : part > seuil, triées par part
    décroissante ; aucune → le poste le plus joué ;
  - `one_per_opponent(direct: &[Stat], indirect: &[Stat]) -> Vec<Stat>` : `_one_per_opponent` à l'identique
    (ordre de sortie compris : insertion dans un dictionnaire Python, puis mise à jour par `direct`) ;
  - `matchups_for(page: &BuildPage, min_pickrate: f64) -> Vec<Stat>` : filtre ≥ seuil sur chaque poste
    adverse, puis `one_per_opponent(enemies[lane], autres postes dans l'ordre Role::ALL)` ;
  - `synergies_for(team, min_pickrate)` : même filtre, `one_per_opponent(&[], tous les postes)` ;
  - `grade_completeness(champions, matchup_counts, synergy_counts) -> Completeness { blocking: Vec<String>,
    warnings: Vec<String>, incomplete: Vec<ChampionId> }` : `check_completeness` à l'identique (totaux
    bloquants, champions à 0 ou sous le seuil, bloquant au-delà du ratio, avertissement en deçà).

### 4.5 Source et orchestrateur (`ls-scrape/src/source.rs`, `ls-scrape/src/run.rs`)

```rust
pub trait Source: Sync {
    async fn ddragon(&self) -> Result<String, ScrapeError>;
    async fn build_page(&self, slug: &str, lane: Option<Role>, tier: &str) -> Result<String, ScrapeError>;
    async fn team(&self, slug: &str, lane: Role, tier: &str) -> Result<String, ScrapeError>;
}
pub struct HttpSource { client: reqwest::Client } // UA, délai d'attente, gzip ; 250 ms puis requête ; 3 essais, attente exponentielle

pub enum ScrapeEvent { Step(&'static str), Plan { pages: usize }, Page { champion: ChampionId, lane: Role, ok: bool } }

pub async fn run(db: &Db, source: &impl Source, tier: &str, thresholds: &Thresholds,
                 progress: &(dyn Fn(ScrapeEvent) + Sync), stop: &AtomicBool) -> Result<ScrapeRunRow, ScrapeError>;
```

Déroulé de `run` :
1. DDragon : versions puis `champion.json` (comme `champions.py:100`) → champions.
2. Pour chaque champion, `build_page(slug, None)` (slug = `normalize_for_url(slug DDragon)`), 4 en
   parallèle : parts par poste, postes retenus (`select_lanes`), matchups du poste par défaut. Si la tâche
   321 montre que la page sans `lane` diffère de `lane=<defaultLane>`, le poste par défaut se relit avec
   `lane`.
3. `build_page(slug, Some(lane))` pour chaque autre poste retenu ; `team(slug, lane)` pour chaque poste
   retenu.
4. `stop` lu avant chaque requête : posé → `ScrapeError::Stopped`, rien d'écrit au référentiel.
5. Une page en échec après 3 essais laisse son (champion, poste) vide : la complétude le note.
6. `grade_completeness` en mémoire. Bloquant → rien d'écrit au référentiel, statut `failed`. Sinon une
   transaction : `ls_db::repo::reference::replace_scraped(tx, &champions, &roles, &matchups, &synergies)`
   (upsert des champions, suppression des champions absents de DDragon, vidage puis insertion des postes,
   matchups et synergies), statut `ok` ou `partial` (avertissements).
7. Dans tous les cas, une ligne `scrape_runs` (transaction à part) ; `run` la renvoie.

`champion_scores` n'est pas recalculé (phase 3) ; ses lignes restent, sauf celles des champions supprimés
(cascade).

### 4.6 Suivi (`rust/crates/ls-db/migrations/0003_scrape_runs.sql`, `ls-db/src/repo/scrape_runs.rs`)

| Colonne | Type |
|---|---|
| `id` | `INTEGER PRIMARY KEY` |
| `started_ms`, `finished_ms` | `INTEGER NOT NULL` |
| `status` | `TEXT NOT NULL CHECK (status IN ('ok', 'partial', 'failed'))` |
| `window`, `tier` | `TEXT NOT NULL` |
| `pages_ok`, `pages_failed`, `matchups`, `synergies` | `INTEGER NOT NULL` |
| `lanes` | `TEXT NOT NULL CHECK (json_valid(lanes))` : par poste `success`, `failed`, `total`, `duration_s` (forme de `db_meta.last_scrape_lanes`) |
| `warnings` | `TEXT NOT NULL CHECK (json_valid(warnings))` : tableau de chaînes |
| `error` | `TEXT` |

Table `STRICT`. Dépôt : `insert_scrape_run(tx, &ScrapeRunRow)`, `list_scrape_runs(&Db)`,
`replace_scraped` (§4.5). Cache `.sqlx/` régénéré (`.claude/rules/rust.md`).

### 4.7 Binaire (`rust/tools/ls-update/`)

`ls-update [--out <fichier.db>] [--tier <tier>]` : sans `--out`, `Db::default_path()` ; tier : option,
sinon `settings.scrape_tier`, sinon `DEFAULT_SCRAPE_TIER`. Progression sur la console sans emoji
(`[INFO] 120/670 pages`), `Ctrl+C` pose le drapeau d'arrêt (`tokio::signal::ctrl_c`), bilan final : statut,
pages, matchups, synergies, avertissements, durée. Code de sortie 0 pour `ok` et `partial`, 1 sinon.

### 4.8 Tests

- `ls-scrape/tests/decode.rs` : `parse_build_page` sur la fixture (166 adversaires top pour Malphite le
  2026-12-09, ou le compte du jour de la fixture), parts des 5 postes ; cas synthétiques : référence
  base 36 imbriquée, colonnes dans un autre ordre dans `enemy_h`, colonne manquante → erreur nommée, bloc
  `qwik/json` absent → erreur ; `parse_team` sur sa fixture ; `parse_ddragon` (MonkeyKing → id 62).
- `ls-scrape/tests/rules.rs` : filtre avant la règle (un adversaire direct sous 0,5 % cède à une ligne
  indirecte), égalité de parties (premier rencontré gardé), `select_lanes` sans poste au-dessus du seuil.
- `ls-scrape/tests/run.rs`, `Source` de test sur les fixtures, base en mémoire :
  1. run complet : référentiel écrit, `scrape_runs` `ok` (seuils de complétude abaissés par un paramètre
     de test, la fixture n'ayant que 3 champions) ;
  2. une page en échec → `partial`, les autres écrites ;
  3. complétude bloquante → référentiel antérieur intact, `scrape_runs` `failed` ;
  4. `stop` posé avant la deuxième requête → `Stopped`, référentiel intact ;
  5. Wukong présent comme adversaire dans `matchups` ;
  6. champion absent de DDragon supprimé avec ses matchups, `champion_scores` des autres intact.
  `grade_completeness` et `run` prennent leurs seuils en argument (struct `Thresholds`, `Default` = les
  constantes de §4.2) : les tests passent des seuils abaissés, aucune constante n'est modifiée.

### 4.9 Parité

- **Sondes** dans `scripts/parity/dump.py`, entrées construites depuis `parity.db` :
  - `one_per_opponent` : pour 20 couples (champion, poste) de `matchups`, des listes `direct` et `indirect`
    synthétisées en répartissant les lignes sur les postes adverses par `champion_roles`, plus 5 cas
    limites (égalité de parties, doublon direct et indirect, listes vides) ; sortie de `_one_per_opponent` ;
  - `select_lanes` : `champion_roles` de chaque champion de `parity.db`, plus distributions dégénérées ;
  - `completeness` : `check_completeness` sur `parity.db` et sur 3 copies en mémoire (matchups d'un
    champion supprimés, de 10 % des champions, total sous le seuil) ; sortie : `passed`, nombre de messages
    bloquants et d'avertissements, champions incomplets triés par `id`.
- `ls-scrape/tests/parity.rs` compare par `ls-parity` (entiers et listes à l'identique).
- **Scrape croisé** (tâche 328, lancé par @pj35) : scrape Python habituel (`python scripts/update_all.py`)
  puis `cargo run --release -p ls-update -- --out <tmp>/rust.db` dans la foulée ;
  `scripts/parity/compare_scrape.py --python data/db.db --rust <tmp>/rust.db` (lecture seule, `sqlite3`) :
  champions et postes de chaque côté, paires (champion, adversaire, poste) présentes des deux côtés ou d'un
  seul (côté Python : pickrate ≥ 0,5, Wukong compté à part), écarts absolus médians et p90 de `winrate`,
  `delta1`, `delta2`, `pickrate`, rapport médian des `games`, même chose pour les synergies, durées des deux
  scrapes (journal Python, `scrape_runs` Rust). Rapport dans `docs/migration/SCRAPE_PARITY.md`.

## 5. Tâches

| # | Tâche | Pts | Dépend de |
|---|---|---|---|
| 321 | Mesure de l'API des coéquipiers et de la page sans `lane` : option `--team` du spike, lancée par @pj35, section de SPIKE_LOLALYTICS.md, fixtures | 3 | — |
| 322 | Socle : dépendances, constantes de §4.2, `Source` et `HttpSource` (débit, essais), `parse_ddragon`, erreurs | 3 | — |
| 323 | Décodage Qwik et règles (`parse_build_page`, `select_lanes`, `one_per_opponent`, `matchups_for`, `grade_completeness`), `tests/decode.rs` et `tests/rules.rs` | 5 | 321, 322 |
| 324 | Synergies par l'API : `HttpSource::team`, `parse_team`, `synergies_for`, tests | 3 | 321, 323 |
| 325 | Orchestrateur `run`, migration `0003_scrape_runs.sql`, `replace_scraped` et dépôt `scrape_runs`, `.sqlx/`, `tests/run.rs` | 5 | 323, 324 |
| 326 | Binaire `ls-update` (options, progression console, `Ctrl+C`, code de sortie) | 2 | 325 |
| 327 | Parité : sondes `one_per_opponent`, `select_lanes`, `completeness`, cas régénérés, `tests/parity.rs` | 3 | 323 |
| 328 | Scrape croisé par @pj35 : `compare_scrape.py`, `docs/migration/SCRAPE_PARITY.md` ; clôture : statuts, ADR-005, BASELINE.md (durée du scrape), `TODO.md`, index | 3 | 326, 327 |
| 329 | **Conditionnelle** (si 321 échoue, remplace 324) : synergies en headless `chromiumoxide`, clic sur l'onglet et lecture de l'état ou du DOM, une page par (champion, poste) | 5 | 321, 323 |

## 6. Critères d'acceptation

1. Dans `rust/` : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` et
   `cargo test --workspace` passent sous Windows et Linux, sans réseau ni `DATABASE_URL`.
2. `cargo deny check` et `cargo xtask layers` passent ; `ls-scrape` ne dépend que de `ls-domain` et `ls-db`.
3. `cargo sqlx prepare --workspace --check -- --all-targets` passe ; `0003_scrape_runs.sql` crée une table
   `STRICT`.
4. `rg -n "sqlx::query" rust/crates/ls-scrape` ne trouve rien : le SQL reste dans `ls-db`.
5. `rg -n "chromiumoxide|scraper" rust/crates/ls-scrape/Cargo.toml` ne trouve rien (sauf si 329 a remplacé
   324 : `chromiumoxide` seul, et la spec dit pourquoi).
6. `cargo test -p ls-scrape` passe avec les tests de §4.8, dont les 6 cas de `tests/run.rs`.
7. `cargo test -p ls-scrape --test parity` passe ; changer une valeur `output` d'un cas `one_per_opponent`
   le fait échouer avec le chemin JSON de l'écart.
8. `docs/migration/SPIKE_LOLALYTICS.md` a sa section « Synergies (phase 2) » avec verdict.
9. `docs/migration/SCRAPE_PARITY.md` montre, sur un scrape du même jour, les seuils de §2 tenus, l'absence de Wukong côté Python seulement, et la durée des deux scrapes.
10. `git diff master -- src tests/conftest.py` vide ; `python -m pytest tests/ -v` reste vert.
11. Statut de cette spec, `docs/specs/README.md`, `TODO.md`, ADR-005 et BASELINE.md à jour. Pas d'entrée
    `CHANGELOG.md` : rien de visible pour l'utilisateur.

**Vérification de bout en bout** : sur le PC de @pj35, depuis `rust/`,
`cargo run --release -p ls-update -- --out %TEMP%\lsc-scrape.db`, puis
`sqlite3 %TEMP%\lsc-scrape.db "SELECT status, matchups, synergies, finished_ms - started_ms FROM scrape_runs"` :
statut `ok`, plus de 20 000 matchups et 15 000 synergies, et `SELECT count(*) FROM matchups WHERE enemy_id = 62`
non nul.

## 7. Hors périmètre

- ❌ Recalculs après scrape (`champion_scores`, bans de pool, shrink K, ordre de pick, indices de poste) :
  phases 3 et 4, chacun ajouté au pipeline avec son calcul.
- ❌ Sauvegarde et verrou : l'écriture en une transaction les rend inutiles (§3).
- ❌ Notifications (toast, Discord) et scrape restreint à un pool : abandonnés (@pj35, 2026-12-09).
- ❌ `parsing_sessions`, `parsing_progress` : aucun lecteur ; `scrape_runs` les remplace avec `db_meta`.
- ❌ Crawl `winprob` (`crawl.db`, API Riot) : phase 3.
- ❌ Builds OneTricks (`src/draft/loadout.py`), lus en draft : phase 4.
- ❌ Correction du bug Wukong côté Python : il ne gêne pas l'usage (ADR-005) ; consigné dans SCRAPE_PARITY.md.
- ❌ Écran Données : phase 6, branché sur `ScrapeEvent` et le drapeau d'arrêt.
