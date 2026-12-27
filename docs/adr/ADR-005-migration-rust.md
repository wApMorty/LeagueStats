# ADR-005 — Réécrire LeagueStats Coach en Rust, en parallèle de la version Python

**Date** : 2026-12-07
**Statut** : Terminé le 2026-12-27 (accepté par @pj35 le 2026-12-07)

## Contexte

Version 9.0.0 : 47 000 lignes Python dans `src/`, 51 000 dans `tests/`. @pj35 veut une base Rust qui
serve de référence de bonnes pratiques et rende l'application plus fluide. Le périmètre est complet :
scraping, modèle `winprob`, Live Coach, Client LeagueStats.

Faits qui orientent le choix :

- Gel des fonctionnalités pendant la migration : la version Python devient un oracle stable.
- Le modèle `winprob` est en Python pur (`math`, `statistics`), sans numpy ni sklearn.
- Les matchups Lolalytics s'affichent dans un carrousel virtualisé et chargé au défilement
  (`src/parser.py`) : un navigateur est nécessaire, sauf si les données viennent d'un appel réseau
  réutilisable directement.
- Seul le Client LeagueStats (`src/client`) est encore utilisé ; les menus console (`src/ui`) ne le sont plus.
- La fluidité n'a jamais été mesurée. Seule trace : draft de 6 à 28,7 s (`TODO.md`, SPEC-28).

## Options étudiées

| Option | Pour | Contre |
|---|---|---|
| A. Remplacement progressif via PyO3 | Application utilisable à chaque étape, tests Python réutilisés | Deux toolchains, couche FFI jetable, contraint le Rust à la forme du Python |
| **B. Réécriture parallèle** | Rust idiomatique dès le départ, gain mesuré composant par composant | Banc de parité à construire ; rien n'est utilisé en vrai avant la bascule du client |
| C. Big-bang | Simple sur le papier | Aucun point de contrôle |

## Décision

**Option B, sans rien hériter de Python** : un workspace Cargo `rust/` avec son propre schéma et sa
propre base. La version Python ne sert que d'oracle de parité, puis disparaît.

Seule exception : les données personnelles de @pj35, qu'aucun scrape ne recrée (pools et préférences
JSON, historique de parties, prédictions, objectifs de coaching, rangs), sont importées une fois dans la
base Rust à la bascule.

### Plateformes

Windows et Linux (décision de @pj35, 2026-12-07) : tout crate compile et passe ses tests sur les deux, en
CI comme en local.
Sous Linux, LoL ne tourne pas (anti-triche Vanguard) : le pipeline de scraping y tourne en headless et le
Client LeagueStats y démarre et sert tous ses écrans hors partie, sans client LoL connecté.

### Stack

| Besoin | Choix | Pourquoi |
|---|---|---|
| Application | **Tauri v2** | Multi-fenêtres (client + overlay `winprob`), IPC typé, notifications, packaging |
| Front | **Leptos** (WASM) | Tout en Rust : les types de `ls-domain` servent au front sans génération de code |
| Base | **`sqlx`** (SQLite) | SQL vérifié à la compilation, migrations intégrées ; schéma repensé, sans Alembic |
| Scraping | **`reqwest`** seul : matchups lus dans l'état Qwik du HTML rendu côté serveur ; `chromiumoxide` headless (CDP) en repli | Spike du 2026-12-09 ([SPIKE_LOLALYTICS.md](../migration/SPIKE_LOLALYTICS.md)) : aucun appel XHR, tous les adversaires des 5 postes dans la page, 0,23 s par page contre 15,3 s en headless ; synergies à confirmer en phase 2 |
| HTML | `scraper` | — |
| LCU | `reqwest` + `tokio-tungstenite`, certificat Riot épinglé via `rustls` | — |
| Erreurs / logs | `thiserror` (bibliothèques), `anyhow` (binaires), `tracing` | — |
| Tests | `cargo test`, `insta` (instantanés), `proptest` sur le modèle | — |
| Qualité | `rustfmt`, `clippy -D warnings`, `cargo deny` | — |

### Crates

`ls-domain` (types, constantes de réglage), `ls-db`, `ls-scrape`, `ls-model` (analysis, winprob,
coaching), `ls-draft`, `ls-lcu`, `ls-ui` (Leptos), `ls-app` (Tauri). Dépendances vers le bas
uniquement ; `ls-domain` ne dépend de rien d'interne.

Amendement (SPEC-66, 2026-12-12) : la boucle du Live Coach a son propre crate, `ls-live`, au-dessus de
`ls-draft`, `ls-scrape` et `ls-lcu`, sous `ls-app`. `ls-lcu` reste un client pur (il ne dépend que de
`ls-domain`), et l'interface ne reçoit que des événements.

Amendement (SPEC-67, 2026-12-13) :

- `ls-app` ne dépend pas de `ls-ui` : il n'embarque que son `dist/`, compilé par `trunk`. Les vues sont
  construites dans `ls-app` (fonctions pures, comparées au Python par les sondes `client_*`), leurs types sont
  dans `ls-domain::view`, et `ls-ui` ne dépend que de `ls-domain`.
