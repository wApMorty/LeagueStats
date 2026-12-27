# SPEC-65 — Migration Rust, phase 4 : `ls-draft` (moteur de draft, recommandations, loadout)

**Statut** : ✅ Terminée le 2026-12-27 : implémentée le 2026-12-12 (342 à 349, écarts en §8), recette de @pj35 par
l'usage, 32 parties ([BASCULE.md](../migration/BASCULE.md)). Rédigée le 2026-12-11, arbitrages validés par @pj35 le 2026-12-11 (§2).

**Origine** : @pj35, 2026-12-11 — « Migration Rust Phases 3 à 7, dans des specs séparées » ; phase 4 de
l'[ADR-005](../adr/ADR-005-migration-rust.md) : « `ls-draft` : moteur de draft, recommandations, loadout ».

**Effort** : ~5 jours, 8 tâches (§5, 33 pts).

---

## 1. Constat

Mesuré le 2026-12-11 sur `7612efb`.

- **Code Python** : `src/draft` 6 086 lignes (27 fichiers), plus `src/assistant.py` (380),
  `assistant_trio_facade.py` (105), `role_inference.py` (127), `pool_manager.py` (512) et `user_prefs.py`
  (325) que le moteur appelle.
- **Pur ou presque** : `phases.py` (« Pure draft-phase predicates »), `pick_advice.py`, `swap_advice.py`,
  `duel_summary.py` (« lecture pure, aucune requête »), `state.py`, `state_parser.py` (charge utile LCU →
  `DraftState`), `scoring.py`, `search.py` (SPEC-12, SPEC-48), `recommendations.py`, `snapshot.py`
  (SPEC-21 §4.5), `role_inference.py`.
- **I/O LCU ou console** : `automation.py` (survol automatique), `ban_advice.py` (survol du ban),
  `loadout_lcu.py` (écriture de la build), `phase_tracker.py`, `lifecycle.py`, `tick_timer.py`,
  `commands.py` (lecture de stdin), `display.py` (console), `memory_diagnostics.py`.
- **Loadout** : `loadout.py` (727 lignes) lit `pageProps` du JSON `__NEXT_DATA__` de OneTricks par
  `requests` (`fetch_page`, `loadout.py:96`) ; `loadout_import.py` décide à chaque tour de la build cible et
  ne l'écrit que si elle change.
- **Référence de fluidité** (BASELINE.md) : draft vue médiane 1,0 s, p90 4,9 s, max 22,3 s (361 drafts) ;
  étape `draft` des tours lents médiane 3,5 s, max 37,9 s (calcul et requêtes LCU mêlés).
- **Corpus** : `parity.db` a 469 prédictions avec leurs picks (sonde `predictions_split`) ; le rejeu de
  219 parties de `crawl.db` (mémoire du 2026-11-01) a servi aux études de stratégie.
- **Cache des bans** : `pool_ban_recommendations`, recalculé après scrape (`pipeline.py:401`), sans table
  Rust (SPEC-62 §7).

## 2. Objectif et arbitrages

Porter le moteur de draft (état, recherche, recommandations, bans, analyse finale, loadout) en fonctions
pures sur `ls-model`, aux mêmes classements que le Python, et sous 200 ms p90 par recommandation.

