# Mesures de référence de la version Python (SPEC-61 §4.7)

**Date** : 2026-12-09, commit `215ea5b`, version 9.0.0.
Les gains de chaque phase Rust se chiffrent contre ces valeurs ([ADR-005](../adr/ADR-005-migration-rust.md)).

## Live Coach : `logs/draft_monitor_ticks.log`

Journal du 2026-10-10 au 2026-12-09, lu par `python scripts/parity/baseline.py` (lecture seule).
Rappel du format (`src/draft/tick_timer.py`) : un tour n'est journalisé qu'au-delà de 3 s
(`TICK_SLOW_S`), et seules les étapes de 0,5 s ou plus y figurent. Les médianes ci-dessous sont donc
celles des tours lents, pas de tous les tours. `(vide)` : phase non lue (client qui ne répond pas),
écrite `phase=` par le journal.

### Délai d'affichage de la draft (entrée en champ select → draft vue)

| Drafts | Médiane (s) | p90 (s) | Max (s) |
|---|---|---|---|
| 361 | 1.00 | 4.90 | 22.30 |

### Tours lents par phase du client

| Phase | Tours lents |
|---|---|
| (vide) | 488 |
| ChampSelect | 175 |
| CheckedIntoTournament | 1 |
| EndOfGame | 490 |
| GameStart | 15 |
| InProgress | 418 |
| Lobby | 299 |
| Matchmaking | 70 |
| None | 195 |
| PreEndOfGame | 185 |
| ReadyCheck | 8 |
| WaitingForStats | 156 |

### Étapes des tours lents

| Étape | Apparitions | Médiane (s) | Max (s) |
|---|---|---|---|
| analyze | 997 | 4.30 | 52.60 |
| capture_recent | 1190 | 1.00 | 10.10 |
| champ_select | 5 | 2.60 | 5.00 |
| crawler_report | 337 | 4.80 | 64.20 |
| crawler_seed | 641 | 5.50 | 1024.50 |
| crawler_step | 66 | 5.60 | 166.10 |
| draft | 170 | 3.50 | 37.90 |
| impact | 906 | 1.80 | 59.00 |
| phase | 488 | 1.00 | 6.70 |
| post_game | 1806 | 4.70 | 86.50 |
| ready_check | 2 | 3.65 | 3.80 |
| resolve_outcomes | 1622 | 2.00 | 21.20 |
| scout | 2 | 6.85 | 8.60 |
| write_lp | 144 | 0.70 | 7.40 |

L'étape `draft` (calcul et requêtes au client mêlés, `docs/RECETTE_2026_11.md` §2) a une médiane de
3,5 s et un maximum de 37,9 s sur ses tours lents.

## Chronos manuels

Non mesurés : clôture sans eux, décision de @pj35 du 2026-12-09. Le démarrage du Client LeagueStats
et la durée de `scripts/update_all.py` seront chronométrés quand la phase qui les remplace en aura
besoin (phase 2 pour le pipeline, phase 6 pour le client). Seule trace existante pour le scrape :
109 à 163 min (`TODO.md`, 3.5).

## Scraping d'une page (spike, [SPIKE_LOLALYTICS.md](SPIKE_LOLALYTICS.md))

| Méthode | Temps par page de champion |
|---|---|
| Python, Firefox + Selenium (délais fixes de 2 s + 2 s, puis défilement) | non chronométré seul ; scrape complet 109 à 163 min (`TODO.md`, 3.5) |
| Chrome headless, CDP, défilement des 5 lignes | 15,3 s |
| GET HTTP seul (état Qwik) | 0,23 s |

## Phase 3 : modèle (SPEC-64 §4.8)

Mesuré le 2026-12-11, même machine, mêmes entrées (fixtures de parité) : Rust par
`cargo test --release -p ls-model --test bench -- --ignored --nocapture`, Python par
`python -m scripts.parity.baseline --model`. Draft : Aatrox, Vi, Ahri, Jinx, Thresh contre Darius,
Graves, Yasuo, Ezreal, Lulu (logit 0,234520 des deux côtés, K de shrink 1552 et 5854,9).

