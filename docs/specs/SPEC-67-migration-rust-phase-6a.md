# SPEC-67 — Migration Rust, phase 6a : socle Tauri + Leptos, écrans de partie, overlay

**Statut** : ✅ Close le 2026-12-27 : code livré le 2026-12-13 (359 à 367, écarts en §8), recette de @pj35 par l'usage
([BASCULE.md](../migration/BASCULE.md)). Critère 7 non tenu, seuil levé par @pj35 : draft affichée à 1,9 s au p90 sur 36 drafts. Partie Linux des
critères 1 et 3 vérifiée par la CI le 2026-12-19. Rédigée le 2026-12-11, arbitrages validés par @pj35 le
2026-12-11 (§2).

**Origine** : @pj35, 2026-12-11 — « Migration Rust Phases 3 à 7, dans des specs séparées » ; phase 6 de
l'[ADR-005](../adr/ADR-005-migration-rust.md) (« `ls-ui` + `ls-app` : écrans du Client LeagueStats,
overlay »), scindée en 6a (cette spec) et 6b ([SPEC-68](SPEC-68-migration-rust-phase-6b.md)) par @pj35.

**Effort** : ~8 jours, 9 tâches (§5, 39 pts).

---

## 1. Constat

Mesuré le 2026-12-11 sur `7612efb`.

- **Client Python** : `src/client` 9 150 lignes (37 fichiers) ; FastAPI, 66 routes (`src/client/app.py`,
  1 197 lignes) ; gabarits Jinja (21 pages et 20 fragments dans `templates/partials`) ; htmx 2.0.4 ; 17
  scripts et `style.css` dans `static/` (4 139 lignes avec htmx minifié) ; 6 polices `woff2`. Fenêtre
  `pywebview` sans bordure (`window.py` : barre de titre en HTML par `static/shell.js`, « Agrandir » sur la
  zone utile, redimensionnement par les bords gauche et haut corrigé à la main). Événements poussés en SSE
  (`/events`, `bus.py`, `sse.js`).
- **Écrans de partie** (cette spec) : accueil (`home.py`, `accueil.html`), draft (`draft_view.py` 675,
  `draft_actions.py`, `draft_grimoire.py`, `draft_loadout.py` 355, `draft_skins.py`, `draft_swaps.py`,
  `game_plans.py` pour `/draft/plan` ; `draft.js`, `ban_logic.js`, `rune_logic.js`, `runes.js`,
  `draft_plan.js`, `champions.js`), file et partie trouvée (`found.py`, `file.js`, `found.js`), en partie
  (`en_partie.py` 465, `ingame.py`, `en_partie.js`), état du client (`lcu_status.py`), erreur.
- **Overlay** : `src/winprob/overlay.py` (167 lignes), fenêtre `tkinter` transparente traversée par les
  clics (`WS_EX_LAYERED | WS_EX_TRANSPARENT`), lancée à la main.
- **Fenêtre réelle** : 1 906 × 972 sous Komorebi, pas 1 280 × 800 (mémoire du 2026-11-11).
- **Fluidité** (BASELINE.md) : draft vue médiane 1,0 s, p90 4,9 s, max 22,3 s.
- **Tests d'interface** : aucune sonde sur la fenêtre réelle de @pj35 sans son accord (incident du
  2026-10-04, curseur déplacé en pleine partie) ; mesure sans fenêtre déjà faite par Edge headless + CDP
  (2026-10-30).

## 2. Objectif et arbitrages

Livrer l'application Tauri qui remplace le client Python pour jouer : fenêtre, navigation, accueil,
draft, file, en partie, overlay, branchés sur `ls-live`, à l'identique du Python, draft vue ≤ 1 s p90.

| Sujet | Décision |
|---|---|
| Découpage de la phase 6 | **Validé (@pj35, 2026-12-11)** : 6a (socle et écrans de partie), 6b (autres écrans) |
| Écrans | **Validé (@pj35, 2026-12-11)** : tous, à l'identique (mêmes écrans, même navigation, `style.css` repris) |
| Overlay | **Validé (@pj35, 2026-12-11)** : seconde fenêtre Tauri transparente, au premier plan, traversée par les clics, ouverte depuis le client ; non ouverte sous Linux |
| Recette visuelle | **Validé (@pj35, 2026-12-11)** : captures headless des deux clients aux tailles 1 906 × 972 et 1 280 × 800, côte à côte, puis recette manuelle de @pj35 |
| Fluidité | **Validé (@pj35, 2026-12-11)** : draft vue ≤ 1 s p90, bloquant, mesurée en vrai par le journal des tours |
| Rendu Leptos | **Validé (@pj35, 2026-12-11)** : CSR (WASM servi par Tauri, `trunk`), pas de SSR : aucun serveur HTTP local |
| Accès aux données du front | **Validé (@pj35, 2026-12-11)** : trait `Backend` dans `ls-ui` (commandes typées), deux implémentations : IPC Tauri, et fixtures JSON (feature `demo`) pour les captures et les tests |
| htmx et scripts | **Décidé ici** : remplacés par des composants Leptos ; la logique de `ban_logic.js`, `rune_logic.js` passe en Rust dans `ls-ui` (testée par `cargo test`) |