| Sujet | Décision |
|---|---|
| Seuil de fluidité | **Validé (@pj35, 2026-12-11)** : bloquant, calcul d'une recommandation ≤ 200 ms p90 sur le corpus du banc (release, PC de @pj35) |
| Ce qui touche le LCU (survol, ban, écriture de build, phase, cycle de vie, chronomètre) | **Validé (@pj35, 2026-12-11)** : `ls-live`, phase 5. Ici, la décision pure (quoi survoler, quelle build écrire) |
| Corpus de parité | **Validé (@pj35, 2026-12-11)** : 469 drafts de `parity.db`, chacune déroulée pick par pick (préfixes dans l'ordre des slots), plus 219 drafts de `crawl_parity.db` ; comparaison du top-n complet (ordre et scores) à chaque préfixe |
| Lecture OneTricks | **Validé (@pj35, 2026-12-11)** : `ls-scrape::onetricks` de la phase 3, cache mémoire par (champion, poste, adversaire) dans `ls-live` ; `ls-draft` ne reçoit que `pageProps` décodé |
| `commands.py`, `display.py`, `memory_diagnostics.py`, `pool_selection` interactif | **Validé (@pj35, 2026-12-11)** : non portés (console, stdin, diagnostic RSS) ; le pool se lit dans `pools` et `role_pools` |
| Cache des bans | **Décidé ici** : migration `0005_pool_bans.sql`, recalcul ajouté à `refresh::after_scrape` |

## 3. Approches considérées

| Approche | Pour | Contre |
|---|---|---|
| **A. Moteur sans état : `recommend(&Context, &DraftState) -> Recommendation`**, le contexte (matrices, maîtrise, pool, stratégie) construit une fois par draft (retenue) | Rejeu déterministe, parité directe, aucun verrou | Le contexte se reconstruit au changement de pool ou de stratégie (rare) |
| B. Port de `Assistant` et de son état mutable | Calque du Python | État partagé entre fils, difficile à tester et à paralléliser |

La recherche (`search.py`, top-n 12) se parallélise par `rayon` si le bench le demande, pas avant
(mesure 2026-10 : le top-n 12 change le n° 1, il reste donc à 12).

## 4. Détail

### 4.1 Correspondance des modules

| Python | Rust (`rust/crates/ls-draft/src/`) |
|---|---|
| `state.py`, `phases.py`, `state_parser.py`, `role_inference.py` | `state.rs` (`DraftState`, `ChampionAction`), `phases.rs`, `parse.rs` (`parse_session(&serde_json::Value) -> DraftState`), `roles.rs` |
| `scoring.py`, `search.py`, `recommendations.py`, `assistant.py`, `assistant_trio_facade.py` | `scoring.rs`, `search.rs` (`CandidatePool`, `DraftSearch`), `recommend.rs` (`Context`, `recommend`) |
| `ban_advice.py` (calcul), cache des bans de pool | `bans.rs` |
| `final_analysis.py` (calcul), `reality_check.py`, `outcome_tracker.py` (rapprochement pur), `calibration_notice.py` | `final.rs`, `reality.rs`, `outcome.rs`, `calibration_notice.rs` |
| `snapshot.py`, `pick_advice.py`, `swap_advice.py`, `duel_summary.py` | `snapshot.rs` (struct `serde`, sera l'IPC de la phase 6), `pick_advice.rs`, `swap_advice.rs`, `duel.rs` |
| `loadout.py` (sélection), `loadout_import.py` (décision) | `loadout/build.rs` (`build_for(page, ratio)`), `loadout/target.rs` (`Target::next(&DraftState, last_written) -> Option<Build>`) |
| `pool_manager.py`, `user_prefs.py` (lecture) | `pool.rs` sur les dépôts `pools`, `role_pools`, `strategies`, `settings` de `ls-db` |

`ls-draft` ne fait aucune I/O hors lecture de la base au `Context::load(&Db, account)` ; aucune
dépendance réseau (`rg reqwest rust/crates/ls-draft` vide).

### 4.2 Constantes

`draft_config` et `role_inference_config` passent dans `ls-domain::config::draft` et `::roles` (même règle
qu'en phase 3).

### 4.3 Base

`0005_pool_bans.sql` : `pool_bans(pool_id INTEGER REFERENCES pools(id) ON DELETE CASCADE, rank INTEGER,
champion_id INTEGER, score REAL, computed_ms INTEGER, PRIMARY KEY (pool_id, rank)) STRICT, WITHOUT ROWID`.
Les index par `pickrate` que SPEC-62 réservait à leur consommateur s'ajoutent ici si le bench les montre
utiles. Cache `.sqlx/` régénéré.

### 4.4 Parité

- **Sondes** : `draft_parse` (sessions LCU enregistrées des tests Python, `tests/fixtures/`),
  `draft_recommend` (corpus de §2 : par préfixe, top-n, scores, raisons), `draft_bans`, `final_analysis`,
  `pick_advice`, `swap_advice`, `loadout_build` (pages OneTricks enregistrées), `loadout_target`
  (séquences de lock, trade, correction de poste).
- Le dump Python construit les drafts comme le Live Coach (même `Assistant`, même stratégie active).
- `ls-draft/tests/parity_<groupe>.rs`, 1e-9 sur les flottants, égalité stricte des classements.

### 4.5 Bench

Test `#[ignore]` `ls-draft/tests/bench.rs`, lancé en `--release` : `Context::load` puis `recommend` sur
chaque préfixe du corpus ; affiche médiane, p90, max. Bloquant : p90 ≤ `DRAFT_RECOMMEND_P90_MS` (200,
`ls-domain::config::draft`, origine §2). Python mesuré par `scripts/parity/baseline.py --draft` sur le même
corpus. Résultats dans BASELINE.md.

## 5. Tâches

| # | Tâche | Pts | Dépend de |
|---|---|---|---|
| 342 | État : `DraftState`, phases, `parse_session`, rôles, pool et préférences en lecture ; sonde `draft_parse` | 5 | SPEC-64 |
| 343 | Moteur : scoring, `DraftSearch`, `Context`, `recommend` ; sonde `draft_recommend` sur le corpus | 5 | 342 |
| 344 | Bans : conseil de ban, cache `pool_bans`, migration, recalcul après scrape ; sonde `draft_bans` | 3 | 343 |
| 345 | Fin de draft : analyse finale, vérification des postes, rapprochement des prédictions, avis de calibration ; sonde `final_analysis` | 5 | 343 |
| 346 | Conseils et instantané : `snapshot`, place de pick, échange de rôle, duel ; sondes | 3 | 343 |
| 347 | Loadout : sélection de build, décision de cible ; sondes `loadout_build`, `loadout_target` | 5 | 342, SPEC-64 (338) |
| 348 | Corpus `crawl_parity.db` dans le dump, bench bloquant, `baseline.py --draft` | 5 | 343 |
| 349 | Clôture : BASELINE.md, ADR-005, statuts, `TODO.md`, index | 2 | 344 à 348 |

## 6. Critères d'acceptation

1. Dans `rust/` : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` et
   `cargo test --workspace` passent sous Windows et Linux.
2. `cargo deny check`, `cargo xtask layers` et `cargo sqlx prepare --workspace --check -- --all-targets`
   passent ; `ls-draft` ne dépend que de `ls-domain`, `ls-db`, `ls-model`.
3. `rg -n "sqlx::query|reqwest" rust/crates/ls-draft` ne trouve rien.
4. `cargo test -p ls-draft` passe avec les sondes de §4.4 ; inverser deux candidats d'un cas
   `draft_recommend` le fait échouer avec le chemin JSON de l'écart.
5. `cargo test -p ls-draft --release --test bench -- --ignored` affiche un p90 ≤ 200 ms.
6. `cargo run --release -p ls-update -- --out <tmp>` remplit `pool_bans` pour chaque pool.
7. `git diff master -- src tests/conftest.py` vide ; `python -m pytest tests/ -v` reste vert.
8. BASELINE.md (« Phase 4 » : médiane et p90 Python contre Rust), ADR-005, statut de cette spec,
   `docs/specs/README.md`, `TODO.md` à jour. Pas d'entrée `CHANGELOG.md`.

**Vérification de bout en bout** : critère 5 sur le PC de @pj35, puis sur 20 drafts réelles de
`prediction_picks` de l'import à blanc, le n° 1 Rust égale le `recommended_champion_id` enregistré quand
pool, stratégie et modèle n'ont pas changé depuis (écarts expliqués dans BASELINE.md).

## 7. Hors périmètre

- ❌ Survol, ban, écriture de build, phase, cycle de vie, chronomètre : `ls-live`, phase 5.
- ❌ Affichage de la draft : phase 6a.
- ❌ Console (`commands.py`, `display.py`), diagnostic RSS : non portés (§2).
- ❌ Nouveau terme ou nouvelle stratégie : gel des fonctionnalités (ADR-005).

## 8. Écarts d'implémentation

Consignés pendant `/implement` (tâches 342 à 349, 2026-12-11 et 2026-12-12).

- **Signatures (§4.1)** : `parse_session(session, &mut forced_roles, distributions) -> Parsed` (le Python
  purge les rôles forcés et lit les distributions) ; `build_for(general, Option<duel>)` (le ratio se lit
  dans la page du duel) ; le module de fin de draft s'appelle `final_analysis.rs` (`final` est réservé).
  `Context::models()` et `Context::strategy()` servent l'analyse finale et l'instantané.
- **Constantes (§4.2)** : celles de `role_inference_config` restent dans `config::analysis`, où elles
  étaient déjà. `MODEL_VERSION` et les réglages de l'avis de calibration sont dans `config::draft`.
  `SEARCH_TOP_N` vaut 8 comme dans le Python (la mesure de 2026-10 parlait de 12).
- **Cache des bans (§4.3)** : `pool_bans` porte aussi `best_response_champion`, `best_response_value` et
  `matchups_count`, que le cache Python garde et que le conseil de ban réaffiche. Le recalcul tourne après
  celui du K du shrink : le Python calculait les bans avec le K précédent (corrigé côté Rust).
- **Candidats de la réponse du vis-à-vis** : tous les champions joués sur la lane, par parties décroissantes
  (`get_lane_popularity`), sans le seuil de 1 % de la règle D.
- **Corpus (§2, §4.4)** : 478 prédictions de `parity.db` (et non 469), joueur local à la cellule du
  `picked_champion_id`, sinon au poste top ; 219 parties de `crawl_parity.db`, poste local tournant
  (`rang % 5`), stratégies système tour à tour, bans réels. Seuls les préfixes où le joueur local a encore
  à jouer sont gardés : 697 drafts, 5 338 préfixes, 159 avec une réponse du vis-à-vis. Fixtures
  `draft_recommend` : 22,4 Mo.
- **Critère 6** : `ls-update --out` lance un scrape réseau complet ; vérifié par `ls-model/tests/refresh.rs`
  (`after_scrape` sur `parity.db` importé avec des pools : 82 et 71 menaces écrites). Le lancement réel
  reste à @pj35.
- **Tests** : `ls-model` et `ls-draft` compilés en `opt-level = 3` en debug (`rust/Cargo.toml`) : parité de
  la recommandation 185 s → 41 s.
- **Limites connues** : `serde_json` sans `preserve_order` trie les clés des pages OneTricks, ce qui ne joue
  qu'à égalité exacte de part entre onglets ; une substitution de sorts autre qu'à deux sorts rend `None` ;
  `infer_team_roles` omet (au lieu de lever) plus de cinq champions libres.
- **Laissé à la phase 5** : survol et ban automatiques, caches de l'importeur et des conseils, lecture de la
  séquence de pick dans `db_meta`, chargement des pages OneTricks, écriture de la build, console, bus,
  écritures en base du rapprochement et de l'avis de calibration, `format_summary`.
