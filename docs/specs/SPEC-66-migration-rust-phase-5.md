# SPEC-66 — Migration Rust, phase 5 : `ls-lcu` et `ls-live` (client LCU, boucle du Live Coach)

**Statut** : ✅ Close le 2026-12-27 à la bascule : code livré le 2026-12-12 (350 à 358, écarts en §8), boucle éprouvée
sur 32 parties réelles avec l'application ([BASCULE.md](../migration/BASCULE.md)). Les ~10 parties à enregistrer pour le rejeu ne l'ont
pas été : le rejeu reste sur deux enregistrements synthétiques. Rédigée
le 2026-12-11, arbitrages validés par @pj35 le 2026-12-11 (§2).

**Origine** : @pj35, 2026-12-11 — « Migration Rust Phases 3 à 7, dans des specs séparées » ; phase 5 de
l'[ADR-005](../adr/ADR-005-migration-rust.md) : « `ls-lcu` : client LCU, boucle du Live Coach ; parité sur
événements enregistrés ».

**Effort** : ~7 jours, 9 tâches (§5, 37 pts).

---

## 1. Constat

Mesuré le 2026-12-11 sur `7612efb`.

- **Client LCU Python** : `src/lcu_client.py` (542 lignes) trouve les identifiants par le `lockfile`
  (`lcu_client.py:101`, chemins Windows en dur, `:106`) puis par `psutil` ; `verify = False` (`:48`, `:74`) :
  aucun certificat vérifié. `src/lcu_match_history.py` (200) lit l'historique. Le client ouvre en plus un
  WebSocket (`src/client/lcu_events.py`, abonnement `[5, "OnJsonApiEvent"]`) et un proxy
  (`lcu_proxy.py`). La Live Client API (`https://127.0.0.1:2999/liveclientdata/allgamedata`,
  `src/winprob/live.py:20`) sert la win chance en partie.
- **Boucle** : `src/draft_monitor.py` (502 lignes, `DraftMonitor`) interroge le client toutes les
  `POLL_INTERVAL` = 1,0 s (`config_constants.py:301`) et orchestre `draft/lifecycle.py`,
  `phase_tracker.py`, `tick_timer.py` (tours lents > `TICK_SLOW_S` = 3 s journalisés), `automation.py`,
  `ban_advice.py`, `loadout_import.py` + `loadout_lcu.py`, `outcome_tracker.py`, `reality_check.py`,
  `coaching/capture.py` + `post_game_watcher.py`, `winprob/crawl.py` (`Crawler`, fil à part, son propre
  client LCU) et `winprob/scout.py` (`ThreadPoolExecutor`).
- **Couches** (`rust/xtask/src/main.rs:11`) : `ls-lcu` → `ls-domain` seul ; aucun crate de produit ne voit
  à la fois `ls-lcu` et `ls-draft`, sauf `ls-app`.
- **Coût des tours** (BASELINE.md, tours lents) : `crawler_seed` médiane 5,5 s, max 1 024,5 s ;
  `post_game` 4,7 s, max 86,5 s ; `analyze` 4,3 s ; `draft` 3,5 s. Le crawl et l'après-partie bloquent le
  même fil que la draft.
- **Aucun enregistrement d'événements LCU** n'existe (`rg -l "record" scripts/parity` vide).

## 2. Objectif et arbitrages

Faire tourner le Live Coach complet en Rust (draft, survol, build, après-partie, crawl, éclaireur) contre
le vrai client LoL, sans interface, avec des décisions égales au Python sur des parties enregistrées.