## 3. Approches considérées

| Approche | Pour | Contre |
|---|---|---|
| **A. Leptos CSR + commandes Tauri + événements `ls-live`** (retenue, ADR-005) | Types partagés de bout en bout, pas de serveur local, événements poussés sans SSE | Réécriture de chaque gabarit en `view!` |
| B. Gabarits repris (`minijinja`) + htmx servis par un serveur `axum` dans Tauri | Écrans repris presque tels quels | Contredit l'ADR (Leptos), deux couches de rendu, serveur local à sécuriser |
| C. Leptos SSR + hydratation | Premier rendu rapide | Serveur local en plus, sans gain dans une fenêtre locale |

## 4. Détail

### 4.1 Crates et outillage

- `ls-ui` (cible `wasm32-unknown-unknown`, dépend de `ls-domain` seul) : composants, routeur
  (`leptos_router`), `trait Backend`, `TauriBackend` (`wasm-bindgen`, `invoke`, `listen`), `DemoBackend`
  (`#[cfg(feature = "demo")]`, lit `ls-ui/demo/*.json`).
- `ls-app` : Tauri v2, `tauri.conf.json` (fenêtre principale sans décoration, overlay déclaré mais caché),
  état partagé (`Db`, `CrawlDb`, `Monitor` de `ls-live` lancé au démarrage, `LcuClient`), commandes
  `#[tauri::command]` une par route Python utile, pont `Event` (`ls-live`) → `emit`.
- Types d'échange (`Snapshot`, cartes, états d'écran) dans `ls-domain::view` (`serde`), seuls types connus du
  front et du back.
- CI `rust.yml` : `rustup target add wasm32-unknown-unknown`, `cargo clippy -p ls-ui --target
  wasm32-unknown-unknown`, `trunk build` ; dépendances Linux de Tauri (`libwebkit2gtk-4.1-dev`) au job
  ubuntu. `cargo deny check` : licences de Tauri et Leptos (MIT/Apache) vérifiées, nouvelles licences
  signalées au commit.
- `style.css` et les polices copiés tels quels dans `ls-ui/assets/` ; cache des images DDragon
  (`assets.py`) porté dans `ls-app` (dossier de cache de l'OS).

### 4.2 Écrans de cette spec

| Python (route, gabarit) | Rust (`ls-ui/src/screens/`) |
|---|---|
| `base.html`, `shell.js`, `window.py` | `shell.rs` (barre de titre, déplacement, agrandir sur la zone utile, redimensionnement) |
| `/`, `/accueil/*`, `home.py` | `home.rs` |
| `/draft`, `/draft/*` (14 routes), `draft_*.py`, `game_plans.py` (plan) | `draft/` (`view.rs`, `actions.rs`, `grimoire.rs`, `loadout.rs`, `runes.rs`, `skins.rs`, `swaps.rs`, `plan.rs`) |
| `/file/*`, `/found/*` | `queue.rs`, `found.rs` |
| `/en-partie`, `/en-partie/stage`, `ingame.py` | `ingame.rs` |
| `/etat/client`, `/sante`, `/events`, `erreur.html` | `status.rs`, `error.rs` (événements par `listen`) |
| `overlay.py` | `overlay.rs` (fenêtre `overlay`, `set_ignore_cursor_events(true)`, `always_on_top`, transparence) |

Chaque écran garde ses textes, ses classes CSS et son ordre d'éléments (mêmes sélecteurs que le
gabarit Jinja), pour que `style.css` s'applique sans retouche.

### 4.3 Captures (`rust/xtask`, commande `shots`)