| Mesure | Python | Rust (release) | Gain |
|---|---|---|---|
| Chargement de l'évaluateur (`parity.db`, médiane de 5) | 516 ms | 231 ms | ×2,2 |
| Évaluation d'une draft complète (`team_logit`, médiane de 1 000) | 18,4 µs | 2,6 µs | ×7 |
| Entraînement complet sur `crawl_parity.db` (500 parties, 11 976 images ; 2 modèles et validation croisée à 5 blocs) | 21,0 s | 0,54 s | ×39 |

L'évaluation d'une draft n'est plus un coût : le seuil de fluidité se joue en phase 4 sur la
recherche, qui en enchaîne des milliers.

## Phase 4 : draft (SPEC-65 §4.5)

Mesuré le 2026-12-12, même machine, même corpus (sonde `draft_recommend` : 697 drafts, 5 338 préfixes) :
Rust par `cargo test -p ls-draft --release --test bench -- --ignored --nocapture`, Python par
`python scripts/parity/baseline.py --draft`. Contexte construit une fois par draft, lecture de la session
hors chrono ; p90 par `statistics.quantiles(n=10)[8]` des deux côtés.

| Recommandation (`recommend` / `_provide`) | Python | Rust (release) | Gain |
|---|---|---|---|
| Médiane | 12,5 ms | 0,16 ms | ×78 |
| p90 (seuil bloquant 200 ms) | 14,1 ms | 0,28 ms | ×50 |
| Max | 276,5 ms | 0,81 ms | ×340 |

Le calcul de la draft n'est plus le poste lent : les secondes des tours lents de la phase 0 viennent des
requêtes LCU, qui se jouent en phase 5.

## Phase 5 : boucle du Live Coach (SPEC-66 §4.4)

À remplir après les 3 parties réelles de @pj35 avec `ls-coach` (Live Coach Python fermé). Le journal des
tours garde le format du Python, à côté de la base (`logs/draft_monitor_ticks.log`) :

```bash
python scripts/parity/baseline.py --logs <dossier de la base>/logs
```

À comparer aux tableaux de la première section : délai « draft vue », tours lents (> 3 s) par phase, médiane
et maximum par étape. Seuil du critère 7 : aucun tour au-delà de `TICK_ALERT_S`.

| Mesure | Python | Rust |
|---|---|---|
| Délai « draft vue » (médiane) | 1,0 s (361 drafts) | 0,0 s (36 drafts, max 0,1 s) |
| Tours lents | voir plus haut | 4 en 36 drafts (max 4,8 s, étape `phase`, aucun en champ select) |

Relevé le 2026-12-27 sur l'application, du 2026-12-13 au 2026-12-27.

## Phase 6a : draft vue dans l'application (SPEC-67 §4.5)

À remplir après au moins 20 drafts réelles de @pj35 avec l'application Rust (client et Live Coach Python
fermés). Deux délais, comptés depuis l'entrée en champ select :

- **draft vue** : première lecture de la draft par la boucle, seule mesure du Python ;
- **draft affichée** : accusé du front une fois la scène dessinée, écrit une fois par draft. C'est sur elle que
  porte le seuil bloquant du critère 7 : **p90 ≤ 1 s**. Ne comptent que les drafts dont l'écran était déjà
  ouvert, ou que l'application a ouvert seule (partie trouvée).

```bash
python scripts/parity/baseline.py --logs <dossier de la base>/logs
```

| Mesure | Python | Rust |
|---|---|---|
| Draft vue (médiane, p90, max) | 1,0 / 4,9 / 22,3 s | 0,0 / 0,0 / 0,1 s |
| Draft affichée (médiane, p90, max) | non mesurée | 1,2 / 1,9 / 2,3 s |

Relevé le 2026-12-27 sur 36 drafts réelles. Le p90 de la draft affichée dépasse le seuil de 1 s : seuil levé par
@pj35 à la bascule ([BASCULE.md](BASCULE.md)).
