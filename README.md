# LeagueStats Coach

[![Rust CI](https://github.com/wApMorty/LeagueStats/actions/workflows/rust.yml/badge.svg)](https://github.com/wApMorty/LeagueStats/actions/workflows/rust.yml)

**Un coach de draft et de partie pour League of Legends.** Il lit ton champion select en direct, te dit
quoi prendre contre qui, importe ta build au verrouillage, suit ta win chance pendant la partie et te
débriefe à la fin.

![Draft en direct puis win chance en partie](docs/images/hero.gif)

## Ce que ça fait

### La draft, en direct

Pendant le champion select, le coach lit la draft dans le client LoL et classe les champions de ta pool
(un pool par poste, choisi selon le poste qui t'est assigné) selon la victoire prédite face à la composition adverse : force de chaque champion sur sa lane,
duels et synergies, avec des poids calibrés sur des dizaines de milliers de parties classées. Il peut anticiper
la réponse de ton vis-à-vis tant qu'il n'est pas posé, et tient compte de ton niveau sur chaque champion, tiré de tes propres parties : un champion
sur lequel tu performes mal ne passe en tête que si la draft le justifie vraiment. Une stratégie règle le poids de chacun de ces critères : tu passes de l'une à l'autre d'un clic pendant la draft, et tu définis les tiennes sur l'écran Stratégies. Par défaut, la stratégie Arbre classe ton pool selon ce que chaque champion apporte face à la draft posée (duels, synergies), plus son exposition au counter des lanes ennemies pas encore choisies : même pické tard sans voir ton vis-à-vis, tu restes protégé ; l'écran Pool affiche l'arbre qui en découle. Tant que l'ordre de pick peut s'échanger, il te dit aussi à quel allié demander l'échange, ou de garder ta place, selon ce qu'y gagne toute l'équipe. En phase de bans, il chiffre les menaces qui pèsent sur ta pool. Un clic suffit pour survoler ou
verrouiller. Au verrouillage, il écrit dans le client les runes et sorts les plus joués par les
one-tricks de ton champion, affinés contre ton adversaire direct, et trois builds dans le shop, classées
par leur avantage contre lui. Tu peux aussi comparer les trois
pages de runes les plus jouées et en choisir une d'un clic. L'écran Méta du poste montre, pour un poste, la
séquence de pick conseillée et la place de ton pool dans les tirages ; il génère un pool optimal et te propose
des échanges qui l'améliorent, que tu prends ou passes d'un glisser.

| Bans | Verrouillage, runes et build |
|---|---|
| ![Phase de bans](docs/images/readme/draft-bans.png) | ![Draft verrouillée](docs/images/readme/draft-lock.png) |

### La partie, en direct

La win chance se met à jour toutes les quelques secondes, avec les objectifs (tours, dragons, Nashor)
sur la courbe. La build indique le prochain objet à acheter et l'or qu'il manque pour l'avoir. Le face-à-face rappelle
les duels de la draft. Le plan de jeu du matchup (prio aux premiers niveaux, plan de vagues, indices de lane
mesurés, chiffres des one-tricks dans ce duel) s'affiche sous la build ; tu l'écris sur l'écran Plans de jeu.
Dès l'écran de chargement, une pastille donne la forme récente de chacun des dix
joueurs.

![Écran « En partie » : win chance, build, face-à-face](docs/images/readme/en-partie.png)

### Après la partie

Chaque partie classée est revue : courbe de win chance, impact de chaque événement, classement des dix
joueurs (MVP et ACE), écarts à ta norme et aux one-tricks Master+. Le coach te propose ensuite des axes
de travail et les suit partie après partie. L'accueil montre la session en cours, tes 20 dernières parties et
tes résultats selon l'or à 15 min, la durée et le conseil suivi ou non. Chaque compte, principal ou smurf, a sa
propre maîtrise.

| Revue de partie | Accueil du coaching |
|---|---|
| ![Revue de partie](docs/images/readme/revue.png) | ![Axes de travail et derniers constats](docs/images/readme/accueil.png) |

### Le client LeagueStats

Une fenêtre native qui parle au client LoL. Elle donne accès au profil, à l'historique, à la collection,
au lobby et à la file, et au social en lecture seule. Une pastille indique en permanence la phase de jeu,
et la partie trouvée s'annonce en grand.

| Partie trouvée | Profil |
|---|---|
| ![Partie trouvée](docs/images/readme/trouvee.png) | ![Profil](docs/images/readme/profil.png) |

## En chiffres

Base du 27 décembre 2026, statistiques LoLalytics au tier Diamant+ :

- **173** champions ;
- **57 336** matchups : top 14 459, mid 12 763, jungle 11 908, support 10 022, bot 8 184 ;
- **48 584** synergies ;
- builds des one-tricks lues sur OneTricks.gg, LoLalytics en repli ;
- images et données de jeu tirées de Data Dragon.

## Essayer sans League of Legends

Les écrans se servent dans un navigateur sur des données figées, avec des pseudos fictifs :

```bash
cd rust/crates/ls-ui
trunk serve --features demo      # puis http://127.0.0.1:8080/?scene=accueil
```

Les scènes sont les fichiers de `rust/crates/ls-ui/demo/`. `cargo xtask shots`, depuis `rust/`, les capture
toutes en headless.

## Démarrage

L'application est un exécutable portable, sans installation : `LeagueStatsCoach.exe` sous Windows,
`leaguestats-coach` sous Linux (écrans hors partie seulement, League of Legends n'y tourne pas).

```bash
cd rust
cargo install --locked trunk@0.22.2 tauri-cli@2.13.0
rustup target add wasm32-unknown-unknown
cargo xtask dist                 # construit l'exécutable dans LeagueStatsCoach_Release/
```

La base SQLite, les images et les journaux vivent dans le dossier de données du système
(`%APPDATA%\LeagueStatsCoach\data` sous Windows). Les migrations passent seules à l'ouverture.

## Mise à jour des données

Le bouton « Actualiser » de l'écran **Données** lit les matchups et les synergies sur LoLalytics, sans
navigateur, puis refait les recalculs : environ **100 secondes** pour 847 pages (mesuré le 2026-12-27). Un
scrape trop incomplet ou arrêté laisse les données en place. La mise à jour reste manuelle, par choix.

```bash
cargo run --release -p ls-update              # la même chose en console
cargo run --release -p ls-train -- --save     # réentraîne la win chance
```

## Structure du projet

```
LeagueStats/
├── rust/
│   ├── crates/            # ls-domain, ls-db, ls-scrape, ls-model, ls-draft, ls-lcu, ls-live, ls-ui, ls-app
│   ├── tools/             # ls-update (scrape), ls-train (modèle), ls-coach (console), import-legacy
│   ├── tests/fixtures/    # fixtures partagées, cas de parité gelés
│   └── xtask/             # couches, captures, exécutable
└── docs/                  # specs, ADR, guides, images
```

Détail dans `docs/PROJECT_STRUCTURE.md`. La version Python d'origine est au tag `python-final`.

## Prérequis

- Pour l'exécutable : Windows 10/11 avec WebView2, et le client League of Legends ouvert pour le Live Coach.
- Pour compiler : Rust (version de `rust/rust-toolchain.toml`), `trunk` et `tauri-cli`.

## Tests

```bash
cd rust
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Documentation

- `TODO.md` : backlog et sprints.
- `docs/specs/` : spécifications par chantier.
- `docs/adr/` : décisions d'architecture.
- `docs/migration/` : passage de Python à Rust, mesures et bascule.
- `CHANGELOG.md` : historique des versions.

---

LeagueStats Coach n'est ni approuvé ni sponsorisé par Riot Games et ne reflète pas les opinions de Riot
Games ni de quiconque ayant participé à la production ou à la gestion de League of Legends. League of
Legends et Riot Games sont des marques ou des marques déposées de Riot Games, Inc.

**Version** : 10.0.0