`cargo xtask shots --screens <liste> --out <dossier>` : sert `ls-ui` en `trunk serve --features demo`,
ouvre Chrome ou Edge headless (`chromiumoxide`, déjà au `Cargo.lock` par le spike), capture chaque écran
et état de `demo/` aux deux tailles. `--python` capture le client Python (`python -m src.client.server`
sur une base de test, `src/` lu seulement) aux mêmes routes et états. Sortie : une page
`docs/migration/shots/index.html` (paires côte à côte, ignorée par git sauf l'index). Jamais de fenêtre
visible, jamais le vrai client.

### 4.4 Mesure de la draft vue

`ls-live` journalise déjà les tours (`ticks.rs`, format Python) ; `ls-app` ajoute l'étape `rendered`
(accusé du front après affichage du `Snapshot`). `python scripts/parity/baseline.py --log <journal Rust>`
calcule médiane, p90, max. Bloquant : p90 ≤ 1 s sur au moins 20 drafts réelles.

## 5. Tâches

| # | Tâche | Pts | Dépend de |
|---|---|---|---|
| 359 | Socle : Tauri v2, Leptos CSR, `trunk`, cible WASM en CI, licences, `ls-domain::view`, `Backend` et `DemoBackend` | 5 | SPEC-66 |
| 360 | Fenêtre et navigation : `shell.rs`, routeur, `style.css`, polices, cache DDragon, état client, erreur | 5 | 359 |
| 361 | Pont `ls-live` → front (événements), commandes de base, accueil | 3 | 360 |
| 362 | Draft (1/2) : vue, actions, grimoire, logique de ban | 5 | 361 |
| 363 | Draft (2/2) : loadout, runes et `rune_logic`, skins, échanges, plan | 5 | 362 |
| 364 | File, partie trouvée, en partie | 5 | 361 |
| 365 | Overlay : seconde fenêtre, clics traversants (Windows), absente sous Linux | 3 | 364 |
| 366 | `cargo xtask shots` (Rust et Python, deux tailles) et données `demo/` des écrans 6a | 5 | 360 |
| 367 | Mesure de la draft vue, recette de @pj35, BASELINE.md, ADR-005, statuts, `TODO.md`, index | 3 | 362 à 366 |

## 6. Critères d'acceptation

1. Dans `rust/` : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
   `cargo clippy -p ls-ui --target wasm32-unknown-unknown -- -D warnings` et `cargo test --workspace`
   passent sous Windows et Linux.
2. `cargo deny check` et `cargo xtask layers` passent ; `ls-ui` ne dépend que de `ls-domain`.
3. `cargo tauri build --no-bundle` produit un exécutable qui démarre sous Windows et sous Linux (écrans hors
   partie servis, « client absent » affiché sous Linux).
4. `rg -n "htmx|hx-" rust/crates/ls-ui` ne trouve rien.
5. `cargo xtask shots --screens home,draft,queue,found,ingame,overlay` produit les paires aux deux tailles ;
   l'index est commité dans `docs/migration/shots/`.
6. Recette de @pj35 écran par écran consignée dans `docs/migration/RECETTE_6A.md` (écart, décision).
7. BASELINE.md, section « Phase 6a » : draft vue p90 ≤ 1 s sur ≥ 20 drafts réelles.
8. `git diff master -- src tests/conftest.py` vide ; `python -m pytest tests/ -v` reste vert.
9. ADR-005, statut de cette spec, `docs/specs/README.md`, `TODO.md` à jour. Pas d'entrée `CHANGELOG.md` :
   le client Python reste celui de l'utilisateur jusqu'à la phase 7.

**Vérification de bout en bout** : une soirée de parties classées de @pj35 avec l'application Rust seule
(Python fermé) : draft, build importée, en partie, overlay, après-partie ; puis critère 7.

## 7. Hors périmètre

- ❌ Écrans Données, pools, méta, stratégies, parties, historique, progression, rang, calibration,
  blindabilité, profil, collection, lobby, social : phase 6b.
- ❌ Nouvelle navigation (audit §5.4) ou nouvel écran : gel des fonctionnalités.
- ❌ Paquet distribuable : phase 7.
- ❌ Sonde sur la fenêtre réelle de @pj35 : seule la recette manuelle la touche.

## 8. Écarts et décisions d'implémentation

**Décidé avec le plan (validé par @pj35 le 2026-12-12)**

- `motion.js` gardé tel quel (animations, aucune logique métier) ; tous les autres scripts sont en Rust.
- Quatre exceptions MPL-2.0 nominatives dans `deny.toml`, plus BSL-1.0 et `Apache-2.0 WITH LLVM-exception` ;
  CC0-1.0 (`base16`, tiré par Leptos) ajouté en route.
- Entrées de menu des écrans 6b visibles et grisées.
- Bouton « Overlay » dans l'en-tête d'« En partie » : seul ajout visible, le Python lançait l'overlay à la main.

**Différences avec le Python**

- « Draft affichée » s'ajoute au journal des tours : le Python ne mesurait que la première lecture. C'est sur
  elle que porte le seuil du critère 7.
- L'overlay lit la même partie que l'écran « En partie » au lieu d'interroger une seconde fois le port 2999. Il
  écrit « 54 % » (le Python : « 54% »).
- Le bandeau « données en cours de mise à jour » dépend du pipeline : 6b. Le lien « l'écrire » d'une fiche de
  plan absente n'a pas d'adresse jusque-là.
- Critère 5 : l'overlay n'a de capture que côté Rust, une fenêtre `tkinter` ne se capture pas en headless.

**Trouvé en route**

- Lire un signal Leptos libéré fait tomber toute l'interface WASM : écouteurs et minuteries sont retirés au
  départ de l'écran, les rappels différés vérifient qu'il existe encore.
- `color-scheme: dark` faisait peindre un fond opaque sous l'overlay transparent.
- Le dump de la scène `draft-lock` interrogeait le vrai OneTricks : il est maintenant hors ligne, reproductible.

**Jamais exercé** : l'application n'a pas été ouverte sur le poste de @pj35, ni branchée au vrai client. Écritures
dans le client LoL, gestes de la fenêtre, clics traversants et séquence « Acceptée » sont dans la recette.