| Sujet | Décision |
|---|---|
| Où vit la boucle | **Validé (@pj35, 2026-12-11)** : nouveau crate `ls-live` (→ `ls-domain`, `ls-db`, `ls-model`, `ls-draft`, `ls-lcu`, `ls-scrape` pour OneTricks) ; `ls-app` ne fait que le brancher. ADR-005 amendé |
| Corpus de parité | **Validé (@pj35, 2026-12-11)** : enregistreur Python lancé par @pj35 sur ~10 parties réelles (champ select → fin), anonymisé ; complété de séquences synthétiques pour les cas limites |
| Tâches longues | **Validé (@pj35, 2026-12-11)** : crawl, éclaireur et capture dans des tâches `tokio` séparées de la draft (fin du blocage mesuré ci-dessus) ; la draft garde un tour d'1 s |
| Rythme de la draft | **Validé (@pj35, 2026-12-11)** : interrogation toutes les 1 s comme le Python (parité tour à tour) ; le WebSocket ne sert qu'à l'interface (phase 6) |
| Certificat | **Validé (@pj35, 2026-12-11)** : `riotgames.pem` (racine publique de Riot) épinglé par `rustls`, comme l'ADR ; pas d'option pour le désactiver |
| Linux | **Décidé ici** : `ls-lcu` compile et se teste sous Linux ; la découverte renvoie « client absent » (pas de LoL), la boucle attend sans erreur |
| Best-effort | **Décidé ici** : chaque étape d'un tour renvoie `Result`, journalisée et oubliée ; un `panic` dans une tâche est rattrapé (`JoinHandle`) et la tâche relancée |

## 3. Approches considérées

| Approche | Pour | Contre |
|---|---|---|
| **A. Boucle `tokio` + trait `Lcu`** (HTTP réel ou rejeu de fichier), sorties par un canal d'`Event` (retenue) | Rejeu déterministe, aucune dépendance à Tauri, tests sans client | Un trait de plus |
| B. Port du `DraftMonitor` avec fils système | Calque du Python | Fils et verrous partagés ; rejeu difficile |
| C. Boucle dans `ls-app` | Pas de crate en plus | Testable seulement avec Tauri (écarté au §2) |

## 4. Détail

### 4.1 `ls-lcu` (`rust/crates/ls-lcu/src/`)

- `discover.rs` : `fn credentials() -> Option<Credentials>` ; `lockfile` des chemins Windows connus
  (`directories`, `%LOCALAPPDATA%`), puis ligne de commande de `LeagueClientUx` (`sysinfo`) ;
  `#[cfg(unix)]` : `None`. Test sur les deux OS avec un `lockfile` de test.