- `motion.js` (moteur d'animations, sans logique métier) est gardé tel quel, appelé par `wasm-bindgen` depuis un
  seul module (`motion.rs`). Les autres scripts du client Python sont portés en Rust.
- Licences : quatre dépendances MPL-2.0 de Tauri sont acceptées une par une dans `deny.toml`, plus BSL-1.0,
  `Apache-2.0 WITH LLVM-exception` et CC0-1.0.

### Banc de parité

Un script Python gelé rejoue des fixtures (base de test, drafts enregistrées de @pj35) et écrit les
sorties en JSON. Un convertisseur, outil de test uniquement, construit la base Rust équivalente aux
fixtures. Les tests Rust comparent : égalité stricte pour les entiers et les classements, tolérance 1e-9
pour les flottants. Un écart est soit un bug Rust, soit un bug Python documenté et corrigé côté Rust seulement.

### Phases (une spec chacune)

| Phase | Contenu |
|---|---|
| 0 | Mesures de référence (draft, démarrage, scrape), spike scraping (appel réseau du carrousel ou headless), squelette du workspace, CI, banc de parité, règles Rust dans `CLAUDE.md` |
| 1 | `ls-db` : schéma, migrations `sqlx`, dépôts, importeur des données personnelles (inventaire exact des tables) |
| 2 | `ls-scrape` : pipeline complet vers la base Rust ; parité sur les données d'un même patch |
| 3 | `ls-model` : analysis, winprob, coaching |
| 4 | `ls-draft` : moteur de draft, recommandations, loadout |
| 5 | `ls-lcu` : client LCU, boucle du Live Coach ; parité sur événements enregistrés |
| 6 | `ls-ui` + `ls-app` : écrans du Client LeagueStats, overlay |
| 7 | Bascule : import définitif des données personnelles, exécutable, suppression de `src/`, `tests/`, Alembic, docs et règles réécrites |

## Conséquences

- Phase 0 livrée le 2026-12-09 (SPEC-61) : workspace, banc de parité, verdict du spike ci-dessus,
  référence chiffrée de la draft dans [BASELINE.md](../migration/BASELINE.md).
- Phase 1 livrée le 2026-12-09 (SPEC-62) : `ls-db` (24 tables STRICT, migrations `sqlx` hors ligne),
  importeur `legacy`. Import à blanc de la vraie base sans perte ni avertissement, bruts de parties
  compressés ×8 par zstd ([IMPORT_DRY_RUN.md](../migration/IMPORT_DRY_RUN.md)).
- Phase 3 implémentée le 2026-12-11 (SPEC-64) : `ls-model` porte analysis, winprob et coaching,
  égal au Python sur les sondes de parité (1e-9 ; entraînement au bit près). `crawl.db` devient un
  fichier Rust séparé (bruts zstd), `ls-train` entraîne en 0,54 s contre 21 s, `ls-update` refait
  les recalculs après scrape ([BASELINE.md](../migration/BASELINE.md), « Phase 3 »). Reste l'import
  à blanc de la vraie base et le recalcul du coaching qui la vérifie.
- Phase 4 implémentée le 2026-12-12 (SPEC-65) : `ls-draft` porte le moteur de draft sans état
  (`recommend(&Context, &DraftState)`), bans et cache `pool_bans`, analyse finale, conseils, instantané et
  décision de build, égal au Python sur 697 drafts déroulées pick par pick ; p90 d'une recommandation
  0,28 ms contre 14,1 ms ([BASELINE.md](../migration/BASELINE.md), « Phase 4 »).
- Phase 5, code livré le 2026-12-12 (SPEC-66) : `ls-lcu` (certificat Riot épinglé, `trait Lcu`) et `ls-live`
  (boucle, après-partie, collecte et éclaireur en tâches `tokio` relancées après un `panic`), décisions égales
  au Python sur deux enregistrements synthétiques. Restent les parties réelles, par `ls-coach`.

- Phase 6a, code livré le 2026-12-13 (SPEC-67) : application Tauri v2 et Leptos (accueil, file, partie trouvée,
  draft, en partie, overlay), vues égales au Python sur quatre sondes, captures des deux clients côte à côte
  ([shots/index.html](../migration/shots/index.html)). Restent la recette
  ([RECETTE_6A.md](../migration/RECETTE_6A.md)) et 20 drafts réelles.

- Phase 6b, code livré le 2026-12-18 (SPEC-68) : tous les écrans hors partie (Données avec actualisation et
  arrêt, pool, méta, stratégies, plans, parties, rang, progression, calibration appliquée en base, groupe
  Client, lobby, banc d'animations) ; les 69 routes du client Python ont leur écran ou leur commande, vues
  égales au Python sur les sondes, captures de tous les écrans. Restent la recette
  ([RECETTE_6B.md](../migration/RECETTE_6B.md)), une actualisation et un arrêt réels, une semaine en Rust seul.

- Phase 7 et bascule le 2026-12-27 (SPEC-69) : import définitif, 32 parties classées en Rust seul, bascule
  actée par @pj35 avec deux écarts acceptés ([BASCULE.md](../migration/BASCULE.md)), Python supprimé (tag
  `python-final`), cas de parité gelés sous `rust/tests/fixtures/`.

- Les menus console (`src/ui`, `lol_coach.py`) ne sont pas portés.
- Les phases 3 à 5 ne tournent en vrai qu'à la phase 6 : le banc de parité est leur seule garantie.
- Le gain de fluidité est chiffré à chaque phase contre les mesures de la phase 0.
- Un bug Python trouvé pendant la migration n'est corrigé en Python que s'il gêne l'usage ; sinon il est
  consigné et corrigé côté Rust.
- Les règles de `CLAUDE.md` propres à Python reçoivent leur équivalent Rust en phase 0 ; elles cohabitent
  jusqu'à la phase 7.