- `http.rs` : `LcuClient` (`reqwest`, `rustls`, racine `riotgames.pem` embarquée par `include_bytes!`, auth
  basique `riot:<password>`), méthodes du Python : `gameflow_session`, `champ_select_session`,
  `assigned_positions`, `ready_check`, `accept_ready_check`, `hover_champion`, `lock_champion`,
  `current_player_action_id`, `match_history`, `game`, `timeline`, `eog_stats`, `ranked_stats`, écritures
  de build (pages de runes, sorts, sets d'items).
- `ws.rs` : abonnement `OnJsonApiEvent`, flux `Stream<Item = LcuEvent>`, reconnexion avec attente.
- `live.rs` : Live Client API (port 2999, même racine).
- `trait Lcu` (lecture et écriture ci-dessus), implémenté par `LcuClient` et `ReplayLcu` (lit un fichier
  JSONL, voir §4.3).
- Constantes dans `ls-domain::config::lcu` (délais, intervalle 1 s, `TICK_SLOW_S`, `TICK_ALERT_S`).

### 4.2 `ls-live` (`rust/crates/ls-live/src/`)

| Python | Rust |
|---|---|
| `draft_monitor.py`, `draft/lifecycle.py`, `draft/phase_tracker.py` | `monitor.rs` (`Monitor::run(lcu, db, events_tx, stop)`), `lifecycle.rs`, `phase.rs` |
| `draft/tick_timer.py` | `ticks.rs` : même journal `draft_monitor_ticks.log` (format identique, `baseline.py` le relit) dans le dossier de logs de l'OS |
| `draft/automation.py`, `ban_advice.py` (survol), `loadout_import.py` + `loadout_lcu.py` | `hover.rs`, `loadout.rs` (cache OneTricks par `ls-scrape::onetricks`) |
| `draft/outcome_tracker.py`, `reality_check.py` (I/O) | `outcome.rs` |
| `coaching/capture.py`, `post_game_watcher.py`, `coaching/ranked.py` (I/O) | `post_game.rs` |
| `winprob/crawl.py` (`Crawler`), `winprob/scout.py` | `crawl.rs`, `scout.rs` (tâches `tokio`, `CrawlDb`) |
| `src/client/ingame.py` (suiveur de la partie) | `ingame.rs` |

Sorties : `enum Event { Phase, Draft(Snapshot), Recommendation, PostGame, Scout, InGame, Alert(String) }`
sur un `tokio::sync::broadcast` ; la phase 6 s'y abonne. `xtask layers` : ligne `ls-live`, et `ls-app`
gagne `ls-live`.

### 4.3 Enregistrement et rejeu

- `scripts/parity/record_lcu.py` (lecture seule, `LCUClient` existant) : à chaque seconde, les réponses des
  points lus par la boucle Python, et les événements WebSocket, en JSONL horodaté ; `puuid`, pseudos,
  `summonerId` remplacés par des jetons stables (même schéma qu'en phase 3) ; aucune écriture vers le
  client. Lancé par @pj35 à côté du client sur ~10 parties (dont une esquive, un remake, une partie
  flexible).
- Fichiers dans `tests/fixtures/parity/lcu/<n>.jsonl` (compressés zstd si > 1 Mo).
- `scripts/parity/dump.py`, sonde `live_replay` : rejoue chaque fichier dans le `DraftMonitor` Python avec
  un faux `LCUClient` qui sert les réponses enregistrées, et écrit ses décisions horodatées (survols,
  bans, builds écrites, prédictions, captures, lignes de journal hors durées).
- `ls-live/tests/replay.rs` : même rejeu par `ReplayLcu`, horloge simulée, décisions comparées.
- Synthétiques (`ls-live/tests/edge.rs`) : client fermé en pleine draft, réponse 500, JSON tronqué,
  partie de 3 min, trade de champion, correction de poste, `panic` injecté dans la capture.

### 4.4 Binaire de vérification (`rust/tools/ls-coach/`)

`ls-coach` : lance `Monitor` sur le vrai client et imprime les `Event` sur la console (préfixes sans emoji),
`Ctrl+C` arrête. Sert la vérification réelle avant l'interface.

## 5. Tâches

| # | Tâche | Pts | Dépend de |
|---|---|---|---|
| 350 | Enregistreur `record_lcu.py`, anonymisation, ~10 parties par @pj35 | 3 | — |
| 351 | `ls-lcu` : découverte (Windows, Linux), `LcuClient` épinglé, méthodes, Live Client API, `trait Lcu`, `ReplayLcu` | 5 | — |
| 352 | `ls-lcu` : WebSocket, reconnexion, tests sur un serveur `tokio-tungstenite` local | 3 | 351 |
| 353 | `ls-live` : crate, couches, ADR-005 amendé ; `Monitor`, cycle de vie, phase, journal des tours, `Event` | 5 | 351, SPEC-65 |
| 354 | Draft dans la boucle : analyse, survol, ban, build OneTricks, rapprochement, vérification des postes | 5 | 353 |
| 355 | Après-partie : capture, veille, LP, constats, prédictions en attente | 5 | 353 |
| 356 | Crawl et éclaireur en tâches `tokio`, partie en cours (`ingame.rs`) | 5 | 353 |
| 357 | Rejeu : sonde `live_replay`, `tests/replay.rs`, cas synthétiques | 5 | 350, 354 à 356 |
| 358 | Binaire `ls-coach`, vérification réelle par @pj35 sur 3 parties, BASELINE.md (durée des tours), clôture | 1 | 357 |

## 6. Critères d'acceptation

1. Dans `rust/` : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` et
   `cargo test --workspace` passent sous Windows et Linux, sans client LoL.
2. `cargo deny check`, `cargo xtask layers`, `cargo sqlx prepare --workspace --check -- --all-targets`
   passent ; `ls-lcu` ne dépend que de `ls-domain`.
3. `rg -n "danger_accept_invalid_certs|dangerous" rust/crates/ls-lcu` ne trouve rien.
4. `cargo test -p ls-live --test replay` passe sur les ~10 enregistrements ; supprimer une décision d'un
   cas le fait échouer en nommant le fichier et l'instant.
5. `cargo test -p ls-live --test edge` passe ; le cas `panic` montre la tâche relancée et la draft
   poursuivie.
6. `rg -n "puuid" tests/fixtures/parity/lcu` ne trouve que des jetons `p0001`….
7. Sur 3 parties réelles avec `ls-coach` : survol, build importée, capture d'après-partie et ligne
   `predictions` écrites dans la base Rust ; aucun tour > `TICK_ALERT_S`.
8. `git diff master -- src tests/conftest.py` vide ; `python -m pytest tests/ -v` reste vert.
9. BASELINE.md (« Phase 5 » : durée des tours par étape), ADR-005 (crate `ls-live`), statut de cette spec,
   `docs/specs/README.md`, `TODO.md` à jour. Pas d'entrée `CHANGELOG.md`.

**Vérification de bout en bout** : critère 7, `ls-coach` lancé seul (le Live Coach Python fermé) pendant
une partie classée de @pj35.

## 7. Hors périmètre

- ❌ Interface, écran de draft, overlay : phase 6a.
- ❌ Proxy LCU du client (`lcu_proxy.py`) et lobby : phase 6.
- ❌ Lecture de stdin (`commands.py`) : non portée (SPEC-65 §2).
- ❌ Écriture vers le client pendant l'enregistrement : l'enregistreur ne fait que lire.

## 8. Écarts d'implémentation

Consignés pendant `/implement` (tâches 350 à 358, 2026-12-12).

**Reste à @pj35**

- Enregistrer ~10 parties (`python -m scripts.parity.record_lcu`), puis `python -m scripts.parity.dump
  live_replay` et `cargo test -p ls-live --test replay`. L'enregistreur n'a tourné que contre un faux client.
- Trois parties avec `ls-coach` (Live Coach Python fermé). La Live Client API (port 2999) n'a été lue que
  par des tests : que son certificat vienne de la même racine Riot reste à vérifier.

**Structure**

- Supervision (§2) : chaque tâche est une `Step`, rejouée par `serve`, qui rattrape un `panic`
  (`catch_unwind`) et reprend la tâche **avec son état** après 5 s. Relancée à neuf par `JoinHandle`, la
  draft survolerait une seconde fois et l'après-partie perdrait l'écran de fin.
- `Event` porte aussi `Final` (analyse de fin de draft), et `Draft`, `Final` et `Scout` acceptent `None`
  (écran à vider). `reality.rs` est séparé d'`outcome.rs`.
- `Reply::Yielded` : une requête cédée à la draft est remise à plus tard, jamais comptée en échec.
- Le journal des tours de `ls-coach` est dans `logs/`, à côté de la base ; `baseline.py --logs` le relit.
- Enregistrements au-delà de 1 Mo compressés en gzip (et non zstd) : bibliothèque standard de Python.
- Le rejeu Python est dans `scripts/parity/live_replay.py`, importé par `dump.py`.

- Une connexion refusée (port fermé, certificat) est annoncée une fois, avec sa cause : sinon, un certificat
  refusé ressemblerait à un client absent. `ls-coach` affiche le journal `tracing` de la boucle
  (dépendance ajoutée : `tracing-subscriber`, licence MIT).

**Différences voulues avec le Python**

- Survol du ban actif selon `auto_ban_hover` : en Python, ce code n'est jamais atteint.
- File : une acceptation refusée est retentée au tour suivant, et une seconde partie trouvée moins de 5 s
  après la première est acceptée tout de suite. Le Python ne remet jamais son état à zéro hors de
  `ReadyCheck` ; le rejeu corrige ce point côté Python pour comparer le reste.
- Premier survol : bans de l'état courant exclus, et non ceux de l'état précédent.
- Les postes adverses sont rangés avec la prédiction (le Python ne garde que les alliés).
- Photo de LP gardée en mémoire tant que le compte est inconnu ; rattrapage du démarrage fait après la
  draft, si le coach est lancé pendant celle-ci.
- Modèle de win chance relu à chaque partie et à chaque éclairage ; a priori de draft nul si la base est
  illisible. Le pas de l'éclaireur attend une tâche finie, 1 s au plus (250 ms en Python).

**Non porté**

- Choix manuel d'une page de runes (phase 6), rapport d'après-partie en console, lignes de statistiques de
  la collecte, notification de LP par WebSocket (lue par requête).

**Rejeu (critères 4 et 5)**

- 38 décisions identiques sur deux enregistrements synthétiques : une partie complète, une esquive suivie
  d'une draft avec échange de champion. Les pages OneTricks de Teemo y tiennent lieu de pages d'Olaf.
- Le rejeu a trouvé un écart : un `summonerId` anonymisé (un texte) faisait perdre les sets d'objets.
- Il compare des bases importées puis recalculées (`after_scrape`) : sans ce recalcul, le K du shrink retombe
  sur son repli et les probabilités bougent de 3 à 6 points. `ls-coach` le signale au lancement.
