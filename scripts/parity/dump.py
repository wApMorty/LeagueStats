"""Génère les cas de parité Python -> Rust (SPEC-61 §4.5, tâche 309 ; SPEC-62 §4.7, tâche 319).

Chaque sonde lit `tests/fixtures/parity/parity.db` (lecture seule), calcule la sortie Python de
la fonction testée et écrit un cas par fichier dans `tests/fixtures/parity/cases/<sonde>/` :
    {"probe", "input", "output", "tolerance": {"float_abs": 1e-9}}

Une sonde produit `(input, output)` ou `(input, output, tolerance)` ; sans tolérance, le défaut
est `{"float_abs": 1e-9}`.

Sondes :
- `champion_names` : normalisation des noms de champions (SPEC-61), un cas par nom.
- `reference_tables` : référentiel (SPEC-62 §4.7), deux cas par table (`champions`,
  `champion_roles`, `matchups`, `synergies`, `champion_scores`) :
  - `{"table", "part": "sums"}` : `count` total ; si la table a un poste (`role`) ou un
    périmètre (`scope`), `groups` par valeur, avec `count` et la somme de chaque mesure (`games`
    pour les matchups et synergies, `share` des parts, les six scores des scores). Tolérance
    `float_abs` 1e-6. Règle des sommes : les NULL sont ignorés, comme SQL `SUM` ; une somme sans
    aucune valeur non NULL vaut `null`. `champions` n'a que `count`.
  - `{"table", "part": "rows"}` : `count`, `first` (10 premières lignes), `last` (10 dernières),
    triées par la clé de la table Rust. Tolérance 1e-9.
  Les noms de colonnes sont ceux de la NOUVELLE base (SPEC-62 §4.3), pas ceux de parity.db.
- `predictions_split` : un cas par prédiction (ordre `rowid`), entrée `{ally, enemy, lanes}` en CSV
  brut, sortie le découpage de `src/repositories/predictions.py:181-182` (`roles` vaut `null` sans
  `lanes`).
- `one_per_opponent` : `_one_per_opponent(direct, indirect)` (SPEC-63 §4.9), 20 couples
  `(champion, lane)` de `matchups` plus 5 cas limites écrits à la main. Entrée `{direct, indirect}`
  (lignes `[id, wr, d1, d2, pr, n]`).
- `select_lanes` : `select_lanes(dict(pairs))` (seuil par défaut), un cas par champion de
  `champion_lanes` plus 4 distributions dégénérées. Entrée `{pairs}` (`[poste, part]`, top -> support).
- `completeness` : `check_completeness` sur `parity.db` et sur 3 copies en mémoire dégradées.
  Entrée `{champions, matchups, synergies}` (comptes par champion, 0 compris) ; sortie
  `{passed, blocking, warnings, incomplete}`.
- `mt_random` : `random.Random(seed)` de CPython (SPEC-64 §4.5), seeds 0 et 42, un générateur neuf
  par cas. Entrée `{seed, method, n?, k?}` ; `random` (1 000 tirages), `randrange` (200 tirages
  pour chaque `n` de `MT_RANDRANGE_NS`), `choice` (50 tirages sur `range(173)`), `sample`
  (`sample(range(n), k)`, chemin du pool et chemin de l'ensemble).
- `shrink` (SPEC-64 §4.5, tâche 332) : `fetch_samples` puis `estimate_shrink_k` et
  `estimate_signal_variance` par table (`part: signal`) ; `shrunk_lane_winrates` et `lane_strength`
  pour `None` et chaque poste (`part: shrunk_lane_winrates` / `lane_strength`, clés en noms) ;
  `read_shrink_k` et `shrink_is_measured` pour quatre contenus de `db_meta` (`part: stored`, les
  K de `db_meta` passés dans l'entrée). Sur une copie en mémoire de `parity.db` (`_memory_database`).
- `champion_scores` : `GlobalScoreCalculator.calculate_all` sur la copie, `save_champion_scores`
  capturé ; un cas par champion, sortie `{poste ou "all": six scores}`.
- `scoring` : 200 cas `kind: score` (champion, équipe ennemie partielle, bans, `enemy_lanes`,
  `player_lane`, `lane`, garde-fou ouvert un cas sur deux) sortie `score_against_team`,
  `avg_delta2`, `avg_winrate`, `synergy_bonus`, `final_score` ; 20 cas `kind: team_winrate`.
- `calibration` : trois jeux de prédictions labellisées (toutes, `spec43-v1`, `spec13-v1`) et un
  jeu dégénéré ; sortie `buckets`, `brier`, `suggest_scale`, `auc`, `scale_interval` (0,9 ; 200 ; graine 0).

- `game_eval` (SPEC-64 §4.5, tâche 333) : 200 drafts tirés des `predictions` (`random.Random(0)`),
  équipes partielles, postes parfois inconnus ; entrée `{k_matchup, k_synergy, allies, enemies}`
  (`[nom, poste ou null]`, les K lus dans `db_meta` et passés au cas), sortie `team_logit`,
  `win_probability`, `contributions` de chaque champion dans l'ordre, `duels` (`duel_points`,
  `matchup_logit`, `has_matchup_data` de chaque paire allié/ennemi), `synergies` (`synergy_points`,
  `synergy_logit` des paires de chaque camp), `champions` (`strength_points`, `intrinsic_logit`,
  `draw_points`). Les `GAME_EVAL_CALIBRATED` premiers drafts sont rejoués sous les K de
  `GAME_EVAL_CALIBRATION` (SPEC-68 tâche 372 a, entrée `calibration` : un artefact appliqué).
- `mastery` : entrées synthétiques à graine fixe (3 joueurs, 12 champions, 300 parties) ; un cas par
  fonction pure (`part` : `shrink_k`, `masteries`, `term`, `win_points`, `ci95`, `decide`,
  `leave_one_out`, `matchup`, `logistic` avec bootstrap à 200 tirages).
- `strategy` : `part: draft` (mêmes drafts que `game_eval`, quatre stratégies système et deux perso
  passées dans l'entrée), `validate` (15 dicts dont les invalides, sortie `{ok}` ou `{error}`),
  `parse` et `find`.
- `exposure` : `lane_popularity`, `d_scores` sur 50 états de draft, `exposure_tree` sur chaque pool de
  `pools.json` (noms ramenés à ceux de la base) et sa lane dominante. Les tris du Python départagent
  déjà les égalités par nom sans casse : aucun tri secondaire n'est ajouté ici.

- `blindability` (tâche 334) : `compute_blindability` sur `parity.db` (matrices des postes et tirages).
- `pick_order` : `pick_order`, `to_meta`, `from_meta` sur les matrices de `parity.db`, des matrices
  dégénérées ou tirées au sort, et des valeurs `db_meta` valides ou non.
- `pool` : pour chaque pool de `pools.json` (noms ramenés à ceux de la base) et sa lane dominante :
  `dominant_lane` (`part: dominant`), `PoolEvaluator` (`evaluator` : valeurs, `counter_value` avec et
  sans plancher, `coverage`), `PoolScorer` (`scorer` : blind, `pool_score`, `swap_cards`) et
  `generate_pool` (`generate`). Les K de `db_meta` sont passés dans l'entrée.
- `bans` : `BanRecommender._rank_threats` par pool (tri secondaire par nom sur les égalités exactes,
  décision 5 du plan), avec et sans exclusions.
- `recommend` : `tier_list` (`generate_tier_list` par poste et type d'analyse), `recommendations`,
  `trios` (holistique, blind + duo, duo d'un champion fixé), `trio_error` (messages des `ValueError`),
  `tactics` et `team`. Les fonctions qui impriment (`TrioTacticsReporter.analyze`,
  `TeamAnalyzer.analyze_teams`) n'ont pas de sortie : la sonde refait leur calcul avec les accesseurs
  de la base et vérifie qu'il retombe sur ce que la fonction imprime (sortie capturée). La section
  « WEAK AGAINST » de `analyze` ne s'imprime jamais (bug Python figé, voir `trio_tactics.py`) :
  elle n'a pas de cas ici, le Rust la corrige et la teste dans `tests/pools.rs`.

- `lane_indices` (tâche 336) : `analysis/lane_indices.py` sur `crawl_parity.db` (lecture seule).
  `part: compute` (`games`, `gain`, `effects`, sans `computed_utc`), `lane_rows` (20 parties du crawl
  tirées au sort, dont 2 sans ligne ; entrée `{game_id}`), `lane_rows_inline` (parties réduites aux
  champs lus, remake, timeline courte, rôle ambigu, kills à la borne de 6:00 ; entrée `{game,
  timeline}`), `expected` (30 couples tirés des effets calculés, plus cas limites ; entrée `{role,
  champion, opponent, indices}`, `indices` nul : ceux de `compute`).

- `winprob_fit` (tâche 337) : `train.load`, `model.fit` et `model.evaluate`, `train.cross_validate` sur
  `crawl_parity.db` (lecture seule, draft à 0 comme avec un chemin donné), deux fois : plafond par
  défaut (toutes les images) et `WINPROB_MAX_ROWS` réduit à la moitié des images (le tirage
  MT19937 garde une image sur deux). Entrée `{part, max_rows[, inputs]}` ; `part: load` (comptes
  d'images, taux de victoire bleue, 1e-9), `fit` (`mean`, `scale`, `weights` des modèles `model` et
  `gold`, 1e-6), `evaluate` et `cross_validate` (Brier et écart par décile, 1e-4).

- `coaching_metrics` (tâche 338) : `coaching/metrics.py` sur les 40 parties personnelles. `part: game`
  (entrée `{game_id}`) : `compute_metrics` avec écran de fin (`with_eog`, une partie sur
  `COACHING_NO_EOG_EVERY` pour `without_eog`) et sans timeline (`no_timeline`), en colonnes (par
  participant : équipe, poste, champion, valeurs dans l'ordre de `METRICS`, `null` si omise), et
  `death_trades` à 14 et 25 min ; `part: edited` (entrée `{game_id, game_edits, timeline_edits,
  truncate_frames, no_eog}`) : parties modifiées (remake, durée nulle, compteur absent, timeline
  tronquée, postes ambigus, image manquante), sortie `{rows}` ou `{error}` ; `part: format` :
  `format_value` de chaque métrique sur des valeurs limites.
- `grid` : `reference_from`, `norm_reference`, `z_score` sur des valeurs tirées (`part: reference`),
  `objective_from_history` sur des historiques OneTricks synthétiques à graine fixe, parties mal
  formées comprises (`part: objective`, un cas par historique, les cinq postes).
- `coaching_findings` : `analyze_pending` sur les 40 parties dans l'ordre, tables `game_metrics` et
  `game_findings` en mémoire (DDL de la migration a4d2e9c7b813), objectifs synthétiques fixes en
  entrée (`objectives` par poste, aucun pour un champion multiple de `skip_modulus`). Sortie : les
  analyses, les lignes du joueur de `game_metrics`, un résumé des lignes des autres participants
  (nombre et somme par participant) et `game_findings`.
- `progression` (tâche 339) : `coaching/progression.py` et les pures de `goals.py` sur l'historique
  des 40 parties après `analyze_pending` (mêmes objectifs synthétiques que `coaching_findings`).
  `part: history` (un cas par poste ; entrée `{role, objectives, skip_modulus}`) : `patterns`,
  `profile`, `objective_gaps`, `trends`, `window_gaps` (10, 20 et 40 parties), `_target` et
  `_objective_value` de chaque métrique de la grille ; `part: lower_tail` ; `part: lp_scale` ;
  `part: lp_changes` (photos synthétiques à graine fixe) ; `part: scenario` : un script d'étapes
  (`propose`, `set_goal`, `judge_all`, `review`...) rejoué sur une copie en mémoire avec les tables
  des axes, des rangs et des impacts, sortie le résultat de chaque étape, les axes et les verdicts.
- `results` : `coaching/results.py` sur des parties synthétiques à graine fixe (`part: synthetic` :
  sessions, session en cours à plusieurs instants, bandes d'or, de durée, rangs de session,
  adhérence) et `part: repo` (`CoachingRepository.result_games` sur les 40 parties, prédictions
  liées tirées à graine fixe).

- `draft_parse` (SPEC-65 §4.4, tâche 342) : `DraftStateParser.parse` et les prédicats de `phases.py`.
  Entrée `{session, forced_roles}` (session LCU de champ select, postes forcés `{championId: poste}`) ;
  sortie `state` (tous les champs de `DraftState`, clés de cartes en chaînes, ensembles triés),
  `player_champion` (id ou `null`), `forced_roles` après purge et `phases` (les sept prédicats, les deux
  à deux états contre un `DraftState` vide). Les distributions de postes ne sont pas dans l'entrée : le
  Rust les relit de `parity.db` (`get_all_champion_lane_distributions` sur la copie mémoire). Cas : les
  5 sessions de `tests/fixtures/lcu_forms/`, 5 sessions reprises à la main des tests de
  `tests/regression/` (cellule 0 en acteur, bans simultanés, sans action) et 40 sessions synthétiques
  tirées des prédictions (préfixes de picks de 0 à 10, deux côtés, poste forcé sur un champion présent
  et un absent, postes assignés ou non, échanges, minuteur).

- `draft_recommend` (SPEC-65 §4.4, tâche 343) : `DraftStateParser.parse` puis `DraftRecommender._provide`
  sur chaque préfixe d'une draft. Un cas = une draft : entrée `{k_matchup, k_synergy, pool, strategy,
  mastery_games, sessions}` (`pool` en identifiants dans l'ordre du pool, `strategy` par nom,
  `mastery_games` en `[nom, points]`, `sessions` = les sessions LCU des préfixes de 0 à 10 picks
  verrouillés dans l'ordre des slots B1 R1 R2 B2 B3 R3 R4 B4 B5 R5, ceux où le joueur local a encore
  un pick à jouer), sortie = une liste par préfixe
  (`player_lane`, `direct_counter`, `results`, `parts`, `exposure`, `games_by_champion`, `skipped`,
  `base_probability`), tous les champions en identifiants. Corpus de `parity.db` : les prédictions à 5
  alliés, 5 ennemis et 5 postes alliés distincts ; côté bleu pour un `rowid` pair, rouge sinon ; joueur
  local = la cellule du `picked_champion_id` s'il est allié, sinon celle du poste `top` ; pool = le
  premier pool de `pools.json` de ce poste, sinon `CHAMPIONS_BY_ROLE` ; stratégie de la prédiction
  (inconnue : celle par défaut) ; maîtrise tirée de `random.Random(rowid)`. `_draft_recommend_case`
  produit un cas depuis la description d'une draft : la tâche 348 s'en sert pour le corpus du crawl.

- `draft_bans` (SPEC-65 §4.4, tâche 344) : `BanAdvisor._ban_lane`, `_recommendations` et `advice` sur
  un moniteur minimal. Un cas = un état de draft, un pool et ce que le moniteur sait de lui. Entrée
  `{k_matchup, k_synergy, pool, pool_lane, declared_lane, has_pool_name, cached, state, limit}` : `pool`
  en identifiants, `cached` = les lignes que `get_pool_ban_recommendations(nom, 15)` rend pour le pool
  nommé (`[id, menace, valeur, id de la réponse, matchups]`, `[]` sans cache), `has_pool_name` faux = pas
  de nom de pool (jamais de cache), `state` = `{ally_picks, enemy_picks, ally_bans, enemy_bans,
  ally_positions, local_cell}`. Sortie `{ban_lane, recommendations (3 lignes), advice (limit lignes),
  gains}`, champions en identifiants. Variantes par pool de `pools.json` : cache utilisé, filtré par des
  bans, épuisé par les indisponibles, poste joué différent du déclaré, sans nom de pool, poste assigné
  par le client, poste dominant, cache absent ; plus un pool vide.

- `blind_pick` (SPEC-66 §4.2, tâche 354) : `HoverAutomation.get_best_champion_from_pool` sur le moniteur de
  `draft_recommend`, par pool et stratégie système. Entrée `{k_matchup, k_synergy, pool, lane, strategy,
  mastery_games}`, sortie = deux identifiants : sans ban, puis le premier banni.

- `final_analysis` (SPEC-65 §4.4, tâche 345) : le calcul de la fin de draft. Un champ `kind` par famille,
  fichiers `analysis_`, `reality_`, `outcome_` et `calibration_`. `analysis` : `part: draft` (24 drafts de
  `parity.db`, dont trois sur huit à 6 picks : `build_final_analysis` d'un moniteur minimal ; entrée
  `{k_matchup, k_synergy, session, mastery_games, lanes, fallback_lane, fiche, duel, indices, loadout}`,
  `lanes` = postes passés à l'analyse (ceux de la draft, écart de SPEC-27, lane absente, doublon, aucun),
  `fiche`, `duel`, `indices` et `loadout` = ce que la fiche, OneTricks, `db_meta` et le chargeur de build
  rendent, remplacés dans le Python par ces valeurs ; sortie `analysis` = `asdict(FinalAnalysis)` plus
  `duel_cells`, `evaluation_line` et `face_offs`), `part: format` (`duel_cell` et `evaluation_of` sur
  des valeurs limites), `part: face_offs` (équipes de 0 à 5 champions). `reality` : 24 relevés `allPlayers`
  dégradés de dix façons (`resolve_champions`, `real_lanes`, `compare`). `outcome` : `part: parse`
  (`_parse_created_utc`, en secondes Unix), `part: match` (8 lots : `_temporal_candidates`, tri par écart,
  `_composition_confirms` de chaque paire retenue). `calibration` : `should_trigger`, `next_version` et
  `diagnose` (jeux réels, tronqués, synthétiques ; avec la ligne de `format_proposal`).

- `pick_advice` (SPEC-65 §4.4, tâche 346) : `pick_advice` et `request_effect` sur 160 tirages à graine
  fixe (ligne de `parity.db`, lignes tirées, `db_meta` absent ou illisible ; rangs mélangés, postes,
  cellules, échanges). Entrée `{meta, lane, my_cell, ranks, swaps}`, sortie `{advice, effects}` (l'effet de
  chaque cellule de 0 à 9 et de la cellule 99).
- `swap_advice` : `has_open_swap` et `role_swaps` sur 120 drafts de `parity.db` (alliés absents ou sans
  poste, deux postes échangés que l'échange corrige, 0 à 5 ennemis). Entrée `{k_matchup, k_synergy,
  allies, enemies, me, swaps}` (`allies` : `[cellule, champion, poste]`), sortie `{open_position,
  open_pick_order, advice}`.
- `duel_summary` : `duel_summary.read` sur les trois pages `tests/fixtures/onetricks_*` qui portent un
  duel, modifiées de 37 façons (entrée `{fixture, edits, page}` : le nom de la page, ses modifications
  `[chemin, valeur]` ou `page` littérale sans fixture), sortie `asdict(DuelSummary)` ou `null`.
- `snapshot` : 30 préfixes de drafts de `parity.db`, `DraftRecommender.provide` sur un moniteur minimal
  dont le bus capte la charge utile (`asdict(DraftSnapshot)`). Entrée `{k_matchup, k_synergy, pool,
  pool_name, strategy, strategies, mastery_games, session, ban_rows, loadout, pick_order_meta}` :
  `ban_rows` (`[champion, gain, réponse, valeur, matchups]`) et `loadout` sont ce que le moniteur
  fournit ; le conseil de phase et la victoire de chaque champion libre sont calculés des deux côtés.

- `loadout_build` (SPEC-65 §4.5, tâche 347) : la sélection de `loadout.py` sur les onze pages
  `tests/fixtures/onetricks_*`, seules (avec `_trim`), par douze paires général + duel (dont des
  croisements), puis sur les quatre premières paires abîmées ou truquées (structure, parties du duel,
  keystone, sorts, runes, compétences, onglets). Entrée `{general, duel, with_trim}` : `general` et `duel`
  sont `{fixture, edits}` (la page enregistrée, modifiée, réduite par `_trim` quand elle est brute) ou
  `null` ; sortie `{build, pair, ranked, ranked_one, ranked_five, runes, runes_five, names, trim}`
  (`pick_build`, `_compute` = `adapt_to_matchup` ou la build générale, `rank_builds`, `rune_pages`,
  `option_name`, `_trim` des cas sans modification). Toutes les sondes tournent avec l'affinage des runes
  au duel corrigé côté Rust seulement (`loadout_fix.py`).
- `loadout_target` : `LoadoutImporter.on_tick` sur dix séquences de ticks (survol, lock, adversaire qui
  apparaît, deux ennemis sur la lane, trade, correction de poste, lock absent, page absente, champion
  inconnu, duel sans page), `get_page` et `apply_build` remplacés. Entrée `{pages, steps}` (`pages` :
  `[champion, poste, adversaire, fixture]`, `steps` : `{session, forced_roles, fallback_lane}`), sortie :
  par étape `{target, written}` (la clé `[champion, poste, adversaire]` si elle change, la build écrite
  si elle l'est).
- `live_replay` (SPEC-66 §4.3, tâche 357, `live_replay.py`) : chaque enregistrement du client de
  `tests/fixtures/parity/lcu/` joué dans le vrai `DraftMonitor`. Entrée `{recording, pools, tail_ms}`,
  sortie : les décisions horodatées (`t`, ms ; `what` = `write`, `prediction`, `outcome`, `capture`,
  `rank` ou `journal`).
- `client_home` (SPEC-67 §4.2, tâche 361 b, `client_home.py`) : `home_view` du client sur les 40 parties
  analysées, à un instant fixe. Entrée : le compte, les axes, verdicts, photos de rang, prédictions et
  champions de la base du cas, l'instant ; sortie : la vue (la carte de rang réduite à ce que l'accueil
  lit).
- `client_draft` (SPEC-67 §4.3, tâche 362, `client_draft.py`) : `stage_view` et `grimoire_view` du client
  sur les 30 instantanés de la sonde `snapshot` (référencés, pas recopiés), plus le cas hors champ select.
  Entrée : le numéro de l'instantané, l'introduction, les skins du client et les champions que Data Dragon
  ne connaît pas ; sortie : `{stage, grimoire}`.
- `client_loadout` (SPEC-67 §4.3, tâche 363, `client_loadout.py`) : la colonne loadout du client.
  `runes_payload`, `normalize_page` et `validate_page` sur les arbres du LCU relevé ; `plan` et `pages`
  sur des instantanés de la sonde `snapshot` et les pages OneTricks de `tests/fixtures/` ; `resolve` et
  `plan_view` sur des fiches de plan en mémoire, des indices et un duel. Entrée discriminée par `op`.
- `client_ingame` (SPEC-67 §4.4, tâche 364, `client_ingame.py`) : la file et l'écran « En partie » du
  client. `en_partie_view` sur une partie, une analyse de fin de draft, les objets, les champions et la
  forme des joueurs de l'entrée ; `file_state` et `state` de la partie trouvée sur les réponses du client
  par chemin. Entrée discriminée par `op`.
- `client_data` (SPEC-68 §4, tâche 368 b, `client_data.py`) : `donnees_view` du client, l'écran Données, sur
  un état de run et un dernier passage écrits dans l'entrée, à un instant fixe. Sortie : la vue, plus
  l'ELO choisi et ceux qui sont proposés.
- `client_pool` (SPEC-68 §4, tâche 369 a, `client_pool.py`) : l'écran Pool du client. `pools_view` et
  `edit` de `pools.py` (avec la logique de la route `/pool/{action}`) sur des pools et des préférences
  écrits dans un dossier temporaire, puis `tree_view` de `pool_tree.py` sur `parity.db`. Entrée
  discriminée par `op` (`view`, `edit`, `tree`).
- `client_meta` (SPEC-68 §4, tâche 369 b, `client_meta.py`) : l'écran Méta du poste du client. `meta_view` de
  `meta_poste.py` et `aside_view` de `pool_swipe.py`, avec la logique des routes `/meta*` de `app.py`
  (génération, création, exclusion, échange, carte passée), sur `parity.db` et des pools et préférences
  écrits dans un dossier temporaire. Entrée discriminée par `op`.
- `client_plans` (SPEC-68 §4, tâche 370, `client_plans.py`) : les écrans Stratégies et Plans de jeu du client.
  `strategies_view` et `edit` de `strategies.py`, `page_view`, `_card` et `save_plan` de `game_plans.py` avec la
  logique des routes `/strategies*` et `/plans*` de `app.py`, sur des préférences écrites dans un dossier
  temporaire et une base en mémoire. Entrée discriminée par `op`.
- `client_games` (SPEC-68 §4, tâche 371 a, `client_games.py`) : les écrans Parties et Post-game du client.
  `games_view` et `game_page` de `review.py` (avec `classement.py` et les graphiques de `charts.py`), sur une
  base en mémoire de parties fictives. Entrée discriminée par `op` (`list`, `page`).
- `client_progress` (SPEC-68 §4, tâche 372 b, `client_progress.py`) : les écrans Rang, Progression et
  Calibration du client. `rank_view`, `progression_view` et `calibration_view` de `data.py` (avec `trends`,
  `patterns`, `diagnose` et les graphiques de `charts.py`) sur des photos, des lignes d'historique et des
  prédictions fictives. Entrée discriminée par `op` (`rank`, `progression`, `calibration`).
- `client_lol` (SPEC-68 §4, tâche 373 a, `client_lol.py`) : les écrans Profil, Historique, Collection et Social
  du client. `read_profile`, `read_history`, `read_game`, `read_collection` et `read_social` de `src/client/`
  sur les réponses figées de `scripts/demo/lcu/`, variées par cas. Entrée discriminée par `op` (`profile`,
  `history`, `game`, `collection`, `social`).

USAGE:
    python -m scripts.parity.dump              # toutes les sondes
    python -m scripts.parity.dump champion_names
"""

import contextlib
import copy
import io
import json
import math
import random
import re
import sqlite3
import sys
from dataclasses import asdict
from datetime import datetime, timedelta, timezone
from collections.abc import Callable, Iterable
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest import mock

from scripts.parity import (
    client_data,
    client_draft,
    client_games,
    client_home,
    client_ingame,
    client_loadout,
    client_lol,
    client_meta,
    client_plans,
    client_pool,
    client_progress,
    live_replay,
    loadout_fix,
)
from src.analysis import (
    blindability,
    calibration,
    champion_scores,
    exposure,
    game_eval,
    lane_indices,
    mastery,
    pick_order,
    pool_generator,
    pool_swipe,
    pool_value,
    recommendations,
    scoring,
    shrink,
    team_analysis,
    tier_list,
    trio_counterpick,
    trio_holistic,
    trio_tactics,
)
from src.analysis.ban_recommendations import BanRecommender
from src.analysis import strategy as strategy_module
from src.analysis.matchup_cache import MatchupCache
from src.calibration_overrides import next_version
from src.champion_name_normalization import (
    denormalize_champion_name_from_url,
    normalize_champion_name_for_onetricks,
    normalize_champion_name_for_url,
)
from src.coaching import findings as co_findings
from src.coaching import grid as co_grid
from src.coaching import goals as co_goals
from src.coaching import metrics as co_metrics
from src.coaching import progression as co_progression
from src.coaching import report as co_report
from src.coaching import results as co_results
from src.coaching.metrics import ROLES, participant_roles
from src.config_constants import (
    analysis_config,
    data_quality_config,
    draft_config,
    game_plan_config,
    scraping_config,
)
from src.config_winprob import winprob_config
from src.constants import CHAMPIONS_BY_ROLE
from src.db import Database
from src.data_quality import check_completeness
from src.draft import calibration_notice, final_analysis, outcome_tracker, reality_check
from src.draft import duel_summary
from src.draft import loadout as draft_loadout
from src.draft import loadout_import as draft_loadout_import
from src.draft import pick_advice as draft_pick_advice
from src.draft import swap_advice as draft_swap_advice
from src.draft import phases as draft_phases
from src.draft.automation import HoverAutomation
from src.draft.ban_advice import BanAdvisor
from src.draft.recommendations import DraftRecommender
from src.draft.search import CandidatePool, DraftSearch
from src.draft.snapshot import Analysis, SnapshotBanAdvice
from src.draft.state import DraftState, Swap
from src.draft.state_parser import DraftStateParser
from src.lane_discovery import select_lanes
from src.lcu_client import LCUClient
from src.parser import _one_per_opponent
from src.repositories.coaching import CoachingRepository
from src.repositories.game_plans import GamePlan
from src.winprob import crawl as wp_crawl
from src.winprob import draft as wp_draft
from src.winprob import form as wp_form
from src.winprob import impact as wp_impact
from src.winprob import model as wp_model
from src.winprob import pending as wp_pending
from src.winprob import report as wp_report
from src.winprob import state as wp_state
from src.winprob import train as wp_train

PROJECT_ROOT = Path(__file__).resolve().parents[2]
PARITY_DB = PROJECT_ROOT / "tests" / "fixtures" / "parity" / "parity.db"
CRAWL_PARITY_DB = PROJECT_ROOT / "tests" / "fixtures" / "parity" / "crawl_parity.db"
CASES_DIR = PROJECT_ROOT / "tests" / "fixtures" / "parity" / "cases"
TOLERANCE = {"float_abs": 1e-9}
SUM_TOLERANCE = {"float_abs": 1e-6}
# Calibration appliquée des derniers cas de `game_eval` : K du code réglés, version `+cal1`.
GAME_EVAL_CALIBRATION = {
    "K_MATCHUP": 0.9,
    "K_SYNERGY": 1.2,
    "MODEL_VERSION": "spec43-v1+cal1",
    "K_INTRINSIC": 1.05,
}
GAME_EVAL_CALIBRATED = 5

# Cas limites (espaces, apostrophes, alias, chaîne vide) absents de la base.
EXTRA_CHAMPION_NAMES = ["Jarvan IV", "Kai'Sa", "Dr. Mundo", "MonkeyKing", "Wukong", ""]

SCORE_COLUMNS = (
    "avg_delta2",
    "variance",
    "coverage",
    "peak_impact",
    "volatility",
    "target_ratio",
)
# Colonnes REAL de la nouvelle base : un entier stocké sort en flottant (`1.0`).
REAL_COLUMNS = {"share", "winrate", "delta1", "delta2", "pickrate", *SCORE_COLUMNS}
MATCHUP_COLUMNS = ("winrate", "delta1", "delta2", "pickrate", "games")

# Tables du référentiel : requête sur parity.db (schéma legacy), colonnes et clé de tri de la
# nouvelle base (SPEC-62 §4.3). `group` : colonne de regroupement des sommes ; `sums` : mesures.
REFERENCE_TABLES: dict[str, dict[str, Any]] = {
    "champions": {
        "sql": 'SELECT id, "key", name, title FROM champions',
        "columns": ("id", "slug", "name", "title"),
        "key": ("id",),
        "group": None,
        "sums": (),
    },
    "champion_roles": {
        "sql": "SELECT champion, lane, share FROM champion_lanes",
        "columns": ("champion_id", "role", "share"),
        "key": ("champion_id", "role"),
        "group": "role",
        "sums": ("share",),
    },
    "matchups": {
        "sql": "SELECT champion, enemy, lane, winrate, delta1, delta2, pickrate, games FROM matchups",
        "columns": ("champion_id", "enemy_id", "role", *MATCHUP_COLUMNS),
        "key": ("champion_id", "enemy_id", "role"),
        "group": "role",
        "sums": MATCHUP_COLUMNS,
    },
    "synergies": {
        "sql": "SELECT champion, ally, lane, winrate, delta1, delta2, pickrate, games FROM synergies",
        "columns": ("champion_id", "ally_id", "role", *MATCHUP_COLUMNS),
        "key": ("champion_id", "ally_id", "role"),
        "group": "role",
        "sums": MATCHUP_COLUMNS,
    },
    "champion_scores": {
        "sql": "SELECT id, lane, " + ", ".join(SCORE_COLUMNS) + " FROM champion_scores",
        "columns": ("champion_id", "scope", *SCORE_COLUMNS),
        "key": ("champion_id", "scope"),
        "group": "scope",
        "sums": SCORE_COLUMNS,
    },
}


def _champion_names_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `champion_names` : noms de la base et cas limites, passés dans les 3 fonctions."""
    rows = conn.execute("SELECT name FROM champions").fetchall()
    names = sorted({row[0] for row in rows} | set(EXTRA_CHAMPION_NAMES))
    for name in names:
        for_url = normalize_champion_name_for_url(name)
        output = {
            "for_url": for_url,
            "from_url": denormalize_champion_name_from_url(for_url),
            "for_onetricks": normalize_champion_name_for_onetricks(name),
        }
        yield name, output


def _reference_rows(conn: sqlite3.Connection, table: str) -> list[dict[str, Any]]:
    """Lignes de `table` dans le schéma de la nouvelle base, triées par la clé Rust."""
    spec = REFERENCE_TABLES[table]
    rows: list[dict[str, Any]] = []
    for raw in conn.execute(spec["sql"]):
        row: dict[str, Any] = {}
        for column, value in zip(spec["columns"], raw, strict=True):
            if value is not None and column in REAL_COLUMNS:
                value = float(value)
            row[column] = value
        rows.append(row)
    rows.sort(key=lambda r: tuple(r[k] for k in spec["key"]))
    return rows


def _sum(values: list[Any]) -> Any:
    """Somme des valeurs non NULL ; `None` si aucune (comme SQL `SUM`)."""
    present = [v for v in values if v is not None]
    return sum(present) if present else None


def _sums(rows: list[dict[str, Any]], spec: dict[str, Any]) -> dict[str, Any]:
    """Compte total, et par groupe : compte et somme de chaque mesure."""
    output: dict[str, Any] = {"count": len(rows)}
    group = spec["group"]
    if group is None:
        return output
    groups: dict[str, Any] = {}
    for value in sorted({row[group] for row in rows}):
        members = [row for row in rows if row[group] == value]
        entry: dict[str, Any] = {"count": len(members)}
        for measure in spec["sums"]:
            entry[measure] = _sum([row[measure] for row in members])
        groups[value] = entry
    output["groups"] = groups
    return output


def _rows_part(rows: list[dict[str, Any]]) -> dict[str, Any]:
    """Compte, 10 premières et 10 dernières lignes (ordre de tri de la clé)."""
    return {"count": len(rows), "first": rows[:10], "last": rows[-10:]}


def _reference_tables_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `reference_tables` : `sums` (tolérance 1e-6) puis `rows` pour chaque table."""
    for table, spec in REFERENCE_TABLES.items():
        rows = _reference_rows(conn, table)
        yield {"table": table, "part": "sums"}, _sums(rows, spec), SUM_TOLERANCE
        yield {"table": table, "part": "rows"}, _rows_part(rows)


def _predictions_split_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `predictions_split` : découpage des CSV d'une prédiction, comme le Python."""
    query = "SELECT ally_champions, ally_lanes, enemy_champions FROM predictions ORDER BY rowid"
    for ally_csv, lanes_csv, enemy_csv in conn.execute(query):
        case_input = {"ally": ally_csv, "enemy": enemy_csv, "lanes": lanes_csv}
        output = {
            "ally": [int(c) for c in ally_csv.split(",") if c],
            "enemy": [int(c) for c in enemy_csv.split(",") if c],
            "roles": None if lanes_csv is None else lanes_csv.split(","),
        }
        yield case_input, output


LANES = scraping_config.LANES  # top -> support : ordre des sorties et des entrées
ONE_PER_OPPONENT_COUPLES = 20
# Cas limites écrits à la main : égalité de parties, doublon direct et indirect, direct seul,
# indirect seul, deux listes vides.
ONE_PER_OPPONENT_EDGE_CASES: list[tuple[list[list[Any]], list[list[Any]]]] = [
    ([], [[1, 50.0, 0.1, 0.2, 1.0, 100], [1, 51.0, 0.3, 0.4, 2.0, 100]]),
    ([[2, 60.0, 1.0, 1.0, 3.0, 7]], [[3, 40.0, 0.0, 0.0, 4.0, 90], [2, 45.0, 0.0, 0.0, 5.0, 30]]),
    ([[5, 55.0, 0.5, 0.5, 6.0, 12]], []),
    (
        [],
        [
            [6, 49.0, -1.0, -1.0, 2.5, 10],
            [6, 48.0, -2.0, -2.0, 2.0, 20],
            [7, 52.0, 1.0, 1.0, 3.0, 5],
        ],
    ),
    ([], []),
]
# Distributions dégénérées : sous le seuil, égalité au sommet, un seul poste, vide.
SELECT_LANES_DEGENERATE: list[list[list[Any]]] = [
    [["top", 1.0], ["jungle", 2.0], ["middle", 3.0], ["bottom", 2.5], ["support", 0.5]],
    [["top", 40.0], ["jungle", 10.0], ["middle", 40.0], ["bottom", 5.0], ["support", 5.0]],
    [["support", 100.0]],
    [],
]
MATCHUPS_COUNT_SQL = (
    "SELECT c.id, COUNT(m.champion) FROM champions c "
    "LEFT JOIN matchups m ON m.champion = c.id GROUP BY c.id"
)
SYNERGIES_COUNT_SQL = (
    "SELECT c.id, COUNT(s.champion) FROM champions c "
    "LEFT JOIN synergies s ON s.champion = c.id GROUP BY c.id"
)


def _lanes_by_champion(conn: sqlite3.Connection) -> dict[int, dict[str, float]]:
    """Parts par poste de chaque champion, d'après `champion_lanes`."""
    lanes_of: dict[int, dict[str, float]] = {}
    for champion, lane, share in conn.execute("SELECT champion, lane, share FROM champion_lanes"):
        lanes_of.setdefault(champion, {})[lane] = share
    return lanes_of


def _one_per_opponent_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `one_per_opponent` : direct et indirect construits comme `matchups_for`."""
    lanes_of = _lanes_by_champion(conn)
    couples = conn.execute(
        "SELECT DISTINCT champion, lane FROM matchups ORDER BY champion, lane LIMIT ?",
        (ONE_PER_OPPONENT_COUPLES,),
    ).fetchall()
    for champion, lane in couples:
        rows = conn.execute(
            "SELECT enemy, winrate, delta1, delta2, pickrate, games FROM matchups "
            "WHERE champion = ? AND lane = ? ORDER BY enemy",
            (champion, lane),
        ).fetchall()
        # Direct : l'adversaire joue ce poste au-dessus du seuil de poste (`champion_lanes` a les
        # 5 postes de chaque champion : sans seuil, tout serait direct et la règle du plus joué
        # ne serait jamais exercée). Indirect : une copie par autre poste de l'adversaire,
        # parties pondérées par sa part, postes top -> support.
        threshold = scraping_config.LANE_PICKRATE_THRESHOLD
        direct = [list(row) for row in rows if lanes_of.get(row[0], {}).get(lane, 0) > threshold]
        indirect = []
        for other in LANES:
            if other == lane:
                continue
            for enemy, winrate, delta1, delta2, pickrate, games in rows:
                share = lanes_of.get(enemy, {}).get(other)
                if share is not None:
                    games_share = round(games * share / 100)
                    indirect.append([enemy, winrate, delta1, delta2, pickrate, games_share])
        yield {"direct": direct, "indirect": indirect}, _one_per_opponent(direct, indirect)
    for direct, indirect in ONE_PER_OPPONENT_EDGE_CASES:
        yield {"direct": direct, "indirect": indirect}, _one_per_opponent(direct, indirect)


def _lane_pairs(lanes: dict[str, float]) -> list[list[Any]]:
    """Paires `[poste, part]` dans l'ordre top -> support."""
    return [[lane, lanes[lane]] for lane in LANES if lane in lanes]


def _select_lanes_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `select_lanes` : un cas par champion, puis les distributions dégénérées."""
    lanes_of = _lanes_by_champion(conn)
    for champion in sorted(lanes_of):
        pairs = _lane_pairs(lanes_of[champion])
        yield {"pairs": pairs}, select_lanes(dict(pairs))
    for pairs in SELECT_LANES_DEGENERATE:
        yield {"pairs": pairs}, select_lanes(dict(pairs))


def _completeness_case(conn: sqlite3.Connection) -> tuple[dict[str, Any], dict[str, Any]]:
    """Entrée (comptes par champion) et sortie de `check_completeness` sur `conn`."""
    champions = [row[0] for row in conn.execute("SELECT id FROM champions ORDER BY id")]
    id_by_name = {name: cid for name, cid in conn.execute("SELECT name, id FROM champions")}
    matchups = dict(conn.execute(MATCHUPS_COUNT_SQL).fetchall())
    synergies = dict(conn.execute(SYNERGIES_COUNT_SQL).fetchall())
    report = check_completeness(SimpleNamespace(connection=conn))
    incomplete_names = set(report.incomplete_matchup_champions) | set(
        report.incomplete_synergy_champions
    )
    case_input = {"champions": champions, "matchups": matchups, "synergies": synergies}
    output = {
        "passed": report.passed,
        "blocking": len(report.blocking_failures),
        "warnings": len(report.warnings),
        "incomplete": sorted(id_by_name[name] for name in incomplete_names),
    }
    return case_input, output


def _mutated_copy(
    conn: sqlite3.Connection, statements: list[tuple[str, tuple[Any, ...]]]
) -> sqlite3.Connection:
    """Copie en mémoire de `conn`, à laquelle on applique `statements` (suppressions)."""
    dst = sqlite3.connect(":memory:")
    conn.backup(dst)
    for sql, params in statements:
        dst.execute(sql, params)
    return dst


def _completeness_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `completeness` : parity.db, puis trois copies dégradées."""
    yield _completeness_case(conn)
    ids = [row[0] for row in conn.execute("SELECT id FROM champions ORDER BY id")]
    scenarios = [
        # un champion sans matchups
        [("DELETE FROM matchups WHERE champion = ?", (ids[0],))],
        # 10 % des champions sans matchups (ids les plus petits)
        [("DELETE FROM matchups WHERE champion = ?", (cid,)) for cid in ids[: len(ids) // 10]],
        # matchups ramenés sous le total minimal (on garde les premiers rowid)
        [
            (
                "DELETE FROM matchups WHERE rowid NOT IN "
                "(SELECT rowid FROM matchups ORDER BY rowid LIMIT ?)",
                (data_quality_config.MIN_TOTAL_MATCHUPS - 1,),
            )
        ],
    ]
    for statements in scenarios:
        copy = _mutated_copy(conn, statements)
        try:
            yield _completeness_case(copy)
        finally:
            copy.close()


MT_SEEDS = (0, 42)
MT_RANDRANGE_NS = (1, 7, 173, 2**31, 2**40)
MT_SAMPLES = ((30, 10), (1000, 500), (40, 40), (100_000, 10))


def _mt_random_probe(_conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `mt_random` : suites de `random.Random(seed)` (un générateur neuf par cas)."""
    for seed in MT_SEEDS:
        rng = random.Random(seed)
        yield {"seed": seed, "method": "random"}, [rng.random() for _ in range(1000)]
        for n in MT_RANDRANGE_NS:
            rng = random.Random(seed)
            yield {"seed": seed, "method": "randrange", "n": n}, [
                rng.randrange(n) for _ in range(200)
            ]
        rng = random.Random(seed)
        population = list(range(173))
        yield {"seed": seed, "method": "choice", "n": 173}, [
            rng.choice(population) for _ in range(50)
        ]
        for n, k in MT_SAMPLES:
            rng = random.Random(seed)
            yield {"seed": seed, "method": "sample", "n": n, "k": k}, rng.sample(range(n), k)


SHRINK_LANES = (None, *LANES)
SHRINK_META_CASES: list[dict[str, str]] = [
    {"shrink_k_matchup": "1552.0", "shrink_k_synergy": "5854.9"},
    {"shrink_k_matchup": "1552.0"},
    {"shrink_k_matchup": "0", "shrink_k_synergy": "abc"},
    {},
]
SCORING_CASES = 200
TEAM_WINRATE_CASES = 20
CALIBRATION_CI = (
    analysis_config.CALIBRATION_CI_CONFIDENCE,
    analysis_config.CALIBRATION_CI_RESAMPLES,
)
CALIBRATION_SEED = 0


def _memory_database(conn: sqlite3.Connection) -> Database:
    """`Database` des src/ sur une copie en mémoire de `conn` (parity.db, jamais écrit)."""
    copy = sqlite3.connect(":memory:")
    conn.backup(copy)
    db = Database(":memory:")
    db.connection = copy
    db._init_repositories()
    return db


def _shrink_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `shrink` : K et variance du signal par table, winrates rétrécis, K stockés."""
    db = _memory_database(conn)
    for table in ("matchups", "synergies"):
        samples = shrink.fetch_samples(db, table)
        yield (
            {"part": "signal", "table": table},
            {
                "k": shrink.estimate_shrink_k(samples),
                "signal_variance": shrink.estimate_signal_variance(samples),
            },
        )
    for part, function in (
        ("shrunk_lane_winrates", shrink.shrunk_lane_winrates),
        ("lane_strength", shrink.lane_strength),
    ):
        for lane in SHRINK_LANES:
            values = function(db, lane)
            yield {"part": part, "lane": lane}, {name: value for name, value in values.items()}
    for meta in SHRINK_META_CASES:
        db.connection.execute("DELETE FROM db_meta WHERE key LIKE 'shrink_k_%'")
        for key, value in meta.items():
            # Table legacy sans clé unique : INSERT direct, pas `set_meta` (ON CONFLICT).
            db.connection.execute(
                "INSERT INTO db_meta (key, value, updated_at) VALUES (?, ?, '')", (key, value)
            )
        yield (
            {"part": "stored", "db_meta": meta},
            {
                "matchups": shrink.read_shrink_k(db, "matchups"),
                "synergies": shrink.read_shrink_k(db, "synergies"),
                "measured": shrink.shrink_is_measured(db),
            },
        )


def _champion_scores_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `champion_scores` : les lignes que `calculate_all` écrirait, par champion."""
    db = _memory_database(conn)
    captured: list[dict[str, Any]] = []
    db.save_champion_scores = lambda **kwargs: captured.append(kwargs)  # capture, pas d'écriture
    calculator = champion_scores.GlobalScoreCalculator(db, scoring.ChampionScorer(db))
    calculator.calculate_all()
    for champion_id, name in sorted(db.get_all_champion_names().items()):
        rows = {}
        for row in captured:
            if row["champion_id"] == champion_id:
                rows[row["lane"]] = {column: row[column] for column in SCORE_COLUMNS}
        yield {"champion": name}, rows


def _scoring_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `scoring` : scores d'un champion contre une équipe partielle, et winrates d'équipe."""
    db = _memory_database(conn)
    scorer = scoring.ChampionScorer(db)
    names = db.get_all_champion_names()
    all_names = sorted(names.values())
    predictions = [
        row
        for row in conn.execute(
            "SELECT ally_champions, ally_lanes, enemy_champions FROM predictions ORDER BY rowid"
        )
        if row[0] and row[2]
    ]
    rng = random.Random(0)
    for index in range(SCORING_CASES):
        ally_csv, lanes_csv, enemy_csv = predictions[rng.randrange(len(predictions))]
        allies = [names[int(c)] for c in ally_csv.split(",") if c]
        enemies = [names[int(c)] for c in enemy_csv.split(",") if c]
        roles = lanes_csv.split(",") if lanes_csv else []
        champion_index = rng.randrange(len(allies))
        champion = allies[champion_index]
        rest = [ally for i, ally in enumerate(allies) if i != champion_index]
        if len(roles) == len(allies):
            player_lane = roles[champion_index]
        else:
            player_lane = rng.choice(LANES)
        team = enemies[: rng.randrange(6)]
        banned = rng.sample(all_names, rng.randrange(4))
        enemy_lanes = {enemy: rng.choice(LANES) for enemy in team} if rng.random() < 0.5 else None
        lane = rng.choice((None, *LANES))
        scorer._lane_restante_enabled = index % 2 == 0  # garde-fou ouvert un cas sur deux
        matchups = db.get_champion_matchups_by_name(champion, lane=lane)
        score = scorer.score_against_team(
            matchups,
            team,
            champion_name=champion,
            banned_champions=banned,
            lane=lane,
            enemy_lanes=enemy_lanes,
            player_lane=player_lane,
        )
        case_input = {
            "kind": "score",
            "champion": champion,
            "team": team,
            "banned": banned,
            "lane": lane,
            "enemy_lanes": enemy_lanes,
            "player_lane": player_lane,
            "allies": rest,
            "gate": scorer._lane_restante_enabled,
        }
        yield case_input, {
            "avg_delta2": scorer.avg_delta2(matchups),
            "avg_winrate": scorer.avg_winrate(matchups),
            "score_against_team": score,
            "synergy_bonus": scorer.calculate_synergy_bonus(champion, rest, lane=lane),
            "final_score": scorer.calculate_final_score_with_synergies(score, champion, rest),
        }
    winrate_rng = random.Random(1)
    for index in range(TEAM_WINRATE_CASES):
        winrates = [round(winrate_rng.uniform(40, 60), 3) for _ in range(index % 6)]
        yield (
            {"kind": "team_winrate", "winrates": winrates},
            {
                "team_winrate": scorer.calculate_team_winrate(winrates)["team_winrate"],
                "estimate": scoring.estimate_win_probability(winrates),
            },
        )


def _calibration_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `calibration` : buckets, Brier, Platt, intervalle bootstrap et AUC par jeu."""
    db = _memory_database(conn)
    sets = (
        ("toutes", None),
        ("spec43-v1", "spec43-v1"),
        ("spec13-v1", "spec13-v1"),
    )
    for name, model_version in sets:
        # `fetch_labeled_predictions` lit la colonne `puuid` (SPEC-57), absente de parity.db :
        # même filtre (issue connue, version de modèle), lu directement, ordre de rowid.
        rows = [
            list(row)
            for row in db.connection.execute(
                "SELECT predicted_probability, outcome FROM predictions "
                "WHERE outcome IS NOT NULL AND (? IS NULL OR model_version = ?) ORDER BY rowid",
                (model_version, model_version),
            )
        ]
        yield {
            "set": name,
            "rows": rows,
            "ci": list(CALIBRATION_CI),
            "seed": CALIBRATION_SEED,
        }, _calibration_output(rows)
    degenerate = [[0.6, 1], [0.7, 1]]
    yield {
        "set": "sans perdant",
        "rows": degenerate,
        "ci": list(CALIBRATION_CI),
        "seed": CALIBRATION_SEED,
    }, _calibration_output(degenerate)


def _calibration_output(rows: list[list[Any]]) -> dict[str, Any]:
    """Sortie de la sonde `calibration` pour un jeu de lignes `[probabilité, issue]`."""
    pairs = [(p, o) for p, o in rows]
    confidence, resamples = CALIBRATION_CI
    return {
        "buckets": calibration.calibration_buckets(pairs),
        "brier": calibration.brier_score(pairs),
        "suggest_scale": calibration.suggest_scale(pairs),
        "auc": calibration.auc(pairs),
        "scale_interval": list(
            calibration.scale_interval(pairs, confidence, resamples, CALIBRATION_SEED)
        ),
    }


EVAL_DRAFTS = 200
EXPOSURE_STATES = 50
MASTERY_SEED = 64
MASTERY_BOOTSTRAP = 200
MASTERY_CHAMPIONS = [
    "Aatrox",
    "Ahri",
    "Annie",
    "Ashe",
    "Brand",
    "Camille",
    "Darius",
    "Ezreal",
    "Garen",
    "Jinx",
    "Lux",
    "Yasuo",
]
MASTERY_OPPONENTS = MASTERY_CHAMPIONS[:6]
MASTERY_PLAYERS = ("p1", "p2", "p3")
MASTERY_GAMES_PER_PLAYER = 100
CUSTOM_STRATEGIES: list[dict[str, Any]] = [
    {
        "name": "Mine",
        "force": 0.5,
        "duel": 2.0,
        "other": 1.5,
        "synergy": 1.0,
        "mastery": 0.0,
        "search": True,
    },
    {"name": "Tout", "force": 1, "duel": 1, "other": 1, "synergy": 1, "mastery": 1},
]
# Dicts de validation : les cinq premiers sont valides, les autres échouent chacun pour une raison.
STRATEGY_VALIDATION: list[dict[str, Any]] = [
    {"name": "Ok", "force": 1, "duel": 2, "other": 0.5, "synergy": 0, "mastery": 3},
    {"name": "  Espaces  ", "force": 1, "duel": 1, "other": 1, "synergy": 1, "mastery": 1},
    {
        "name": "Cherche",
        "force": 1,
        "duel": 1,
        "other": 1,
        "synergy": 1,
        "mastery": 1,
        "search": True,
    },
    {"name": "Oui", "force": 1, "duel": 1, "other": 1, "synergy": 1, "mastery": 1, "search": "yes"},
    {"name": "Un seul", "force": 0, "duel": 0, "other": 0, "synergy": 0.25, "mastery": 0},
    {"name": 123, "force": 1, "duel": 1, "other": 1, "synergy": 1, "mastery": 1},
    {"name": "   ", "force": 1, "duel": 1, "other": 1, "synergy": 1, "mastery": 1},
    {
        "name": "Un nom beaucoup trop long",
        "force": 1,
        "duel": 1,
        "other": 1,
        "synergy": 1,
        "mastery": 1,
    },
    {"name": "arbre", "force": 1, "duel": 1, "other": 1, "synergy": 1, "mastery": 1},
    {"name": "Manque", "force": 1, "duel": 1, "other": 1, "synergy": 1},
    {"name": "Nul", "force": 1, "duel": 1, "other": None, "synergy": 1, "mastery": 1},
    {"name": "Booleen", "force": True, "duel": 1, "other": 1, "synergy": 1, "mastery": 1},
    {"name": "Texte", "force": "1", "duel": 1, "other": 1, "synergy": 1, "mastery": 1},
    {"name": "Trop", "force": 1, "duel": 3.5, "other": 1, "synergy": 1, "mastery": 1},
    {"name": "Zeros", "force": 0, "duel": 0, "other": 0, "synergy": 0, "mastery": 0},
]


def _eval_drafts(conn: sqlite3.Connection, names: dict[int, str]) -> list[dict[str, Any]]:
    """Drafts partiels tirés des prédictions : `{allies, enemies}` en `[nom, poste ou None]`.

    Les alliés gardent les postes de la prédiction (inconnus si absents), les ennemis reçoivent des
    postes distincts tirés au sort sept fois sur dix ; un poste sur sept est masqué.
    """
    predictions = [
        row
        for row in conn.execute(
            "SELECT ally_champions, ally_lanes, enemy_champions FROM predictions ORDER BY rowid"
        )
        if row[0] and row[2]
    ]
    rng = random.Random(0)
    drafts = []
    for _ in range(EVAL_DRAFTS):
        ally_csv, lanes_csv, enemy_csv = predictions[rng.randrange(len(predictions))]
        allies = [names[int(c)] for c in ally_csv.split(",") if c]
        enemies = [names[int(c)] for c in enemy_csv.split(",") if c]
        roles = lanes_csv.split(",") if lanes_csv else []
        ally_lanes = roles if len(roles) == len(allies) else [None] * len(allies)
        enemy_lanes = (
            rng.sample(LANES, len(enemies))
            if rng.random() < 0.7 and len(enemies) <= len(LANES)
            else [None] * len(enemies)
        )
        n_allies = rng.randrange(1, len(allies) + 1)
        n_enemies = rng.randrange(len(enemies) + 1)

        def placed(name: str, lane: str | None) -> list[Any]:
            return [name, None if rng.random() < 1 / 7 else lane]

        drafts.append(
            {
                "allies": [placed(n, lane) for n, lane in zip(allies, ally_lanes)][:n_allies],
                "enemies": [placed(n, lane) for n, lane in zip(enemies, enemy_lanes)][:n_enemies],
            }
        )
    return drafts


def _evaluator(db: Database) -> tuple[game_eval.GameEvaluator, dict[str, float]]:
    """`GameEvaluator` de `db` et ses K de shrink (`db_meta`), passés dans l'entrée des cas."""
    evaluator = game_eval.GameEvaluator(db)
    return evaluator, {
        "k_matchup": shrink.read_shrink_k(db, "matchups"),
        "k_synergy": shrink.read_shrink_k(db, "synergies"),
    }


def _game_eval_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `game_eval` : termes, contributions et probabilité de chaque draft, puis des premiers
    drafts sous une calibration appliquée (évaluateur neuf : ses caches portent les K)."""
    db = _memory_database(conn)
    evaluator, ks = _evaluator(db)
    drafts = _eval_drafts(conn, db.get_all_champion_names())
    for draft in drafts:
        yield {**ks, **draft}, _game_eval_output(evaluator, draft)
    ks_calibrated = {k: v for k, v in GAME_EVAL_CALIBRATION.items() if k.startswith("K_")}
    with mock.patch.multiple(analysis_config, **ks_calibrated):
        calibrated, _ = _evaluator(db)
        for draft in drafts[:GAME_EVAL_CALIBRATED]:
            output = _game_eval_output(calibrated, draft)
            yield {**ks, **draft, "calibration": GAME_EVAL_CALIBRATION}, output


def _game_eval_output(evaluator: game_eval.GameEvaluator, draft: dict[str, Any]) -> dict[str, Any]:
    """Termes, contributions et probabilité d'un draft de la sonde `game_eval`."""
    allies = [tuple(p) for p in draft["allies"]]
    enemies = [tuple(p) for p in draft["enemies"]]
    logit = evaluator.team_logit(allies, enemies)
    output = {
        "team_logit": logit,
        "win_probability": evaluator.win_probability(allies, enemies),
        "contributions": {
            "allies": [
                evaluator.contribution(c, allies[:i], enemies) for i, c in enumerate(allies)
            ],
            "enemies": [evaluator.contribution(c, enemies[:i], ()) for i, c in enumerate(enemies)],
        },
        "duels": [
            [
                evaluator.duel_points(a, e),
                evaluator.matchup_logit(a, e),
                evaluator.has_matchup_data(a, e),
            ]
            for a in allies
            for e in enemies
        ],
        "synergies": [
            [
                evaluator.synergy_points(team[i], team[j]),
                evaluator.synergy_logit(team[i], team[j]),
            ]
            for team in (allies, enemies)
            for i in range(len(team))
            for j in range(i + 1, len(team))
        ],
        "champions": [
            [
                evaluator.strength_points(c),
                evaluator.intrinsic_logit(c),
                evaluator.draw_points(c),
            ]
            for c in (*allies, *enemies)
        ],
    }
    return output


def _mastery_data() -> list[dict[str, Any]]:
    """Parties synthétiques : `{player, champion, opponent, delta, y, x}`, graine `MASTERY_SEED`."""
    rng = random.Random(MASTERY_SEED)
    effects = {name: rng.gauss(0, 2) for name in MASTERY_CHAMPIONS}
    rows = []
    for player in MASTERY_PLAYERS:
        level = rng.gauss(0, 1)
        for _ in range(MASTERY_GAMES_PER_PLAYER):
            champion = MASTERY_CHAMPIONS[min(int(rng.random() ** 2 * len(MASTERY_CHAMPIONS)), 11)]
            x1, x2 = round(rng.gauss(0, 1), 4), round(rng.gauss(0, 1), 4)
            p = 1 / (1 + math.exp(-(0.3 * x1 - 0.2 * x2 + 0.1 * level)))
            rows.append(
                {
                    "player": player,
                    "champion": champion,
                    "opponent": None if rng.random() < 0.1 else rng.choice(MASTERY_OPPONENTS),
                    "delta": round(level + effects[champion] + rng.gauss(0, 6), 3),
                    "y": 1 if rng.random() < p else 0,
                    "x": [1.0, x1, x2],
                }
            )
    return rows


def _groups(rows: list[dict[str, Any]], key: str) -> dict[str, list[float]]:
    """Valeurs `delta` groupées par `key`, dans l'ordre d'apparition."""
    groups: dict[str, list[float]] = {}
    for row in rows:
        if row[key] is not None:
            groups.setdefault(row[key], []).append(row["delta"])
    return groups


def _mastery_probe(_conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `mastery` : une partie du module par cas (fonctions pures, parties synthétiques)."""
    rows = _mastery_data()
    k = analysis_config.MASTERY_K
    by_player = {p: [r for r in rows if r["player"] == p] for p in MASTERY_PLAYERS}
    games = [[r["champion"], r["delta"]] for r in rows]
    own = [[r["champion"], r["delta"]] for r in by_player["p1"]]

    # shrink_k : un groupe par champion (liste de listes), par joueur et regroupé.
    player_groups = [list(_groups(by_player[p], "champion").values()) for p in MASTERY_PLAYERS]
    degenerate = [
        [[1.0, 2.0, 4.0]],
        [],
        [[], [1.0, 2.0]],
        [[1.0], [2.0], [3.0]],
        [[5.0, 5.0], [5.0, 5.0]],
    ]
    for label, players in (("synthetique", player_groups), ("limites", degenerate)):
        dicts = [{str(i): v for i, v in enumerate(groups)} for groups in players]
        yield {"part": "shrink_k", "set": label, "players": players}, {
            "per_player": [mastery.shrink_k(d) for d in dicts],
            "pooled": mastery.pooled_shrink_k(dicts),
        }

    norms = {"Aatrox": 1.5, "Ahri": -2.0, "Jinx": 0.25}
    for label, selection, norm in (
        ("tous", games, None),
        ("normes", games, norms),
        ("un joueur", own, None),
        ("vide", [], None),
    ):
        table = mastery.masteries([tuple(g) for g in selection], k, norm)
        yield {"part": "masteries", "set": label, "games": selection, "k": k, "norms": norm}, {
            name: {
                "champion": m.champion,
                "games": m.games,
                "raw_points": m.raw_points,
                "points": m.points,
            }
            for name, m in table.items()
        }
    term = mastery.MasteryTerm(mastery.masteries([tuple(g) for g in games], k))
    probes = [*MASTERY_CHAMPIONS, "aatrox", "YASUO", "Inconnu"]
    yield {"part": "term", "games": games, "names": probes}, {
        name: {"logit": term.logit(name), "points": term.points(name), "games": term.games(name)}
        for name in probes
    }

    terms = [-3.0, -0.5, 0.0, 0.01, 2.5]
    probabilities = [0.2, 0.5, 0.73]
    yield {"part": "win_points", "terms": terms, "probabilities": probabilities}, {
        "win_points": [mastery.to_win_points(t) for t in terms],
        "with_term": [[mastery.with_term(p, t) for t in terms] for p in probabilities],
    }

    # Régression logistique et bootstrap par joueur.
    players = [r["player"] for r in rows]
    xs = [r["x"] for r in rows]
    ys = [r["y"] for r in rows]
    coef = mastery.fit_logistic(xs, ys)
    seed = analysis_config.MASTERY_STUDY_SEED
    boot = mastery.player_bootstrap(players, xs, ys, coef, MASTERY_BOOTSTRAP, seed)
    deltas = [r["delta"] for r in rows]
    means = mastery.player_mean_bootstrap(players, deltas, MASTERY_BOOTSTRAP, seed)
    yield {
        "part": "logistic",
        "players": players,
        "xs": xs,
        "ys": ys,
        "values": deltas,
        "resamples": MASTERY_BOOTSTRAP,
        "seed": seed,
    }, {
        "coef": coef,
        "predictions": [mastery.predict_logistic(coef, x) for x in xs[:5]],
        "bootstrap": boot,
        "cis": [list(mastery.ci95([b[i] for b in boot])) for i in range(len(coef))],
        "means": means,
        "mean_ci": list(mastery.ci95(means)),
    }
    for size in (1, 2, 40, 200):
        samples = [round(math.sin(i * 1.7) * 3, 6) for i in range(size)]
        yield {"part": "ci95", "samples": samples}, list(mastery.ci95(samples))
    decisions = [
        ([[0.1, 0.4], [-0.5, -0.1]], [0.01, 0.3]),
        ([[-0.1, 0.4]], [0.01, 0.3]),
        ([[0.1, 0.4]], [-0.01, 0.3]),
        ([], [0.0, 0.3]),
        ([], [0.0001, 0.3]),
    ]
    for coef_cis, gain in decisions:
        yield {"part": "decide", "coef_cis": coef_cis, "gain_ci": gain}, mastery.decide(
            [tuple(c) for c in coef_cis], tuple(gain)
        )

    for label, norm in (("sans normes", None), ("normes", norms)):
        yield {"part": "leave_one_out", "set": label, "games": own, "k": k, "norms": norm}, (
            mastery.leave_one_out_points([tuple(g) for g in own], k, norm)
        )

    # Maîtrise par matchup : une case (joueur, champion) = adversaire -> valeurs.
    cells = []
    for player in MASTERY_PLAYERS:
        for champion in MASTERY_CHAMPIONS:
            cell = _groups([r for r in by_player[player] if r["champion"] == champion], "opponent")
            if cell:
                cells.append(list(cell.values()))
    k2 = mastery.matchup_shrink_k([{str(i): v for i, v in enumerate(c)} for c in cells])
    matchup_games = [(r["champion"], r["opponent"], r["delta"]) for r in by_player["p2"]]
    deviations = mastery.matchup_deviations(matchup_games, k2)
    yield {
        "part": "matchup",
        "cells": cells,
        "games": [list(g) for g in matchup_games],
        "k2": k2,
    }, {
        "k2": k2,
        "leave_one_out": mastery.leave_one_out_matchup_deviation(matchup_games, k2),
        "deviations": [
            [champion, opponent, games_n, gap]
            for (champion, opponent), (games_n, gap) in sorted(deviations.items())
        ],
    }


def _strategy_dict(strategy: strategy_module.Strategy) -> dict[str, Any]:
    """Forme persistée d'une stratégie, avec son indicateur `calibrated`."""
    return {**strategy_module.strategy_to_dict(strategy), "calibrated": strategy.is_calibrated}


def _strategy_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `strategy` : classement pondéré des drafts, validation, lecture et recherche."""
    db = _memory_database(conn)
    evaluator, ks = _evaluator(db)
    custom = [strategy_module.strategy_from_dict(raw) for raw in CUSTOM_STRATEGIES]
    strategies = strategy_module.all_strategies(custom)
    for draft in _eval_drafts(conn, db.get_all_champion_names()):
        allies = [tuple(p) for p in draft["allies"]]
        enemies = [tuple(p) for p in draft["enemies"]]
        output = {}
        for strategy in strategies:
            weighted = strategy_module.WeightedEvaluator(evaluator, strategy)
            logit = weighted.team_logit(allies, enemies)
            output[strategy.name] = {
                "calibrated": strategy.is_calibrated,
                "team_logit": logit,
                "probability": weighted.probability(logit),
                "contributions": {
                    "allies": [
                        weighted.contribution(c, allies[:i], enemies) for i, c in enumerate(allies)
                    ],
                    "enemies": [
                        weighted.contribution(c, enemies[:i], ()) for i, c in enumerate(enemies)
                    ],
                },
                "parts": {
                    "allies": [
                        weighted.parts(c, allies[:i], enemies) for i, c in enumerate(allies)
                    ],
                    "enemies": [weighted.parts(c, enemies[:i], ()) for i, c in enumerate(enemies)],
                },
                "draw_correction": {
                    "allies": [weighted.draw_correction(c, enemies) for c in allies],
                    "enemies": [weighted.draw_correction(c, allies) for c in enemies],
                },
            }
        yield {"part": "draft", **ks, **draft, "custom": CUSTOM_STRATEGIES}, output
    for raw in STRATEGY_VALIDATION:
        try:
            result: dict[str, Any] = {"ok": _strategy_dict(strategy_module.strategy_from_dict(raw))}
        except ValueError as error:
            result = {"error": str(error)}
        yield {"part": "validate", "raw": raw}, result
    entries = [
        *CUSTOM_STRATEGIES,
        {"name": "MINE", "force": 1, "duel": 1, "other": 1, "synergy": 1, "mastery": 1},
        "pas un dict",
        {"name": "Simple", "force": 1, "duel": 1, "other": 1, "synergy": 1, "mastery": 1},
        {"name": "Invalide"},
        STRATEGY_VALIDATION[0],
    ]
    for raw in (entries, "pas une liste", None, []):
        yield {"part": "parse", "raw": raw}, [
            _strategy_dict(s) for s in strategy_module.parse_strategies(raw)
        ]
    for name in ("complet", "COUNTER", "Arbre", None, "inconnu", "mine", "TOUT", 3):
        found = strategy_module.find_strategy(name, custom)
        yield {"part": "find", "name": name, "custom": CUSTOM_STRATEGIES}, {
            **_strategy_dict(found),
            "system": found.system,
            "tree": found.tree,
        }
    yield {"part": "all", "custom": CUSTOM_STRATEGIES}, [
        s.name for s in strategy_module.all_strategies(custom)
    ]


def _choices_json(choices: Iterable[Any]) -> list[list[Any]]:
    """Choix d'un arbre en `[nom, valeur]`."""
    return [[c.champion, c.value] for c in choices]


def _exposure_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `exposure` : popularité, scores D de 50 états de draft, arbres des pools."""
    db = _memory_database(conn)
    evaluator, ks = _evaluator(db)
    names = db.get_all_champion_names()
    popularity = exposure.lane_popularity(db)
    yield {"part": "popularity"}, {
        lane: [[name, share] for name, share in pool] for lane, pool in popularity.items()
    }
    rng = random.Random(0)
    all_names = sorted(names.values())
    drafts = _eval_drafts(conn, names)
    for index in range(EXPOSURE_STATES):
        draft = drafts[index]
        lane = LANES[index % len(LANES)]
        pool = [name for name, _ in popularity[lane]]
        candidates = rng.sample(pool[:30], rng.randrange(4, 11))
        if index % 5 == 0:
            candidates.append(candidates[0].upper())  # doublon à la casse près
        if index % 7 == 0 and draft["allies"]:
            candidates.append(draft["allies"][0][0])  # déjà posé : écarté
        state = {
            "lane": lane,
            "candidates": candidates,
            "unavailable": rng.sample(all_names, rng.randrange(4)),
            "allies": [list(p) for p in draft["allies"]],
            "enemies": [list(p) for p in draft["enemies"]],
        }
        scores = exposure.d_scores(
            evaluator,
            lane,
            candidates,
            [tuple(p) for p in state["allies"]],
            [tuple(p) for p in state["enemies"]],
            state["unavailable"],
            popularity,
        )
        yield {"part": "d_scores", **ks, **state}, [
            {"champion": s.champion, "known": s.known, "exposure": s.exposure, "total": s.total}
            for s in scores
        ]
    canonical = {name.lower(): name for name in names.values()}
    pools = json.loads((PARITY_DB.parent / "pools.json").read_text(encoding="utf-8"))
    for pool in pools:
        pool = [canonical[name.lower()] for name in pool]
        lane = pool_value.dominant_lane(db, pool)
        if lane is None:
            continue
        tree = exposure.exposure_tree(evaluator, lane, pool, popularity)
        yield {"part": "tree", **ks, "lane": lane, "pool": pool}, {
            "lane": tree.lane,
            "blind": _choices_json(tree.blind),
            "counters": [
                [enemy, share, _choices_json(rows)] for enemy, share, rows in tree.counters
            ],
        }


def _silently(function: Callable[..., Any], *args: Any, **kwargs: Any) -> tuple[Any, list[str]]:
    """Appelle `function` en capturant ce qu'elle imprime ; rend `(résultat, lignes imprimées)`."""
    buffer = io.StringIO()
    with contextlib.redirect_stdout(buffer):
        result = function(*args, **kwargs)
    return result, buffer.getvalue().splitlines()


def _named_pools(db: Database) -> list[tuple[list[str], str | None]]:
    """Pools de `pools.json` (noms de la base) avec leur lane dominante ; sans lane : écarté."""
    canonical = {name.lower(): name for name in db.get_all_champion_names().values()}
    pools = json.loads((PARITY_DB.parent / "pools.json").read_text(encoding="utf-8"))
    named = []
    for pool in pools:
        pool = [canonical[name.lower()] for name in pool]
        lane = pool_value.dominant_lane(db, pool)
        if lane is not None:
            named.append((pool, lane))
    return named


def _pool_cases(db: Database) -> list[tuple[list[str], str | None]]:
    """Les pools et leur lane, plus le premier pool sans lane (toutes lanes agrégées)."""
    named = _named_pools(db)
    return [*named, (named[0][0], None)]


def _role_matrix(matrix: dict[str, dict[str, float]]) -> dict[str, dict[str, float]]:
    """Copie d'une matrice de postes, pour la sérialiser telle quelle."""
    return {lane: dict(row) for lane, row in matrix.items()}


def _blindability_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `blindability` : matrices des postes et tirages de `parity.db`."""
    result = blindability.compute_blindability(conn)
    yield {}, {
        "matchups": _role_matrix(result["matchups"]),
        "synergies": _role_matrix(result["synergies"]),
        "draws": {lane: dict(draws) for lane, draws in result["draws"].items()},
    }


def _pick_line(line: list[pick_order.Pick]) -> list[list[Any]]:
    """Une ligne de picks en `[rang, camp, poste]`."""
    return [[pick.slot, pick.side, pick.lane] for pick in line]


PICK_ORDER_META_VALUES: list[str | None] = [
    None,
    "",
    "pas du json",
    "null",
    "[]",
    '{"blue": "top"}',
    '[["blue", "top"]]',
    json.dumps([["blue", "top"], ["red", "jungle"]] * 4 + [["blue", "support"]]),
    json.dumps([["blue", "top"], ["red", "jungle"]] * 5),
    json.dumps([["green", "top"]] + [["red", "jungle"]] * 9),
    json.dumps([["blue", "toplane"]] + [["red", "jungle"]] * 9),
    json.dumps([["blue", "top", "mid"]] + [["red", "jungle"]] * 9),
    json.dumps(["blue"] + [["red", "jungle"]] * 9),
    json.dumps([[1, 2]] + [["red", "jungle"]] * 9),
]


def _pick_order_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `pick_order` : ligne principale, sérialisation et relecture."""
    real = blindability.compute_blindability(conn)
    rng = random.Random(5)
    random_matrices = [
        {lane: {other: round(rng.uniform(0, 3), 4) for other in LANES} for lane in LANES}
        for _ in range(4)
    ]
    cases = [
        ("parity.db", _role_matrix(real["matchups"]), _role_matrix(real["synergies"])),
        ("matchups seuls", _role_matrix(real["matchups"]), {}),
        ("matchups vides", {}, _role_matrix(real["synergies"])),
        ("égalité", {"top": {"jungle": 0.0}}, {}),
        ("une case", {"support": {"top": 1.5}}, {"top": {"support": 0.5}}),
        ("tirée 1", random_matrices[0], random_matrices[1]),
        ("tirée 2", random_matrices[2], random_matrices[3]),
    ]
    for label, matchups, synergies in cases:
        line = pick_order.pick_order(matchups, synergies)
        meta = pick_order.to_meta(line)
        yield {"part": "line", "set": label, "matchups": matchups, "synergies": synergies}, {
            "line": _pick_line(line),
            "meta": meta,
            "roundtrip": _pick_line(pick_order.from_meta(meta)),
        }
    for value in PICK_ORDER_META_VALUES:
        yield {"part": "from_meta", "value": value}, _pick_line(pick_order.from_meta(value))


POOL_GENERATE_SIZE = 3


def _pool_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `pool` : lane dominante, valeurs, blind, échanges et générateur de pool."""
    db = _memory_database(conn)
    ks = _evaluator(db)[1]
    draws = blindability.draw_shifts(conn)
    for pool, lane in _named_pools(db):
        yield {"part": "dominant", "pool": pool}, lane
    for index, (pool, lane) in enumerate(_pool_cases(db)):
        evaluator = pool_value.PoolEvaluator(db, lane)
        head = pool[:5]
        single = {name: evaluator.counter_value([name], floor=0.0) for name in pool}
        yield {"part": "evaluator", **ks, "pool": pool, "lane": lane}, {
            "enemies": evaluator.enemies,
            "popularity": evaluator.popularity,
            "strength": {name: evaluator.strength.get(name.lower(), 0.0) for name in pool},
            "values": {name: evaluator.values(name) for name in head},
            "measured": {
                name: sum(evaluator.measured(name, enemy) for enemy in evaluator.enemies)
                for name in pool
            },
            "counter_value": evaluator.counter_value(pool),
            "counter_value_floor": evaluator.counter_value(pool, floor=0.0),
            "counter_value_one": evaluator.counter_value(pool[:1]),
            "single_floor": single,
            # `sum()` d'une liste vide rend l'entier 0 : ramené à un flottant.
            "coverage": float(evaluator.coverage(pool)),
            "coverage_one": float(evaluator.coverage(pool[:1])),
        }
        scorer = pool_swipe.PoolScorer(evaluator, draws.get(lane, {}))
        enemies = evaluator.enemies
        for passed, excluded in (([], []), (enemies[:2], enemies[2:3])):
            cards = pool_swipe.swap_cards(scorer, pool, passed, excluded)
            yield {
                "part": "scorer",
                **ks,
                "pool": pool,
                "lane": lane,
                "passed": passed,
                "excluded": excluded,
            }, {
                "blind": {name: scorer.blind(name) for name in pool},
                "values": {name: scorer.values(name) for name in head[:2]},
                "counter_value": scorer.counter_value(pool),
                "pool_score": pool_swipe.pool_score(scorer, pool),
                "pool_score_three": pool_swipe.pool_score(scorer, pool[:3]),
                "pool_score_one": pool_swipe.pool_score(scorer, pool[:1]),
                "pool_score_empty": pool_swipe.pool_score(scorer, []),
                "cards": [
                    {
                        "incoming": card.incoming,
                        "outgoing": card.outgoing,
                        "gain": card.gain,
                        "counter_gain": card.counter_gain,
                        "blind_gain": card.blind_gain,
                        "below_noise": card.below_noise,
                        "wins": [list(duel) for duel in card.wins],
                        "losses": [list(duel) for duel in card.losses],
                    }
                    for card in cards
                ],
            }
        scrapes, excluded = (2, pool[:1]) if index == 0 else (1, [])
        generated = pool_generator.generate_pool([scorer] * scrapes, POOL_GENERATE_SIZE, excluded)
        yield {
            "part": "generate",
            **ks,
            "lane": lane,
            "pool": pool,
            "size": POOL_GENERATE_SIZE,
            "scrapes": scrapes,
            "excluded": excluded,
        }, (
            None
            if generated is None
            else {
                "lane": generated.lane,
                "champions": list(generated.champions),
                "score": generated.score,
                "per_scrape": list(generated.per_scrape),
                "blind": [list(item) for item in generated.blind],
                "counter_share": [list(item) for item in generated.counter_share],
                "candidates": generated.candidates,
            }
        )
    yield {
        "part": "generate",
        **ks,
        "lane": "top",
        "pool": [],
        "size": 0,
        "scrapes": 1,
        "excluded": [],
    }, (None)


def _bans_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `bans` : toutes les menaces d'un pool, avec et sans exclusions."""
    db = _memory_database(conn)
    ks = _evaluator(db)[1]
    recommender = BanRecommender(db)
    cases = [*_pool_cases(db), ([], "top")]
    for pool, lane in cases:
        enemies = pool_value.PoolEvaluator(db, lane).enemies
        for exclude in ([], enemies[:2]):
            threats = recommender._rank_threats(pool, lane, exclude)
            # Égalité exacte de menace : nom sans casse (décision 5), pas l'ordre de la base.
            threats = sorted(threats, key=lambda row: (-row[1], row[0].casefold()))
            yield {"pool": pool, "lane": lane, "exclude": exclude, **ks}, [
                list(threat) for threat in threats
            ]


def _tactics_expected(
    db: Database, trio: list[str], lane: str | None
) -> tuple[dict[str, Any], list[str], list[list[str]]]:
    """Refait le calcul de `TrioTacticsReporter.analyze` (qui n'imprime que).

    Returns:
        La sortie attendue, les lignes `STRONG AGAINST` imprimées par champion (sans les noms,
        départagés autrement sur égalité) et la ligne de couverture.
    """
    champions = []
    printed = []
    for champion in trio:
        matchups = db.get_champion_matchups_by_name(champion, lane=lane)
        valid = [(m.enemy_name, m.delta2) for m in matchups if m.games >= 200]
        valid.sort(key=lambda row: (-row[1], row[0].casefold()))
        if not valid:
            continue
        champions.append({"champion": champion, "strong": [list(row) for row in valid[:5]]})
        printed.append([f"({delta2:+.2f} delta2)" for _, delta2 in valid[:5]])
    all_champions = [name for _, name in sorted(db.get_all_champion_names().items())]
    covered, uncovered = {}, []
    for enemy in all_champions:
        best_counter, best_delta2 = None, -float("inf")
        for ours in trio:
            for matchup in db.get_champion_matchups_by_name(ours, lane=lane):
                if matchup.enemy_name.lower() == enemy.lower():
                    if matchup.delta2 > best_delta2:
                        best_delta2, best_counter = matchup.delta2, ours
                    break
        if best_counter:
            covered[enemy] = (best_counter, best_delta2)
        else:
            uncovered.append(enemy)
    percent = len(covered) / len(all_champions) * 100
    buckets = [d for _, d in covered.values()]
    struggling = [(e, c, d) for e, (c, d) in covered.items() if d < 0]
    excellent = sum(d >= 2.0 for d in buckets)
    expected = {
        "strong": champions,
        "coverage": {
            "total": len(all_champions),
            "covered": len(covered),
            "percent": percent,
            "excellent": excellent,
            "good": sum(1.0 <= d < 2.0 for d in buckets),
            "decent": sum(0 <= d < 1.0 for d in buckets),
            "struggling": len(struggling),
            "difficult": [list(row) for row in sorted(struggling, key=lambda x: x[2])[:3]],
            "uncovered": uncovered,
            "level": (
                "excellent"
                if percent >= 85
                else "good" if percent >= 70 else "decent" if percent >= 50 else "gaps"
            ),
            "aggressive": excellent > len(struggling),
        },
    }
    covered_line = f"  - Covered: {len(covered)}/{len(all_champions)} champions ({percent:.1f}%)"
    return expected, printed, [covered_line]


def _check_tactics_printout(lines: list[str], printed: list[list[str]], covered: str) -> None:
    """Vérifie que `analyze` a imprimé les mêmes deltas et la même couverture que le calcul refait."""
    sections = []
    current: list[str] | None = None
    for line in lines:
        if line.strip() == "STRONG AGAINST:":
            current = []
            sections.append(current)
        elif current is not None and line.startswith("    - "):
            current.append(line.rsplit(" ", 2)[-2] + " " + line.rsplit(" ", 1)[-1])
        else:
            current = None
    if sections != printed or covered not in lines:
        raise SystemExit(
            f"[ERREUR] tactics : le calcul refait diverge de la sortie imprimée\n{lines}"
        )


def _trio_validators(db: Database, lane: str | None):
    """`validate_pool` et `validate_champion` des sondes : un champion est viable s'il a des matchups."""

    def stats(champion: str) -> dict[str, Any]:
        matchups = db.get_champion_matchups_by_name(champion, lane=lane)
        return {
            "has_data": bool(matchups),
            "matchups": len(matchups),
            "total_games": sum(m.games for m in matchups),
        }

    def validate_pool(pool: list[str]) -> tuple[list[str], dict[str, Any]]:
        report = {champion: stats(champion) for champion in pool}
        return [c for c in pool if report[c]["has_data"]], report

    def validate_champion(champion: str) -> tuple[bool, int, int, float]:
        found = stats(champion)
        return found["has_data"], found["matchups"], found["total_games"], 0.0

    return validate_pool, validate_champion


def _error_of(function: Callable[[], Any]) -> dict[str, str]:
    """`{"error": message}` de la `ValueError` levée par `function`."""
    try:
        _silently(function)
    except ValueError as error:
        return {"error": str(error)}
    raise SystemExit("[ERREUR] trio_error : aucune erreur levée")


def _recommend_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `recommend` : tier list, recommandations, trios, tactique et comparaison d'équipes."""
    db = _memory_database(conn)
    ks = _evaluator(db)[1]
    scorer = scoring.ChampionScorer(db)
    names = db.get_all_champion_names()
    all_names = sorted(names.values())
    rng = random.Random(0)

    # Tier lists : pool tiré parmi les champions du poste, plus un nom inconnu et un doublon.
    for lane in (None, *LANES):
        lane_champions = [row[0] for row in db.get_all_champion_scores(lane or "all")]
        pool = [*rng.sample(lane_champions, min(25, len(lane_champions))), "Inconnu"]
        pool.append(pool[0])
        for analysis in ("blind_pick", "counter_pick"):
            result = tier_list.TierListGenerator(db, scorer).generate_tier_list(
                pool, analysis, lane
            )
            yield {
                "part": "tier_list",
                **ks,
                "lane": lane,
                "analysis": analysis,
                "pool": pool,
                "lane_champions": lane_champions,
            }, result
    yield {
        "part": "tier_list",
        **ks,
        "lane": None,
        "analysis": "inconnu",
        "pool": [],
        "lane_champions": [row[0] for row in db.get_all_champion_scores("all")],
    }, (
        _error_of(
            lambda: tier_list.TierListGenerator(db, scorer).generate_tier_list([], "inconnu", None)
        )
    )

    # Recommandations d'un pool contre des équipes tirées au sort.
    minimum = analysis_config.MIN_GAMES_COMPETITIVE
    for index, (pool, lane) in enumerate(_named_pools(db)):
        enemy_team = rng.sample(all_names, rng.randrange(5))
        ally_team = rng.sample(all_names, rng.randrange(3))
        banned = rng.sample(all_names, 2)
        if index % 2:
            banned.append(pool[0])
        scorer._lane_restante_enabled = index % 2 == 0
        engine = recommendations.RecommendationEngine(db, scorer)
        scores, _ = _silently(
            engine.calculate_and_display_recommendations,
            enemy_team,
            ally_team,
            5,
            champion_pool=pool,
            banned_champions=banned,
            lane=lane,
        )
        skipped = sum(
            1
            for champion in pool
            if champion not in (*enemy_team, *ally_team, *banned)
            and sum(m.games for m in db.get_champion_matchups_by_name(champion, lane=lane))
            < minimum
        )
        yield {
            "part": "recommendations",
            "pool": pool,
            "lane": lane,
            "enemy_team": enemy_team,
            "ally_team": ally_team,
            "banned": banned,
            "gate": scorer._lane_restante_enabled,
        }, {"scores": [list(row) for row in scores], "skipped": skipped}

    # Trios, tactique : par pool de trois champions ou plus.
    tactics = trio_tactics.TrioTacticsReporter(db)
    for pool, lane in _pool_cases(db):
        if len(pool) < 3:
            continue
        validate_pool, validate_champion = _trio_validators(db, lane)
        case = {"pool": pool, "lane": lane, **ks}
        holistic, _ = _silently(
            trio_holistic.HolisticTrioFinder(db).find, pool, 5, validate_pool, lane
        )
        finder = trio_counterpick.CounterpickTrioFinder(
            db, SimpleNamespace(analyze=lambda *a, **k: None)
        )
        classic, _ = _silently(finder.optimal_trio_from_pool, pool, validate_pool, lane)
        fixed, _ = _silently(
            finder.optimal_duo_for_champion, pool[0], pool, validate_pool, validate_champion, lane
        )
        yield {"part": "trios", **case}, {
            "holistic": [{**row, "trio": list(row["trio"])} for row in holistic],
            "classic": {"champions": list(classic[:3]), "total_score": classic[3]},
            "fixed": {"champions": list(fixed[:3]), "total_score": fixed[3]},
        }
        trio = list(classic[:3])
        expected, printed, covered = _tactics_expected(db, trio, lane)
        _, lines = _silently(tactics.analyze, tuple(trio), lane=lane)
        _check_tactics_printout(lines, printed, covered[0])
        yield {"part": "tactics", "trio": trio, "lane": lane}, expected

    pool = _named_pools(db)[0][0]
    lane = _named_pools(db)[0][1]
    validate_pool, validate_champion = _trio_validators(db, lane)

    def keep(count: int | None):
        empty = {"total_games": 0, "has_data": False, "matchups": 0}
        return lambda p: (p[:count], {c: empty for c in p})

    finder = trio_counterpick.CounterpickTrioFinder(
        db, SimpleNamespace(analyze=lambda *a, **k: None)
    )
    errors = {
        ("holistic", 2, None, True): lambda: trio_holistic.HolisticTrioFinder(db).find(pool[:2]),
        ("holistic", 4, 2, True): lambda: trio_holistic.HolisticTrioFinder(db).find(
            pool[:4], 5, keep(2), lane
        ),
        ("classic", 2, None, True): lambda: finder.optimal_trio_from_pool(pool[:2], keep(3), lane),
        ("classic", 4, 2, True): lambda: finder.optimal_trio_from_pool(pool[:4], keep(2), lane),
        ("duo", 4, 3, False): lambda: finder.optimal_duo_for_champion(
            pool[0], pool[:4], keep(3), lambda c: (False, 0, 0, 0.0), lane
        ),
        ("duo", 2, 3, True): lambda: finder.optimal_duo_for_champion(
            pool[0], pool[:2], keep(3), lambda c: (True, 1, 1, 0.0), lane
        ),
        ("duo", 4, 1, True): lambda: finder.optimal_duo_for_champion(
            pool[0], pool[:4], keep(1), lambda c: (True, 1, 1, 0.0), lane
        ),
    }
    for (kind, size, keeping, fixed_has_data), call in errors.items():
        yield {
            "part": "trio_error",
            **ks,
            "kind": kind,
            "pool": pool[:size],
            "lane": lane,
            "keep": keeping,
            "fixed_has_data": fixed_has_data,
        }, _error_of(call)

    # Comparaison de deux équipes complètes, tirées des prédictions.
    predictions = [
        row
        for row in conn.execute(
            "SELECT ally_champions, enemy_champions FROM predictions ORDER BY rowid"
        )
        if row[0] and row[1]
    ]
    analyzer = team_analysis.TeamAnalyzer(db, scorer)
    for index in range(TEAM_CASES):
        ally_csv, enemy_csv = predictions[rng.randrange(len(predictions))]
        team1 = [names[int(c)] for c in ally_csv.split(",") if c]
        team2 = [names[int(c)] for c in enemy_csv.split(",") if c]
        scorer._lane_restante_enabled = index % 2 == 0
        yield {
            "part": "team",
            "team1": team1,
            "team2": team2,
            "gate": scorer._lane_restante_enabled,
        }, _team_expected(db, scorer, analyzer, team1, team2)


TEAM_CASES = 20


def _team_expected(
    db: Database,
    scorer: scoring.ChampionScorer,
    analyzer: team_analysis.TeamAnalyzer,
    team1: list[str],
    team2: list[str],
) -> dict[str, Any]:
    """Refait le calcul de `TeamAnalyzer.analyze_teams` (qui n'imprime que) et le vérifie."""
    scores = [
        [
            (
                c,
                scorer.score_against_team(
                    db.get_champion_matchups_by_name(c), other, champion_name=c
                ),
            )
            for c in team
        ]
        for team, other in ((team1, team2), (team2, team1))
    ]
    stats = [scorer.calculate_team_winrate([50.0 + a for _, a in side]) for side in scores]
    total = stats[0]["team_winrate"] + stats[1]["team_winrate"]
    normalized = [s["team_winrate"] / total * 100.0 if total > 0 else 50.0 for s in stats]
    diff = normalized[0] - normalized[1]
    level = (
        "strong"
        if abs(diff) >= 10
        else "moderate" if abs(diff) >= 5 else "small" if abs(diff) >= 2 else "very_close"
    )
    _, lines = _silently(analyzer.analyze_teams, team1, team2)
    expected_lines = [
        f"{c:<15} | {a:+5.2f}% advantage ({50.0 + a:.1f}% winrate)"
        for side in scores
        for c, a in side
    ] + [
        f"Team 1 vs Team 2: {normalized[0]:.1f}% vs {normalized[1]:.1f}%",
        f"Expected advantage: {diff:+.1f}% for Team 1",
    ]
    if any(line not in lines for line in expected_lines):
        raise SystemExit(f"[ERREUR] team : le calcul refait diverge de la sortie imprimée\n{lines}")
    return {
        "advantages": [[[c, a] for c, a in side] for side in scores],
        "raw": [s["team_winrate"] for s in stats],
        "normalized": normalized,
        "diff": diff,
        "confidence": level,
    }


# ---------- winprob (SPEC-64 §4.6, tâche 335) ----------

WINPROB_MODEL = PROJECT_ROOT / "tests" / "fixtures" / "parity" / "winprob_model.json"
WINPROB_FIELDS = (*wp_state.FEATURES, "gold")  # ordre des vecteurs d'état des cas
WINPROB_DETAIL_EVERY = 8  # transitions et segments : une partie sur 8 (taille des fixtures)
WINPROB_IMPACT_EVERY = 3  # impacts : une partie sur 3, 12 parties
WINPROB_INFER_IMAGES = 500
WINPROB_INFER_CHUNK = 50
WINPROB_SEED = 0


def _personal_games(conn: sqlite3.Connection) -> list[dict[str, Any]]:
    """Les 40 parties personnelles de `game_records`, bruts décodés, de la plus ancienne à la plus
    récente (l'ordre du rattrapage des impacts)."""
    rows = conn.execute(
        "SELECT game_id, player_participant_id, raw_game, raw_timeline, raw_eog, puuid "
        "FROM game_records ORDER BY game_creation_utc, game_id"
    )
    return [
        {
            "game_id": game_id,
            "pid": pid,
            "game": json.loads(raw_game),
            "timeline": json.loads(raw_timeline),
            "raw_eog": raw_eog,
            "puuid": puuid,
        }
        for game_id, pid, raw_game, raw_timeline, raw_eog, puuid in rows
    ]


def _winprob_model() -> wp_model.WinModel:
    """Le modèle de production figé dans les fixtures (`winprob_model.json`)."""
    return wp_model.WinModel.from_json(WINPROB_MODEL.read_text(encoding="utf-8"))


def _vec(state: dict[str, Any]) -> list[float]:
    """État de partie en vecteur de flottants, dans l'ordre de `WINPROB_FIELDS`."""
    return [float(state[name]) for name in WINPROB_FIELDS]


def _players_vec(players: dict[str, dict[int, Any]], teams: list[int]) -> list[list[float]]:
    """`players()` en trois listes (niveau, mort, réapparition) dans l'ordre des participants."""
    return [[float(players[name][pid]) for pid in teams] for name in ("level", "dead", "dead_s")]


def _winprob_state_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `winprob_state` : une partie personnelle par cas (`blue_win`, `frame_states`, et pour
    une partie sur `WINPROB_DETAIL_EVERY` les `transitions` et `segments`), puis `_respawn_s`."""
    for index, g in enumerate(_personal_games(conn)):
        game, timeline = g["game"], g["timeline"]
        detail = index % WINPROB_DETAIL_EVERY == 0
        output: dict[str, Any] = {
            "blue_win": wp_state.blue_win(game),
            "frame_states": [_vec(s) for s in wp_state.frame_states(game, timeline)],
        }
        if detail:
            order = [p["participantId"] for p in game["participants"]]
            output["transitions"] = [
                [e["type"], wp_impact.event_kind(e), e["timestamp"], _vec(before), _vec(after)]
                for e, before, after in wp_state.transitions(game, timeline)
            ]
            output["segments"] = [
                [_vec(a), _vec(b), _players_vec(pa, order), _players_vec(pb, order), killers]
                for a, b, pa, pb, killers in wp_state.segments(game, timeline)
            ]
        yield {"part": "game", "game_id": g["game_id"], "detail": detail}, output
    points = [
        [level, t]
        for level in range(-1, 21)
        for t in (0, 300, 899, 900, 1230, 1800, 2700, 3300, 4000)
    ]
    yield {"part": "respawn", "points": points}, [
        wp_state._respawn_s(lv, float(t)) for lv, t in points
    ]


def _winprob_infer_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `winprob_infer` : le modèle courant (`tests/fixtures/parity/winprob_model.json`) sur
    500 images tirées des parties personnelles (`random.Random(0)`), un tirage sur deux avec a
    priori de draft. Entrée : vecteurs `WINPROB_FIELDS` plus `draft`. `version` n'est pas comparée
    (identifiant différent par arbitrage, SPEC-64 §2)."""
    model = _winprob_model()
    yield {"part": "model"}, json.loads(model.to_json())
    states = [
        s for g in _personal_games(conn) for s in wp_state.frame_states(g["game"], g["timeline"])
    ]
    rng = random.Random(WINPROB_SEED)
    sample = [dict(s) for s in rng.sample(states, WINPROB_INFER_IMAGES)]
    for s in sample:
        s["draft"] = round(rng.uniform(-3.0, 3.0), 6) if rng.random() < 0.5 else 0.0
    extremes = [
        {**sample[0], "kills": 1e6, "towers": 1e6, "draft": 0.0},
        {**sample[0], "kills": -1e6, "towers": -1e6, "draft": 0.0},
        {**sample[1], "time_min": 0.0, "draft": 1.5},
        {**sample[1], "time_min": 90.0, "draft": -1.5},
    ]
    for part, chunks in (
        (
            "images",
            [
                sample[i : i + WINPROB_INFER_CHUNK]
                for i in range(0, len(sample), WINPROB_INFER_CHUNK)
            ],
        ),
        ("extremes", [extremes]),
    ):
        for chunk in chunks:
            yield {"part": part, "states": [_vec(s) + [s["draft"]] for s in chunk]}, {
                "expand": [[float(v) for v in wp_model.expand(s, model.inputs)] for s in chunk],
                "expand_default": [[float(v) for v in wp_model.expand(s)] for s in chunk[:5]],
                "logit": [model.logit(s) for s in chunk],
                "predict": [model.predict(s) for s in chunk],
                "logit_parts": [
                    [model.logit_parts(a, b)[name] for name in model.inputs]
                    for a, b in zip(chunk, chunk[1:])
                ],
            }


def _history_entry(rng: random.Random, queue: int, created: int, duration: int) -> dict[str, Any]:
    """Une entrée de l'historique LCU (champs lus par `ranked_games` seulement)."""
    return {
        "gameId": rng.randrange(10**9),
        "queueId": queue,
        "gameCreation": created,
        "gameDuration": duration,
        "participants": [
            {
                "championId": rng.choice((7, 22, 51, 81, 99)),
                "stats": {
                    "win": rng.random() < 0.5,
                    "kills": rng.randrange(15),
                    "deaths": rng.randrange(12),
                    "assists": rng.randrange(20),
                    "totalMinionsKilled": rng.randrange(300),
                    "neutralMinionsKilled": rng.randrange(40),
                },
            }
        ],
    }


def _form_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `form` : `ranked_games` (historique synthétique à graine fixe, entrées mal formées,
    historiques qui ne sont pas des listes), `form` (fenêtres, impacts partiels, durée nulle) et
    `player_impact` sur les 40 parties personnelles (et deux cas limites)."""
    rng = random.Random(WINPROB_SEED)
    queues = (420, 440, 450, 700)
    history = [
        _history_entry(
            rng,
            rng.choice(queues),
            1_700_000_000_000 + rng.randrange(40) * 3_600_000,
            rng.randrange(900, 2400),
        )
        for _ in range(30)
    ]
    history[5]["gameCreation"] = history[4]["gameCreation"]  # égalité de date : l'ordre est stable
    broken = [
        None,
        5,
        "texte",
        {},
        {"queueId": 420},
        {"queueId": 420, "participants": []},
        {"queueId": 420, "participants": [{"championId": 1}]},
        {"queueId": 420, "participants": {"0": 1}},
        {"queueId": 999, "participants": []},
        _history_entry(rng, 440, 1_700_100_000_000, 1800),
    ]
    queue_ids = [420, 440]
    for part, entries in (("mixed", history), ("broken", broken), ("empty", [])):
        yield {"part": "ranked", "history": entries, "queue_ids": queue_ids}, wp_form.ranked_games(
            entries, tuple(queue_ids)
        )
    for entries in (None, {}, "texte", 42):
        yield {"part": "ranked", "history": entries, "queue_ids": queue_ids}, wp_form.ranked_games(
            entries, tuple(queue_ids)
        )
    games = wp_form.ranked_games(history, tuple(queue_ids))
    games.append({**games[0], "game_id": 1, "duration_s": 0, "deaths": 0})
    impact_maps = {
        "none": {},
        "some": {g["game_id"]: round(rng.uniform(-8, 8), 3) for g in games[::2]},
        "all": {g["game_id"]: round(rng.uniform(-8, 8), 3) for g in games},
    }
    for name, impacts_by_game in impact_maps.items():
        for window in (0, 1, 5, 10, 20, 100):
            for champion in (7, 99, 0):
                yield {
                    "part": "form",
                    "games": games,
                    "impacts": [[k, v] for k, v in impacts_by_game.items()],
                    "champion_id": champion,
                    "window": window,
                    "name": name,
                }, wp_form.form(games, impacts_by_game, champion, window)
    zero = [{**games[0], "duration_s": 0}]
    yield {
        "part": "form",
        "games": zero,
        "impacts": [],
        "champion_id": 7,
        "window": 5,
        "name": "zero",
    }, wp_form.form(zero, {}, 7, 5)
    yield {
        "part": "form",
        "games": [],
        "impacts": [],
        "champion_id": 7,
        "window": 5,
        "name": "empty",
    }, wp_form.form([], {}, 7, 5)
    model = _winprob_model()
    personal = _personal_games(conn)
    entries = [
        {"game_id": g["game_id"], "puuid": g["puuid"], "timeline": True} for g in personal
    ] + [
        {"game_id": personal[0]["game_id"], "puuid": "inconnu", "timeline": True},
        {"game_id": personal[0]["game_id"], "puuid": personal[0]["puuid"], "timeline": False},
    ]
    by_id = {g["game_id"]: g for g in personal}
    yield {"part": "player_impact", "entries": entries}, [
        wp_form.player_impact(
            model,
            by_id[x["game_id"]]["game"],
            by_id[x["game_id"]]["timeline"] if x["timeline"] else None,
            x["puuid"],
        )
        for x in entries
    ]


def _team_rows(rows: list[dict[str, Any]]) -> list[list[Any]]:
    """Lignes d'impact en `[participant, instant, type, delta_p]`."""
    return [[r["participant_id"], r["event_time_ms"], r["event_type"], r["delta_p"]] for r in rows]


def _team_summary(teams: dict[int, dict[str, float]]) -> dict[str, list[float]]:
    """Bilan par équipe en `[attribué, total, non attribué]`, clés en texte."""
    return {
        str(t): [float(v["attributed"]), float(v["total"]), float(v["unattributed"])]
        for t, v in teams.items()
    }


def _impact_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `impact` : postes des 40 parties (`participant_roles` avec et sans écran de fin),
    puis pour une partie sur `WINPROB_IMPACT_EVERY` : `impacts` avec et sans postes, rapport du
    joueur, courbe, a priori de draft (K de `db_meta` passés dans l'entrée), et enfin
    `impact_review` sur les lignes du joueur de ces parties (plus récentes d'abord)."""
    model = _winprob_model()
    personal = _personal_games(conn)
    yield {"part": "roles", "game_ids": [g["game_id"] for g in personal]}, [
        {
            "eog": wp_pending._roles(g["game"], g["raw_eog"]),
            "game": participant_roles(g["game"]),
        }
        for g in personal
    ]
    db = _memory_database(conn)
    evaluator, ks = _evaluator(db)
    source = (evaluator, db.get_all_champion_names())
    review: list[list[Any]] = []
    for g in personal[::WINPROB_IMPACT_EVERY]:
        game, timeline, pid = g["game"], g["timeline"], g["pid"]
        roles = wp_pending._roles(game, g["raw_eog"])
        with_roles = wp_impact.impacts(model, game, timeline, roles)
        plain = wp_impact.impacts(model, game, timeline)
        team = {p["participantId"]: p["teamId"] for p in game["participants"]}[pid]
        draft = wp_draft.game_draft(game, source, roles)
        output = {
            "rows": _team_rows(with_roles["rows"]),
            "teams": _team_summary(with_roles["teams"]),
            "rows_plain": _team_rows(plain["rows"]),
            "teams_plain": _team_summary(plain["teams"]),
            "report": wp_report.impact_report(model, game, timeline, pid, with_roles),
            "curve": wp_report.curve(model, game, timeline, team),
            "draft": draft,
            "curve_points": [
                list(point) for point in wp_report.curve_points(model, game, timeline, team, draft)
            ],
        }
        review = [
            [g["game_id"], r["event_type"], r["delta_p"]]
            for r in with_roles["rows"]
            if r["participant_id"] == pid
        ] + review
        yield {"part": "game", "game_id": g["game_id"], **ks}, output
    for rows in (review, review[:40], []):
        yield {"part": "review", "rows": rows}, wp_report.impact_review(
            [{"game_id": gid, "event_type": kind, "delta_p": delta} for gid, kind, delta in rows]
        )


LANE_SEED = 0
LANE_ROWS_SAMPLE = 18
LANE_ROWS_EMPTY = 2
LANE_EXPECTED_PAIRS = 30
# Images gardées des parties réduites : au-delà de l'image 5 (CS) rien n'est lu, 7 images suffisent
# pour franchir `LANE_INDEX_MIN_FRAMES`.
LANE_INLINE_FRAMES = 8
# Champs de `participantFrames` gardés : ceux que lit `lane_rows`, plus ceux que le décodeur Rust exige.
LANE_FRAME_FIELDS = ("level", "minionsKilled", "jungleMinionsKilled", "totalGold", "xp")


def _crawl_games() -> dict[int, dict[str, Any]]:
    """Les parties lues de `crawl_parity.db` (`{game, timeline}` décodés), par `game_id`."""
    conn = sqlite3.connect(f"file:{CRAWL_PARITY_DB.resolve().as_posix()}?mode=ro", uri=True)
    try:
        return {
            game_id: wp_crawl.unpack(raw)
            for game_id, raw in conn.execute(
                "SELECT game_id, raw FROM crawl_games WHERE length(raw) > 0 ORDER BY game_id"
            )
        }
    finally:
        conn.close()


def _lane_rows_json(game: dict[str, Any], timeline: dict[str, Any] | None) -> dict[str, Any]:
    """`lane_rows` en `{poste: [bleu, rouge, {métrique: écart}]}`."""
    return {
        lane: [blue, red, diffs]
        for lane, (blue, red, diffs) in lane_indices.lane_rows(game, timeline).items()
    }


def _reduced_game(data: dict[str, Any]) -> tuple[dict[str, Any], dict[str, Any]]:
    """Partie du crawl réduite aux champs lus par `lane_rows` et aux premières images."""
    game = {
        "participants": [
            {
                "participantId": p["participantId"],
                "teamId": p["teamId"],
                "championId": p["championId"],
                "spell1Id": p.get("spell1Id"),
                "spell2Id": p.get("spell2Id"),
                "stats": {
                    "roleBoundItem": p["stats"].get("roleBoundItem"),
                    "gameEndedInEarlySurrender": p["stats"].get("gameEndedInEarlySurrender", False),
                },
            }
            for p in data["game"]["participants"]
        ]
    }
    timeline = {
        "frames": [
            {
                "timestamp": frame["timestamp"],
                "participantFrames": {
                    pid: {key: f[key] for key in LANE_FRAME_FIELDS}
                    for pid, f in frame["participantFrames"].items()
                },
                "events": [
                    {
                        "type": e["type"],
                        "timestamp": e["timestamp"],
                        "killerId": e.get("killerId"),
                        "victimId": e.get("victimId"),
                    }
                    for e in frame.get("events") or []
                    if e.get("type") == "CHAMPION_KILL"
                ],
            }
            for frame in data["timeline"]["frames"][:LANE_INLINE_FRAMES]
        ]
    }
    return game, timeline


def _lane_inline_cases(data: dict[str, Any]) -> list[tuple[str, dict[str, Any], dict[str, Any]]]:
    """Variantes d'une partie réduite : `(nom, game, timeline)`."""
    base_game, base_timeline = _reduced_game(data)
    roles = participant_roles(data["game"])
    top = {
        p["teamId"]: p["participantId"]
        for p in base_game["participants"]
        if roles.get(p["participantId"]) == "top"
    }
    blue_top, red_top = top[100], top[200]
    cases = [("base", base_game, base_timeline)]

    remake = copy.deepcopy(base_game)
    remake["participants"][3]["stats"]["gameEndedInEarlySurrender"] = True
    cases.append(("remake", remake, base_timeline))

    short = copy.deepcopy(base_timeline)
    short["frames"] = short["frames"][: game_plan_config.LANE_INDEX_MIN_FRAMES - 1]
    cases.append(("short_timeline", base_game, short))
    cases.append(("no_timeline", base_game, None))

    # Deux alliés revendiquent le même objet de quête : leurs postes deviennent ambigus.
    ambiguous = copy.deepcopy(base_game)
    blue = [p for p in ambiguous["participants"] if p["teamId"] == 100]
    blue[0]["stats"]["roleBoundItem"] = blue[1]["stats"]["roleBoundItem"]
    cases.append(("ambiguous_role", ambiguous, base_timeline))

    # Kills de lane à la borne de 6:00 : 359 999 ms compte, 360 000 ms non ; un kill rouge ; un kill
    # entre d'autres joueurs.
    kills = copy.deepcopy(base_timeline)
    others = [
        p["participantId"]
        for p in base_game["participants"]
        if p["participantId"] not in (blue_top, red_top)
    ]
    kills["frames"][5]["events"] += [
        {"type": "CHAMPION_KILL", "timestamp": 359_999, "killerId": blue_top, "victimId": red_top},
        {"type": "CHAMPION_KILL", "timestamp": 360_000, "killerId": blue_top, "victimId": red_top},
        {"type": "CHAMPION_KILL", "timestamp": 300_000, "killerId": red_top, "victimId": blue_top},
        {"type": "CHAMPION_KILL", "timestamp": 300_000, "killerId": red_top, "victimId": blue_top},
        {
            "type": "CHAMPION_KILL",
            "timestamp": 100_000,
            "killerId": others[0],
            "victimId": others[1],
        },
        {"type": "OTHER", "timestamp": 100_000, "killerId": blue_top, "victimId": red_top},
    ]
    cases.append(("lane_kills", base_game, kills))

    # Un joueur absent de l'image 5 compte pour zéro sbire.
    missing = copy.deepcopy(base_timeline)
    del missing["frames"][5]["participantFrames"][str(red_top)]
    cases.append(("missing_player_frame", base_game, missing))
    return cases


def _lane_expected_cases(
    computed: dict[str, Any], rng: random.Random
) -> Iterable[tuple[dict[str, Any], Any]]:
    """Cas de `expected` : couples tirés des effets calculés, puis cas limites."""
    for _ in range(LANE_EXPECTED_PAIRS):
        role = rng.choice(ROLES)
        champions = sorted(computed["effects"][role], key=int)
        champion, opponent = (int(c) for c in rng.sample(champions, 2))
        yield {
            "part": "expected",
            "role": role,
            "champion": champion,
            "opponent": opponent,
            "indices": None,
        }, lane_indices.expected(computed, role, champion, opponent)
    role = "top"
    champions = sorted(computed["effects"][role], key=int)
    known, other = int(champions[0]), int(champions[1])
    edges = [
        (role, known, 999_999, None),  # adversaire absent
        (role, 999_999, other, None),  # champion absent
        (role, 999_999, 999_998, None),  # aucun des deux
        (role, known, other, {}),  # indices vides
        ("support", known, other, {"effects": {"top": {}}, "gain": {}}),  # poste absent
    ]
    pair = {
        "1": {"cs_5": [2.5, 10], "kills_6": [0.1, 10], "xp_3": [-3.0, 10]},
        "2": {"cs_5": [-1.0, 4], "kills_6": [0.25, 4], "xp_3": [1.5, 4]},
        "3": {},
    }
    for gains in (
        {"cs_5": 0.01, "kills_6": 0.0099, "xp_3": 0.5},  # seuil atteint, juste sous, au-dessus
        {"cs_5": 0.0, "kills_6": 0.0, "xp_3": 0.0},  # tous sous le seuil
        {"cs_5": 0.9},  # gains manquants : 0
        {"cs_5": -0.5, "kills_6": 0.02, "xp_3": 1.0},  # gain négatif
    ):
        edges.append(("top", 1, 2, {"effects": {"top": pair}, "gain": {"top": gains}}))
    edges.append(("top", 1, 3, {"effects": {"top": pair}, "gain": {"top": {"cs_5": 0.9}}}))
    edges.append(("top", 1, 2, {"effects": {"top": pair}}))  # pas de gains
    for role, champion, opponent, indices in edges:
        used = computed if indices is None else indices
        yield {
            "part": "expected",
            "role": role,
            "champion": champion,
            "opponent": opponent,
            "indices": indices,
        }, lane_indices.expected(used, role, champion, opponent)


def _lane_indices_probe(_conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `lane_indices` : `compute`, `lane_rows` (parties du crawl et variantes réduites) et
    `expected` sur `crawl_parity.db` (SPEC-64 §4.6)."""
    computed = lane_indices.compute(CRAWL_PARITY_DB)
    computed.pop("computed_utc")
    yield {"part": "compute"}, computed
    games = _crawl_games()
    rng = random.Random(LANE_SEED)
    filled = [i for i, g in games.items() if lane_indices.lane_rows(g["game"], g["timeline"])]
    empty = [i for i in games if i not in set(filled)]
    chosen = sorted(rng.sample(filled, LANE_ROWS_SAMPLE) + rng.sample(empty, LANE_ROWS_EMPTY))
    for game_id in chosen:
        data = games[game_id]
        yield {"part": "lane_rows", "game_id": game_id}, _lane_rows_json(
            data["game"], data["timeline"]
        )
    for name, game, timeline in _lane_inline_cases(games[filled[0]]):
        yield {"part": "lane_rows_inline", "name": name, "game": game, "timeline": timeline}, (
            _lane_rows_json(game, timeline)
        )
    yield from _lane_expected_cases(computed, rng)


FIT_TOLERANCE = {"float_abs": 1e-6}
SCORE_TOLERANCE = {"float_abs": 1e-4}
# `WINPROB_MAX_ROWS` du second cas : `crawl_parity.db` compte ~14 000 images (500 parties × 28), le
# plafond en garde la moitié.
FIT_REDUCED_MAX_ROWS = 7_000


def _fit_cases(max_rows: int) -> Iterable[tuple[Any, ...]]:
    """Les cas de `winprob_fit` pour un plafond d'images donné."""
    default = winprob_config.WINPROB_MAX_ROWS
    winprob_config.WINPROB_MAX_ROWS = max_rows
    try:
        (train_x, train_y), (val_x, val_y) = wp_train.load(CRAWL_PARITY_DB)
        base = sum(val_y) / len(val_y)
        yield {"part": "load", "max_rows": max_rows}, {
            "train_images": len(train_x),
            "validation_images": len(val_x),
            "base_rate": base,
        }
        for name, inputs in (
            ("model", wp_model.MODEL_INPUTS),
            ("gold", wp_model.MODEL_INPUTS + ("gold",)),
        ):
            model = wp_model.fit(train_x, train_y, inputs)
            case = {"part": "fit", "max_rows": max_rows, "inputs": name}
            yield case, {"mean": model.mean, "scale": model.scale, "weights": model.weights}, (
                FIT_TOLERANCE
            )
            yield {**case, "part": "evaluate"}, wp_model.evaluate(model, val_x, val_y), (
                SCORE_TOLERANCE
            )
        yield {"part": "cross_validate", "max_rows": max_rows}, wp_train.cross_validate(
            CRAWL_PARITY_DB
        ), SCORE_TOLERANCE
    finally:
        winprob_config.WINPROB_MAX_ROWS = default


def _winprob_fit_probe(_conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `winprob_fit` : entraînement sur `crawl_parity.db`, plafond par défaut puis réduit."""
    yield from _fit_cases(winprob_config.WINPROB_MAX_ROWS)
    yield from _fit_cases(FIT_REDUCED_MAX_ROWS)


COACHING_NO_EOG_EVERY = 4  # `without_eog` : une partie sur 4 (taille des fixtures)
COACHING_TRADE_MINUTES = (14, 25)
COACHING_SEED = 0
COACHING_FORMAT_VALUES = (
    0.0, -0.0, 0.5, 1.5, 2.5, -0.4, 0.4999, 12.345, -3.7, 1234.5, 0.125, 0.07, 0.995, 99.5, 1e6,
    -250.5, 0.3333333,
)  # fmt: skip
# Parties modifiées de `part: edited` : (nom, modifications du brut, de la timeline, images gardées,
# sans écran de fin). Une modification est `[chemin, valeur]` ou `[chemin, {"__delete__": true}]`.
_DELETE = {"__delete__": True}
COACHING_EDITS: dict[str, dict[str, Any]] = {
    "remake": {"game": [[["participants", 0, "stats", "gameEndedInEarlySurrender"], True]]},
    "no_duration": {"game": [[["gameDuration"], 0]]},
    "missing_stat": {"game": [[["participants", 3, "stats", "kills"], _DELETE]]},
    "short_timeline": {"frames": 12},
    "one_frame": {"frames": 1},
    "no_frames": {"frames": 0},
    "ambiguous_roles": {
        "no_eog": True,
        "game": [
            edit
            for i in range(10)
            for edit in (
                [["participants", i, "stats", "roleBoundItem"], 0],
                [["participants", i, "spell1Id"], 1],
                [["participants", i, "spell2Id"], 2],
            )
        ],
    },
    "missing_frame": {"timeline": [[["frames", 15, "participantFrames", "3"], _DELETE]]},
    "no_kills_no_damage": {
        "game": [
            edit
            for i in range(5)
            for edit in (
                [["participants", i, "stats", "kills"], 0],
                [["participants", i, "stats", "assists"], 0],
                [["participants", i, "stats", "totalDamageDealtToChampions"], 0],
            )
        ]
    },
}


def _apply_edits(data: Any, edits: list[list[Any]]) -> None:
    """Applique `[chemin, valeur]` à `data` (`{"__delete__": true}` supprime la clé)."""
    for path, value in edits:
        node = data
        for key in path[:-1]:
            node = node[key]
        if value == _DELETE:
            del node[path[-1]]
        else:
            node[path[-1]] = value


def _metric_columns(rows: list[Any]) -> dict[str, Any]:
    """Lignes de métriques en colonnes : par participant `[id, équipe, poste, champion, valeurs]`,
    les valeurs dans l'ordre de `METRICS` (`null` si omise)."""
    by_pid: dict[int, list[Any]] = {}
    for r in rows:
        entry = by_pid.setdefault(r.participant_id, [r.team_id, r.role, r.champion_id, {}])
        entry[3][r.metric] = r.value
    return {
        "n": len(rows),
        "names": (
            [r.metric for r in rows if r.participant_id == rows[0].participant_id] if rows else []
        ),
        "participants": [
            [pid, team, role, champion, [values.get(m) for m in co_metrics.METRICS]]
            for pid, (team, role, champion, values) in by_pid.items()
        ],
    }


def _trades_json(game: dict[str, Any], timeline: dict[str, Any], minute: int) -> dict[str, Any]:
    """`death_trades` de chaque participant : `[instant de la mort, instant de l'échange, type]`."""
    return {
        str(p["participantId"]): [
            [
                t.death["timestamp"],
                t.trade["timestamp"] if t.trade else None,
                t.trade["type"] if t.trade else None,
            ]
            for t in co_metrics.death_trades(game, timeline, p["participantId"], minute)
        ]
        for p in game["participants"]
    }


def _coaching_metrics_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `coaching_metrics` : voir l'en-tête du fichier."""
    personal = _personal_games(conn)
    for index, g in enumerate(personal):
        game, timeline = g["game"], g["timeline"]
        eog = json.loads(g["raw_eog"]) if g["raw_eog"] else None
        output: dict[str, Any] = {
            "with_eog": _metric_columns(co_metrics.compute_metrics(game, timeline, eog)),
            "no_timeline": _metric_columns(co_metrics.compute_metrics(game, None, eog)),
            "death_trades": {
                str(minute): _trades_json(game, timeline, minute)
                for minute in COACHING_TRADE_MINUTES
            },
        }
        if index % COACHING_NO_EOG_EVERY == 0:
            output["without_eog"] = _metric_columns(co_metrics.compute_metrics(game, timeline))
        yield {"part": "game", "game_id": g["game_id"]}, output
    base = personal[1]
    for name, spec in COACHING_EDITS.items():
        game, timeline = copy.deepcopy(base["game"]), copy.deepcopy(base["timeline"])
        eog = None if spec.get("no_eog") or not base["raw_eog"] else json.loads(base["raw_eog"])
        _apply_edits(game, spec.get("game", []))
        _apply_edits(timeline, spec.get("timeline", []))
        if "frames" in spec:
            timeline["frames"] = timeline["frames"][: spec["frames"]]
        try:
            output = {"rows": _metric_columns(co_metrics.compute_metrics(game, timeline, eog))}
        except (KeyError, TypeError):
            output = {"error": "missing"}
        yield {
            "part": "edited",
            "name": name,
            "game_id": base["game_id"],
            "game_edits": spec.get("game", []),
            "timeline_edits": spec.get("timeline", []),
            "truncate_frames": spec.get("frames"),
            "no_eog": bool(spec.get("no_eog")),
        }, output
    yield {"part": "format", "values": list(COACHING_FORMAT_VALUES)}, {
        name: [co_metrics.format_value(name, v) for v in COACHING_FORMAT_VALUES]
        for name in co_metrics.METRICS
    }


def _reference_json(ref: co_grid.Reference | None) -> dict[str, Any] | None:
    """Référence en objet `{mean, sd, n, source}` (`null` sans référence)."""
    if ref is None:
        return None
    return {"mean": float(ref.mean), "sd": ref.sd, "n": ref.n, "source": ref.source}


def _onetricks_game(rng: random.Random, role: str) -> dict[str, Any]:
    """Une partie de `matchHistory` bien formée (champs lus par `objective_from_history`)."""
    duration = rng.randrange(1200, 2400)
    team_kills = rng.randrange(8, 45)
    return {
        "gameRoles": {
            "playerRole": role,
            "gd15": rng.randrange(-900, 900),
            "exp15": rng.randrange(-700, 700),
        },
        "details": {
            "gameDuration": duration,
            "teamKills": team_kills,
            "playerData": {
                "stats": {
                    "cs": rng.randrange(120, 400),
                    "deaths": rng.randrange(0, 11),
                    "kills": rng.randrange(0, team_kills // 2 + 1),
                    "assists": rng.randrange(0, 15),
                }
            },
        },
    }


def _onetricks_history(
    rng: random.Random, roles: tuple[str, ...], count: int, malformed: bool
) -> list[dict[str, Any]]:
    """`count` parties tirées parmi `roles` ; avec `malformed`, des parties à champs absents, nuls,
    de durée nulle ou sans kill d'équipe (les cas que les deux côtés ignorent)."""
    history = [_onetricks_game(rng, rng.choice(roles)) for _ in range(count)]
    if not malformed:
        return history
    for i in range(0, count, 7):
        game = history[i]
        kind = (i // 7) % 7
        if kind == 0:
            game["details"]["gameDuration"] = 0
        elif kind == 1:
            game["details"]["teamKills"] = 0
        elif kind == 2:
            del game["details"]["playerData"]
        elif kind == 3:
            game["gameRoles"]["gd15"] = None
        elif kind == 4:
            game["gameRoles"] = None
        elif kind == 5:
            game["details"]["playerData"]["stats"]["cs"] = "n/a"
        else:
            del game["details"]
    history.insert(3, {})
    history.insert(9, {"gameRoles": {"playerRole": "top"}})
    return history


def _grid_probe(_conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `grid` : voir l'en-tête du fichier."""
    rng = random.Random(COACHING_SEED)
    for size in (0, 1, 2, 3, 5, 15, 40):
        values = [round(rng.gauss(300, 250), 3) for _ in range(size)]
        yield {"part": "reference", "values": values}, {
            "from": _reference_json(co_grid.reference_from(values, "test")),
            "norm": {
                name: _reference_json(co_grid.norm_reference(name, values))
                for name in ("cs_per_min", "gold_diff_15", "xp_diff_15")
            },
        }
    # z-scores : référence normale, sans écart-type, d'écart-type nul, absente ; sens des deux signes
    refs = [
        co_grid.Reference(10.0, 2.5, 20),
        co_grid.Reference(10.0, None, 1),
        co_grid.Reference(10.0, 0.0, 5),
        None,
    ]
    points = [-3.0, 0.0, 7.5, 10.0, 12.5, 25.0]
    yield {
        "part": "z",
        "refs": [_reference_json(r) for r in refs],
        "values": points,
    }, [[[co_grid.z_score(v, r, sense) for v in points] for sense in (1, -1)] for r in refs]
    histories = {
        "all_roles": _onetricks_history(rng, ("top", "jungle", "mid", "bot", "supp"), 400, False),
        "malformed": _onetricks_history(rng, ("top", "mid", "supp"), 160, True),
        "few": _onetricks_history(rng, ("top", "jungle", "mid", "bot", "supp"), 40, False),
    }
    boundary = [_onetricks_game(rng, "top") for _ in range(20)]
    del boundary[3]["details"]["playerData"]["stats"]["deaths"]  # 19 valeurs : sous le seuil
    histories["boundary"] = boundary
    for name, history in histories.items():
        yield {"part": "objective", "name": name, "history": history}, {
            lane: {
                metric: _reference_json(ref)
                for metric, ref in co_grid.objective_from_history(
                    history, lane, f"OneTricks {name}"
                ).items()
            }
            for lane in co_metrics.ROLES
        }


COACHING_SKIP_MODULUS = 4
_FINDINGS_DDL = (
    """CREATE TABLE game_metrics (
        game_id INTEGER NOT NULL, participant_id INTEGER NOT NULL, metric TEXT NOT NULL,
        is_player INTEGER NOT NULL DEFAULT 0, role TEXT, champion_id INTEGER, value REAL NOT NULL,
        norm_mean REAL, norm_sd REAL, norm_n INTEGER, z_norm REAL, objective_value REAL,
        objective_sd REAL, objective_source TEXT, z_objective REAL, grid_version INTEGER,
        PRIMARY KEY (game_id, participant_id, metric))""",
    """CREATE TABLE game_findings (
        game_id INTEGER NOT NULL, metric TEXT NOT NULL, polarity TEXT NOT NULL, z REAL NOT NULL,
        reference TEXT NOT NULL, rank INTEGER NOT NULL, PRIMARY KEY (game_id, metric))""",
)


def _objective_table() -> dict[str, dict[str, list[Any]]]:
    """Objectifs synthétiques fixes : par poste et métrique, `[moyenne, écart-type, n, source]`."""
    base = {
        "cs_per_min": (7.0, 0.9),
        "deaths_per_10": (2.6, 0.8),
        "kill_participation": (0.55, 0.12),
        "gold_diff_15": (150.0, 600.0),
        "xp_diff_15": (100.0, 400.0),
    }
    table: dict[str, dict[str, list[Any]]] = {}
    for index, role in enumerate(co_metrics.ROLES):
        scale = 1 + 0.05 * index
        table[role] = {
            metric: [mean * scale, sd * scale, 80, f"OneTricks Test {role} n=80"]
            for metric, (mean, sd) in base.items()
        }
    table["top"]["xp_diff_15"] = [100.0, None, 20, "OneTricks Test top n=20"]
    return table


def _finding_json(f: co_findings.Finding) -> dict[str, Any]:
    return {
        "metric": f.metric,
        "value": f.value,
        "z": f.z,
        "reference": f.reference,
        "weight": f.weight,
        "norm": _reference_json(f.norm),
        "objective": _reference_json(f.objective),
    }


def _analysis_json(a: co_findings.GameAnalysis) -> dict[str, Any]:
    return {
        "game_id": a.game_id,
        "queue_id": a.queue_id,
        "duration_s": a.duration_s,
        "win": a.win,
        "role": a.role,
        "champion_id": a.champion_id,
        "opponent_champion_id": a.opponent_champion_id,
        "values": a.values,
        "norm_n": a.norm_n,
        "objective_z": a.objective_z,
        "negatives": [_finding_json(f) for f in a.negatives],
        "positives": [_finding_json(f) for f in a.positives],
    }


def _coaching_findings_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `coaching_findings` : voir l'en-tête du fichier."""
    memory = sqlite3.connect(":memory:")
    conn.backup(memory)
    for ddl in _FINDINGS_DDL:
        memory.execute(ddl)
    db = SimpleNamespace(connection=memory)
    table = _objective_table()

    def objective(champion_id: int, role: str) -> dict[str, co_grid.Reference]:
        if champion_id % COACHING_SKIP_MODULUS == 0:
            return {}
        return {m: co_grid.Reference(v[0], v[1], v[2], v[3]) for m, v in table[role].items()}

    analyses = co_findings.analyze_pending(db, objective)
    again = co_findings.analyze_pending(db, objective)
    cursor = memory.cursor()
    metrics = [
        list(row)
        for row in cursor.execute(
            "SELECT game_id, participant_id, metric, is_player, role, champion_id, value, norm_mean, "
            "norm_sd, norm_n, z_norm, objective_value, objective_sd, objective_source, "
            "z_objective, grid_version FROM game_metrics ORDER BY game_id, participant_id, metric"
        )
    ]
    others = [
        list(row)
        for row in cursor.execute(
            "SELECT game_id, participant_id, role, champion_id, count(*), sum(value) FROM game_metrics "
            "WHERE is_player = 0 GROUP BY game_id, participant_id ORDER BY game_id, participant_id"
        )
    ]
    findings = [
        list(row)
        for row in cursor.execute(
            "SELECT game_id, metric, polarity, z, reference, rank FROM game_findings "
            "ORDER BY game_id, metric"
        )
    ]
    yield {
        "objectives": table,
        "skip_modulus": COACHING_SKIP_MODULUS,
    }, {
        "analyses": [_analysis_json(a) for a in analyses],
        "again": len(again),
        "player_rows": [row for row in metrics if row[3] == 1],
        "others": others,
        "findings": findings,
    }


_GOALS_DDL = (
    """CREATE TABLE coaching_goals (
        id INTEGER PRIMARY KEY AUTOINCREMENT, metric TEXT NOT NULL, role TEXT NOT NULL,
        target REAL NOT NULL, origin TEXT NOT NULL, status TEXT NOT NULL, started_utc TEXT NOT NULL,
        acquired_utc TEXT, reference TEXT NOT NULL DEFAULT 'norm')""",
    """CREATE TABLE goal_verdicts (
        goal_id INTEGER NOT NULL, game_id INTEGER NOT NULL, value REAL NOT NULL,
        held INTEGER NOT NULL, PRIMARY KEY (goal_id, game_id))""",
    """CREATE TABLE rank_snapshots (
        id INTEGER PRIMARY KEY AUTOINCREMENT, captured_utc TEXT NOT NULL, queue TEXT NOT NULL,
        tier TEXT NOT NULL, division TEXT, lp INTEGER NOT NULL, wins INTEGER, losses INTEGER,
        lp_delta INTEGER, game_id INTEGER, puuid TEXT)""",
    """CREATE TABLE game_impact (
        game_id INTEGER NOT NULL, participant_id INTEGER NOT NULL, event_time_ms INTEGER NOT NULL,
        event_type TEXT NOT NULL, delta_p REAL NOT NULL, model_version TEXT NOT NULL)""",
    "DROP TABLE predictions",
    """CREATE TABLE predictions (
        game_id INTEGER, recommended_champion_id INTEGER, picked_champion_id INTEGER)""",
)


def _analyzed_memory(conn: sqlite3.Connection, merged_puuid: str | None = None):
    """Copie en mémoire de `parity.db` avec les tables du coach, les 40 parties analysées par
    `analyze_pending` (objectifs de `_objective_table`), toutes au compte `merged_puuid` s'il est
    donné. Rend `(mémoire, db, analyses, table)`."""
    memory = sqlite3.connect(":memory:")
    conn.backup(memory)
    for ddl in _FINDINGS_DDL + _GOALS_DDL:
        memory.execute(ddl)
    if merged_puuid:
        memory.execute("UPDATE game_records SET puuid = ?", (merged_puuid,))
    db = SimpleNamespace(connection=memory)
    table = _objective_table()

    def objective(champion_id: int, role: str) -> dict[str, co_grid.Reference]:
        if champion_id % COACHING_SKIP_MODULUS == 0:
            return {}
        return {m: co_grid.Reference(v[0], v[1], v[2], v[3]) for m, v in table[role].items()}

    return memory, db, co_findings.analyze_pending(db, objective), table


def _pattern_json(p: co_progression.Pattern) -> list[Any]:
    return [p.metric, p.polarity, p.count, p.games, p.p_value]


def _window_gap_json(g: co_progression.WindowGap) -> dict[str, Any]:
    return {
        "metric": g.metric,
        "mean_z": g.mean_z,
        "zs": g.zs,
        "game_ids": g.game_ids,
        "mean_value": g.mean_value,
        "mean_norm": g.mean_norm,
        "objective": g.objective,
    }


def _trend_json(t: co_progression.Trend) -> list[Any]:
    return [t.metric, t.before, t.after, t.t, t.games, t.verdict]


def _lp_snapshots(rng: random.Random, count: int) -> list[list[Any]]:
    """`count` photos `[captured_utc, queue, tier, division, lp]` dans l'ordre chronologique."""
    shots = []
    for index in range(count):
        tier = rng.choice(co_progression.TIERS)
        division = (
            None
            if tier in ("MASTER", "GRANDMASTER", "CHALLENGER")
            else rng.choice([*co_progression.DIVISIONS, None])
        )
        shots.append(
            [
                f"2026-11-{1 + index:02d} 1{index % 10}:30:00",
                rng.choice(["RANKED_SOLO_5x5", "RANKED_FLEX_SR"]),
                tier,
                division,
                rng.randrange(0, 100),
            ]
        )
    return shots


def _goal_json(goal: dict[str, Any]) -> list[Any]:
    return [
        goal["id"],
        goal["metric"],
        goal["role"],
        goal["target"],
        goal["origin"],
        goal["status"],
        goal["reference"],
    ]


def _scenario_extras(
    rng: random.Random, memory: sqlite3.Connection
) -> tuple[list[list[Any]], list[list[Any]]]:
    """Photos de rang (deux comptes, le dernier relevé au compte joué) et impacts de 25 parties."""
    accounts = [
        row[0] for row in memory.execute("SELECT DISTINCT puuid FROM game_records ORDER BY puuid")
    ]
    shots = [[*shot, "p9999"] for shot in _lp_snapshots(rng, 3)]
    shots += [[*shot, accounts[-1]] for shot in _lp_snapshots(rng, 7)]
    kinds = ["kill", "death", "lost_tower", "levels", "respawn", "lost_dragon", "assist"]
    impacts = []
    games = memory.execute(
        "SELECT game_id, player_participant_id FROM game_records ORDER BY game_creation_utc LIMIT 25"
    ).fetchall()
    for game_id, pid in games:
        for index in range(rng.randrange(3, 7)):
            impacts.append(
                [
                    game_id,
                    pid,
                    60_000 * (index + 1) + rng.randrange(0, 1000),
                    rng.choice(kinds),
                    round(rng.uniform(-0.04, 0.04), 5),
                    "wp-test+c3",
                ]
            )
    return shots, impacts


def _run_step(
    step: dict[str, Any],
    db: SimpleNamespace,
    repo: CoachingRepository,
    analyses: list[co_findings.GameAnalysis],
    extras: tuple[list[list[Any]], list[list[Any]]],
) -> Any:
    """Une étape du script du scénario de `progression`."""
    op = step["op"]
    if op == "propose":
        return co_goals.propose(repo, step["role"])
    if op == "next_proposal":
        proposal = co_goals.next_proposal(repo, step["role"])
        return list(proposal) if proposal else None
    if op == "set_goal":
        return co_goals.set_goal(
            repo, step["metric"], step["role"], step["origin"], step["reference"]
        )
    if op == "judge_all":
        return [line for analysis in analyses for line in co_goals.judge(repo, analysis)]
    if op == "reminder":
        return co_goals.draft_reminder(db)
    if op == "load_extras":
        shots, impacts = extras
        db.connection.executemany(
            "INSERT INTO rank_snapshots (captured_utc, queue, tier, division, lp, puuid) "
            "VALUES (?, ?, ?, ?, ?, ?)",
            shots,
        )
        db.connection.executemany("INSERT INTO game_impact VALUES (?, ?, ?, ?, ?, ?)", impacts)
        db.connection.commit()
        return len(shots) + len(impacts)
    if op == "mutate":
        # le jeu de 40 parties n'a ni schéma négatif ni tendance : on en fabrique sur les lignes du joueur
        for metric, z in step["z"]:
            db.connection.execute(
                "UPDATE game_metrics SET z_norm = ? WHERE is_player = 1 AND metric = ?", (z, metric)
            )
        for metric, first, delta in step["ramps"]:
            games = db.connection.execute(
                "SELECT m.game_id FROM game_metrics m JOIN game_records g ON g.game_id = m.game_id "
                "WHERE m.is_player = 1 AND m.metric = ? ORDER BY g.game_creation_utc, m.game_id",
                (metric,),
            ).fetchall()
            for index, (game_id,) in enumerate(games):
                db.connection.execute(
                    "UPDATE game_metrics SET value = ? "
                    "WHERE is_player = 1 AND metric = ? AND game_id = ?",
                    (first + delta * index, metric, game_id),
                )
        db.connection.commit()
        return len(step["z"]) + len(step["ramps"])
    if op == "review":
        return co_report.review(db)
    raise ValueError(op)


def _scenario_steps(main: str) -> list[dict[str, Any]]:
    """Script du scénario : axes proposés, posés, refusés, jugés, rappelés, puis deux bilans."""

    def goal(metric: str, reference: str = "norm", origin: str = "player") -> dict[str, Any]:
        return {
            "op": "set_goal",
            "metric": metric,
            "role": main,
            "origin": origin,
            "reference": reference,
        }

    return [
        {"op": "next_proposal", "role": main},
        {"op": "propose", "role": main},
        goal("bogus"),
        goal("untraded_deaths_14"),
        goal("untraded_deaths_14"),
        goal("solo_deaths", "objective"),
        goal("gold_diff_15", "objective"),
        goal("cs_10"),
        {"op": "next_proposal", "role": main},
        {"op": "judge_all"},
        {"op": "reminder"},
        {
            "op": "mutate",
            "z": [["xp_diff_15", -2.0], ["deaths_before_14", -1.5]],
            "ramps": [
                ["deaths_per_10", 1.0, 0.2],
                ["damage_per_min", 900.0, -12.0],
                ["cs_10", 60.0, 0.9],
            ],
        },
        {"op": "review"},
        {"op": "load_extras"},
        {"op": "review"},
        {"op": "propose", "role": main},
        {"op": "review"},
    ]


def _progression_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `progression` : voir l'en-tête du fichier."""
    memory, db, analyses, table = _analyzed_memory(conn)
    repo = CoachingRepository(db)
    header = {"objectives": table, "skip_modulus": COACHING_SKIP_MODULUS}
    for role in co_metrics.ROLES:
        history = repo.player_history(role)
        metrics = list(co_grid.GRID[role])
        yield {"part": "history", "role": role, **header}, {
            "rows": len(history),
            "patterns": [_pattern_json(p) for p in co_progression.patterns(history, role)],
            "profile": [list(r) for r in co_progression.profile(history, role)],
            "objective_gaps": [list(r) for r in co_progression.objective_gaps(history, role)],
            "trends": [_trend_json(t) for t in co_progression.trends(history, role)],
            "window_gaps": {
                str(size): [
                    _window_gap_json(g) for g in co_progression.window_gaps(history, role, size)
                ]
                for size in (10, 20, 40)
            },
            "targets": {
                metric: [
                    co_goals._target(history, metric),
                    co_goals._objective_value(history, metric),
                ]
                for metric in metrics
            },
        }
    points = [-8.0, -4.5, -3.0, -1.96, -1.0, -0.5, -1e-9, 0.0, 0.1, 0.5, 1.0, 1.96, 3.0, 6.0, 8.0]
    yield {"part": "lower_tail", "values": points}, [co_progression.lower_tail(z) for z in points]
    cases = [
        [tier, division, lp]
        for tier in [*co_progression.TIERS, "UNRANKED"]
        for division in [*co_progression.DIVISIONS, None, "X"]
        for lp in (0, 75, 100)
    ]
    yield {"part": "lp_scale", "cases": cases}, [co_progression.lp_scale(*c) for c in cases]
    rng = random.Random(COACHING_SEED)
    for shots in ([], _lp_snapshots(rng, 1), _lp_snapshots(rng, 12), _lp_snapshots(rng, 25)):
        changes = co_progression.lp_changes([tuple(s) for s in shots])
        yield {"part": "lp_changes", "snapshots": shots}, [
            [queue, list(first), list(last), delta]
            for queue, (first, last, delta) in changes.items()
        ]
    # scénario sur une copie neuve, toutes les parties au compte le plus actif (sinon le compte joué
    # n'a que 5 parties et la norme reste en construction)
    merged = max(
        (row[0] for row in memory.execute("SELECT DISTINCT puuid FROM game_records")),
        key=lambda puuid: memory.execute(
            "SELECT count(*) FROM game_records WHERE puuid = ?", (puuid,)
        ).fetchone()[0],
    )
    memory, db, analyses, _table = _analyzed_memory(conn, merged)
    played = CoachingRepository.played(db)
    roles = played.player_roles()
    main = max(roles, key=roles.get)
    extras = _scenario_extras(random.Random(COACHING_SEED + 1), memory)
    steps = _scenario_steps(main)
    results = [_run_step(step, db, played, analyses, extras) for step in steps]
    cursor = memory.cursor()
    yield {
        "part": "scenario",
        "main": main,
        "merged_puuid": merged,
        "steps": steps,
        "snapshots": extras[0],
        "impacts": extras[1],
        **header,
    }, {
        "results": results,
        "goals": [_goal_json(g) for g in played.goals(None)],
        "verdicts": [
            list(row)
            for row in cursor.execute(
                "SELECT goal_id, game_id, value, held FROM goal_verdicts ORDER BY goal_id, game_id"
            )
        ],
    }


def _result_game(rng: random.Random, game_id: int, start: datetime) -> dict[str, Any]:
    """Une partie synthétique de `result_games` : durée, écart d'or et ids parfois absents."""
    duration = rng.choice([None, 0, 1499, 1500, 1501, 1919, 1920, 1921, rng.randrange(900, 3000)])
    gold = rng.choice([None, -500, -501, 500, 501, 0, rng.randrange(-2000, 2000)])
    return {
        "game_id": game_id,
        "created": start.strftime("%Y-%m-%d %H:%M:%S"),
        "duration_s": duration,
        "win": rng.random() < 0.5,
        "gold_diff_15": gold,
        "champion_id": rng.randrange(1, 10),
        "recommended_champion_id": rng.choice([None, 1, 2, 3]),
        "picked_champion_id": rng.choice([None, 1, 2, 3]),
    }


def _synthetic_results(rng: random.Random, count: int) -> list[dict[str, Any]]:
    """`count` parties dont les pauses valent 20 min, 5400 s pile, 5401 s ou plus d'une demi-journée."""
    games = []
    clock = datetime(2026, 11, 1, 18, 0, 0, tzinfo=timezone.utc)
    for index in range(count):
        game = _result_game(rng, 1000 + index, clock)
        games.append(game)
        end = (game["duration_s"] or 0) + rng.choice([1200, 5400, 5401, 40000, 600])
        clock = datetime.fromtimestamp(clock.timestamp() + end, tz=timezone.utc)
    return games


def _results_outputs(games: list[dict[str, Any]], nows: list[int]) -> dict[str, Any]:
    """Toutes les fonctions de `results.py` sur `games`, pour chaque instant de `nows`."""
    gap = co_results.coaching_config.RESULTS_SESSION_GAP_MIN
    return {
        "sessions": [[g["game_id"] for g in s] for s in co_results.sessions(games, gap)],
        "sessions_30": [[g["game_id"] for g in s] for s in co_results.sessions(games, 30)],
        "current": [
            co_results.current_session(games, datetime.fromtimestamp(n, tz=timezone.utc), gap)
            for n in nows
        ],
        "by_gold": [list(r) for r in co_results.by_gold(games)],
        "by_duration": [list(r) for r in co_results.by_duration(games)],
        "by_session_rank": [list(r) for r in co_results.by_session_rank(games)],
        "adherence": [list(r) for r in co_results.adherence(games)],
    }


def _results_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `results` : voir l'en-tête du fichier."""
    rng = random.Random(COACHING_SEED)
    sets = {
        "random_60": _synthetic_results(rng, 60),
        "random_9": _synthetic_results(rng, 9),
        "one": _synthetic_results(rng, 1),
        "empty": [],
    }
    for name, games in sets.items():
        ends = [
            int(datetime.fromisoformat(g["created"]).replace(tzinfo=timezone.utc).timestamp())
            + (g["duration_s"] or 0)
            for g in games
        ]
        last = ends[-1] if ends else 1_790_000_000
        nows = [last - 600, last, last + 5399, last + 5400, last + 5401, last + 86_400]
        yield {"part": "synthetic", "name": name, "games": games, "nows": nows}, _results_outputs(
            games, nows
        )
    memory, db, analyses, _table = _analyzed_memory(conn)
    played = [(a.game_id, a.champion_id) for a in analyses]
    links = []
    for index, (game_id, champion) in enumerate(played):
        if index % 5 == 4:
            continue  # une partie sur cinq sans prédiction liée
        recommended = rng.choice([None, champion, champion + 1])
        picked = rng.choice([None, champion, champion + 2])
        links.append([game_id, recommended, picked])
    memory.executemany("INSERT INTO predictions VALUES (?, ?, ?)", links)
    memory.commit()
    for queues in ((420, 440), (420,), (450,)):
        rows = CoachingRepository(db).result_games(queues)
        yield {"part": "repo", "queues": list(queues), "predictions": links}, [
            [
                r["game_id"],
                int(datetime.fromisoformat(r["created"]).replace(tzinfo=timezone.utc).timestamp()),
                r["duration_s"],
                r["win"],
                r["gold_diff_15"],
                r["champion_id"],
                r["recommended_champion_id"],
                r["picked_champion_id"],
            ]
            for r in rows
        ]


def _client_home_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `client_home` : voir `client_home.py`."""
    return client_home.cases(
        conn, _FINDINGS_DDL + _GOALS_DDL, _objective_table(), COACHING_SKIP_MODULUS
    )


FORM_SESSION_FILES = (
    "session_ban",
    "session_ban_simultane",
    "session_pick",
    "session_swaps",
    "session_swaps_sent",
)
DRAFT_PARSE_SYNTHETIC = 40
# Cellules dans l'ordre des picks d'une draft classée : bleu 0 ; rouge 5, 6 ; bleu 1, 2 ; rouge 7, 8 ;
# bleu 3, 4 ; rouge 9.
PICK_ORDER_CELLS = (0, 5, 6, 1, 2, 7, 8, 3, 4, 9)
LCU_POSITIONS = {
    "top": "top",
    "jungle": "jungle",
    "middle": "middle",
    "bottom": "bottom",
    "support": "utility",
}


def _regression_sessions() -> list[dict[str, Any]]:
    """Sessions de `tests/regression/test_regression_current_actor_cell_zero.py`, reprises à la main."""

    def session(actions: list[list[dict[str, Any]]], local_cell: int = 0) -> dict[str, Any]:
        return {
            "timer": {"phase": "BAN_PICK"},
            "localPlayerCellId": local_cell,
            "myTeam": [{"cellId": 0}, {"cellId": 1}],
            "theirTeam": [{"cellId": 5}],
            "actions": actions,
        }

    def action(kind: str, cell: int, completed: bool, in_progress: bool) -> dict[str, Any]:
        return {
            "type": kind,
            "actorCellId": cell,
            "completed": completed,
            "isInProgress": in_progress,
        }

    return [
        session(
            [
                [action("pick", 0, False, True)],
                [action("pick", 5, False, False)],
            ]
        ),
        session([[action("ban", 0, False, True)]]),
        session(
            [
                [
                    action("ban", 0, False, True),
                    action("ban", 5, False, True),
                    action("ban", 1, True, False),
                ]
            ]
        ),
        session([]),
        session([[action("pick", 0, False, True)]], local_cell=5),
    ]


def _synthetic_session(
    ally: list[int],
    lanes: list[str],
    enemy: list[int],
    options: dict[str, Any],
) -> dict[str, Any]:
    """Session de champ select d'une draft déroulée jusqu'au `picked`-ième pick.

    `side` : camp du joueur (`blue` : cellules 0 à 4, `red` : 5 à 9) ; `local` : sa place parmi les
    alliés ; `blind` : aucun poste assigné ; `bans` : les 10 bans, posés `ban_stage` d'entre eux
    (les autres en cours) ; `swaps`, `timer` : échanges et minuteur de la session.
    """
    mine = list(range(5)) if options["side"] == "blue" else list(range(5, 10))
    theirs = list(range(5, 10)) if options["side"] == "blue" else list(range(5))
    champion_of = dict(zip(mine, ally)) | dict(zip(theirs, enemy))
    picked = options["picked"]
    locked = set(PICK_ORDER_CELLS[:picked])

    actions: list[list[dict[str, Any]]] = []
    bans = options["bans"]
    if bans:
        ban_cells = list(range(10))
        actions.append(
            [
                {
                    "actorCellId": cell,
                    "championId": ban if i < options["ban_stage"] else 0,
                    "completed": i < options["ban_stage"],
                    "id": i,
                    "isAllyAction": cell in mine,
                    "isInProgress": picked == 0 and i >= options["ban_stage"],
                    "pickTurn": 0,
                    "type": "ban",
                }
                for i, (cell, ban) in enumerate(zip(ban_cells, bans))
            ]
        )
    for index, cell in enumerate(PICK_ORDER_CELLS):
        completed = index < picked
        hovering = index == picked and options["hover"]
        actions.append(
            [
                {
                    "actorCellId": cell,
                    "championId": champion_of[cell] if completed or hovering else 0,
                    "completed": completed,
                    "id": 10 + index,
                    "isAllyAction": cell in mine,
                    "isInProgress": index == picked and options["ban_stage"] >= 10,
                    "pickTurn": 0,
                    "type": "pick",
                }
            ]
        )

    def player(cell: int, lane: str | None) -> dict[str, Any]:
        entry = {
            "cellId": cell,
            "championId": champion_of[cell] if cell in locked else 0,
            "championPickIntent": 0,
            "selectedSkinId": champion_of[cell] * 1000 if cell in locked else 0,
            "assignedPosition": "",
        }
        if lane is not None and not options["blind"]:
            entry["assignedPosition"] = LCU_POSITIONS[lane]
        return entry

    session: dict[str, Any] = {
        "actions": actions,
        "localPlayerCellId": mine[options["local"]],
        "myTeam": [player(cell, lane) for cell, lane in zip(mine, lanes)],
        "theirTeam": [player(cell, None) for cell in theirs],
        "timer": {"phase": "BAN_PICK" if picked < 10 else "FINALIZATION"},
    }
    if options["timer"]:
        session["timer"] |= {"adjustedTimeLeftInPhase": 21500, "totalTimeInPhase": 30000}
    if options["swaps"]:
        session["pickOrderSwaps"] = [{"id": 1, "cellId": mine[1], "state": "AVAILABLE"}]
        session["positionSwaps"] = [{"id": 2, "cellId": mine[3], "state": "SENT"}]
    return session


def _state_json(state: DraftState) -> dict[str, Any]:
    """Tous les champs de `DraftState`, cartes à clés en chaînes, ensembles triés."""

    def keyed(values: dict[Any, Any]) -> dict[str, Any]:
        return {str(key): value for key, value in values.items()}

    def cell(c: Any) -> dict[str, Any]:
        return {
            "cell_id": c.cell_id,
            "champion_id": c.champion_id,
            "hover_id": c.hover_id,
            "position": c.position,
            "skin_id": c.skin_id,
        }

    return {
        "phase": state.phase,
        "ally_picks": state.ally_picks,
        "enemy_picks": state.enemy_picks,
        "ally_bans": state.ally_bans,
        "enemy_bans": state.enemy_bans,
        "current_actor": state.current_actor,
        "acting_cells": sorted(state.acting_cells),
        "local_player_cell_id": state.local_player_cell_id,
        "ally_positions": keyed(state.ally_positions),
        "inferred_roles": keyed(state.inferred_roles),
        "role_confidence": keyed(state.role_confidence),
        "role_source": keyed(state.role_source),
        "remaining_picks": [
            {"is_ally": t.is_ally, "is_local_player": t.is_local_player}
            for t in state.remaining_picks
        ],
        "ally_cells": [cell(c) for c in state.ally_cells],
        "enemy_cells": [cell(c) for c in state.enemy_cells],
        "time_left_ms": state.time_left_ms,
        "time_total_ms": state.time_total_ms,
        "my_ban_id": state.my_ban_id,
        "my_ban_hover_id": state.my_ban_hover_id,
        "pick_order": keyed(state.pick_order),
        "swaps": [
            {"kind": s.kind, "id": s.id, "cell_id": s.cell_id, "state": s.state}
            for s in state.swaps
        ],
    }


def _draft_parse_case(
    parser: DraftStateParser,
    distributions: dict[int, dict[str, float]],
    session: dict[str, Any],
    forced: dict[int, str],
) -> tuple[dict[str, Any], dict[str, Any]]:
    """Entrée et sortie de `parse` et des prédicats de phase sur une session."""
    purged = dict(forced)
    state, player_champion = parser.parse(copy.deepcopy(session), purged, distributions)
    empty = DraftState()
    output = {
        "state": _state_json(state),
        "player_champion": player_champion,
        "forced_roles": {str(k): v for k, v in purged.items()},
        "phases": {
            "is_draft_complete": draft_phases.is_draft_complete(state),
            "is_player_turn": draft_phases.is_player_turn(state),
            "is_ban_phase": draft_phases.is_ban_phase(state),
            "is_player_ban_turn": draft_phases.is_player_ban_turn(state),
            "should_show_bans": draft_phases.should_show_bans(state),
            "has_draft_changed_vs_empty": draft_phases.has_draft_changed(state, empty),
            "enemy_picks_changed_vs_empty": draft_phases.enemy_picks_changed(state, empty),
        },
    }
    return {"session": session, "forced_roles": {str(k): v for k, v in forced.items()}}, output


def _draft_parse_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `draft_parse` : sessions LCU enregistrées, reprises des tests et synthétiques."""
    distributions = _memory_database(conn).get_all_champion_lane_distributions()
    parser = DraftStateParser(
        SimpleNamespace(
            get_assigned_positions=lambda data: LCUClient.get_assigned_positions(None, data)
        ),
        lambda champion_id: champion_id,
    )
    for name in FORM_SESSION_FILES:
        path = PROJECT_ROOT / "tests" / "fixtures" / "lcu_forms" / f"{name}.json"
        yield _draft_parse_case(parser, distributions, json.loads(path.read_text("utf-8")), {})
    for session in _regression_sessions():
        yield _draft_parse_case(parser, distributions, session, {})

    predictions = conn.execute(
        "SELECT ally_champions, ally_lanes, enemy_champions FROM predictions "
        "WHERE ally_lanes IS NOT NULL ORDER BY rowid"
    ).fetchall()
    for i in range(DRAFT_PARSE_SYNTHETIC):
        row = predictions[(i * 11 + 3) % len(predictions)]
        other = predictions[(i * 11 + 4) % len(predictions)]
        ally = [int(c) for c in row[0].split(",")]
        lanes = row[1].split(",")
        enemy = [int(c) for c in row[2].split(",")]
        picked = i % 11
        options = {
            "side": "blue" if (i // 2) % 2 == 0 else "red",
            "local": (i * 3) % 5,
            "picked": picked,
            "blind": i % 7 == 0,
            "hover": i % 3 != 0,
            "bans": (
                ([int(c) for c in other[0].split(",")] + [int(c) for c in other[2].split(",")])
                if i % 5 != 4
                else []
            ),
            "ban_stage": 10 if picked > 0 else (i * 2) % 11,
            "swaps": i % 9 == 0,
            "timer": i % 3 == 0,
        }
        session = _synthetic_session(ally, lanes, enemy, options)
        forced: dict[int, str] = {}
        if i % 4 == 1:
            # Un poste forcé sur un champion de la draft (si un pick est posé) et un autre absent.
            drafted = [
                a["championId"]
                for action_set in session["actions"]
                for a in action_set
                if a["type"] == "pick" and a["completed"]
            ]
            if drafted:
                forced[drafted[0]] = "support"
            forced[999999] = "top"
        yield _draft_parse_case(parser, distributions, session, forced)


DRAFT_RECOMMEND_PREFIXES = range(11)  # picks verrouillés : de 0 à 10
DRAFT_CRAWL_GAMES = 219  # drafts du crawl dans `draft_recommend` (tâche 348)
POOL_LANE_KEYS = {
    "top": "top",
    "jungle": "jungle",
    "middle": "mid",
    "bottom": "adc",
    "support": "support",
}


class _RecommendEnv:
    """Ce que partagent les drafts de `draft_recommend` : base, évaluateur, popularité, noms."""

    def __init__(self, conn: sqlite3.Connection) -> None:
        self.db = _memory_database(conn)
        self.evaluator, self.ks = _evaluator(self.db)
        self.distributions = self.db.get_all_champion_lane_distributions()
        self.names = self.db.get_all_champion_names()  # id -> nom
        self.ids = {name: champion_id for champion_id, name in self.names.items()}
        self.canonical = {name.lower(): name for name in self.names.values()}
        self.popularity = exposure.lane_popularity(self.db)
        self.candidates = CandidatePool(self.db, draft_config.SEARCH_TOP_N)
        self.cache = MatchupCache(self.db)
        self.parser = DraftStateParser(
            SimpleNamespace(
                get_assigned_positions=lambda data: LCUClient.get_assigned_positions(None, data)
            ),
            lambda champion_id: champion_id,
        )

    def pool_names(self, names: list[str]) -> list[str]:
        """Noms de la base d'un pool ; un nom que la base ne connaît pas est écarté."""
        return [self.canonical[n.lower()] for n in names if n.lower() in self.canonical]

    def monitor(
        self, pool: list[str], strategy: strategy_module.Strategy, term: mastery.MasteryTerm
    ) -> SimpleNamespace:
        """Le moniteur minimal que lit `DraftRecommender._provide` (jamais `src/`)."""
        search_evaluator = (
            self.evaluator
            if strategy.is_calibrated
            else strategy_module.WeightedEvaluator(self.evaluator, strategy)
        )
        return SimpleNamespace(
            verbose=False,
            current_pool=pool,
            assistant=SimpleNamespace(get_matchups_for_draft=self.cache.get_matchups_for_draft),
            _get_display_name=lambda champion_id: self.names.get(
                champion_id, f"Champion{champion_id}"
            ),
            champion_id_to_name=self.names,
            evaluator=self.evaluator,
            search=DraftSearch(search_evaluator, self.candidates),
            mastery=term,
            strategy=strategy,
            lane_popularity=lambda: self.popularity,
            auto_hover=False,
            auto_ban_hover=False,
            last_recommendation=None,
            adherence=None,
            _is_ban_phase=draft_phases.is_ban_phase,
        )


def _recommend_session(draft: dict[str, Any], picked: int) -> dict[str, Any]:
    """Session LCU lue par `DraftStateParser` : la draft déroulée jusqu'au `picked`-ième pick.

    Réduite aux champs que lit le parseur. `draft` : `ally`, `lanes`, `enemy` (identifiants),
    `side` (`blue` : cellules 0 à 4), `local` (rang parmi les alliés), `bans` (identifiants, vide
    ou 10 bans posés).
    """
    blue = draft["side"] == "blue"
    mine = list(range(5)) if blue else list(range(5, 10))
    theirs = list(range(5, 10)) if blue else list(range(5))
    champion_of = dict(zip(mine, draft["ally"])) | dict(zip(theirs, draft["enemy"]))
    locked = set(PICK_ORDER_CELLS[:picked])
    actions: list[list[dict[str, Any]]] = []
    if draft["bans"]:
        actions.append(
            [
                {"actorCellId": cell, "championId": ban, "completed": True, "type": "ban"}
                for cell, ban in zip(range(10), draft["bans"])
            ]
        )
    for index, cell in enumerate(PICK_ORDER_CELLS):
        done = index < picked
        action = {
            "actorCellId": cell,
            "championId": champion_of[cell] if done else 0,
            "completed": done,
            "type": "pick",
        }
        if index == picked:
            action["isInProgress"] = True
        actions.append([action])

    def player(cell: int, lane: str | None) -> dict[str, Any]:
        entry: dict[str, Any] = {
            "cellId": cell,
            "championId": champion_of[cell] if cell in locked else 0,
        }
        if lane is not None:
            entry["assignedPosition"] = LCU_POSITIONS[lane]
        return entry

    return {
        "actions": actions,
        "localPlayerCellId": mine[draft["local"]],
        "myTeam": [player(cell, lane) for cell, lane in zip(mine, draft["lanes"])],
        "theirTeam": [player(cell, None) for cell in theirs],
        "timer": {"phase": "BAN_PICK" if picked < 10 else "FINALIZATION"},
    }


def _recommendation_json(analysis: Analysis, ids: dict[str, int]) -> dict[str, Any]:
    """`Analysis` en JSON : champions en identifiants, cartes à clés en chaînes."""

    def placed(value: Any) -> Any:
        return None if value is None else [ids[value[0]], value[1]]

    return {
        "player_lane": analysis.player_lane,
        "direct_counter": None if analysis.direct_counter is None else ids[analysis.direct_counter],
        "results": [
            {
                "champion": ids[r.champion],
                "lane": r.lane,
                "win_probability": r.win_probability,
                "reply": placed(r.reply),
                "personal_points": r.personal_points,
                "score": r.score,
            }
            for r in analysis.results
        ],
        "parts": {str(ids[name]): terms for name, terms in analysis.parts.items()},
        "exposure": (
            None
            if analysis.exposure is None
            else {str(ids[name]): list(pair) for name, pair in analysis.exposure.items()}
        ),
        "games_by_champion": {str(ids[n]): g for n, g in analysis.games_by_champion.items()},
        "skipped": [[ids[name], games] for name, games in analysis.skipped],
        "base_probability": analysis.base_probability,
    }


def _draft_recommend_case(
    env: _RecommendEnv, draft: dict[str, Any]
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    """Entrée et sortie d'une draft déroulée pick par pick.

    `draft` : `ally`, `lanes`, `enemy`, `side`, `local`, `bans` (identifiants), `pool` (noms de la
    base, dans l'ordre), `strategy` (nom ; inconnu : stratégie par défaut), `mastery_games`
    (`[nom, points]`). C'est la description qu'un autre corpus (le crawl, tâche 348) fournit.
    """
    strategy = strategy_module.find_strategy(draft["strategy"], ())
    term = mastery.MasteryTerm(
        mastery.masteries(
            [(name, points) for name, points in draft["mastery_games"]],
            analysis_config.MASTERY_K,
        )
    )
    recommender = DraftRecommender(env.monitor(draft["pool"], strategy, term))
    sessions = []
    outputs = []
    for picked in DRAFT_RECOMMEND_PREFIXES:
        session = _recommend_session(draft, picked)
        state, _ = env.parser.parse(copy.deepcopy(session), {}, env.distributions)
        if not any(turn.is_local_player for turn in state.remaining_picks):
            continue  # mon pick est joué : plus rien à classer, et le corpus resterait trop gros
        sessions.append(session)
        analysis = Analysis()
        _silently(recommender._provide, state, analysis)
        outputs.append(_recommendation_json(analysis, env.ids))
    case_input = {
        **env.ks,
        "pool": [env.ids[name] for name in draft["pool"]],
        "strategy": strategy.name,
        "mastery_games": draft["mastery_games"],
        "sessions": sessions,
    }
    return case_input, outputs


def _mastery_games(rng: random.Random, pool: list[str]) -> list[list[Any]]:
    """Ma maîtrise simulée : la moitié du pool, 3 à 15 parties de points dans [-30, 30]."""
    games = []
    for name in rng.sample(pool, len(pool) // 2):
        games += [[name, rng.uniform(-30, 30)] for _ in range(rng.randint(3, 15))]
    return games


def _draft_recommend_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `draft_recommend` : les prédictions complètes de `parity.db`, déroulées pick par pick."""
    env = _RecommendEnv(conn)
    named = _named_pools(env.db)
    rows = conn.execute(
        "SELECT rowid, ally_champions, ally_lanes, enemy_champions, strategy, picked_champion_id "
        "FROM predictions ORDER BY rowid"
    ).fetchall()
    for rowid, ally_csv, lanes_csv, enemy_csv, strategy_name, picked in rows:
        ally = [int(c) for c in (ally_csv or "").split(",") if c]
        enemy = [int(c) for c in (enemy_csv or "").split(",") if c]
        lanes = [lane for lane in (lanes_csv or "").split(",") if lane]
        if len(ally) != 5 or len(enemy) != 5 or len(set(lanes)) != 5 or set(lanes) - set(LANES):
            continue
        if picked in ally:
            local = ally.index(picked)
        else:
            local = lanes.index("top")
        local_lane = lanes[local]
        pool = next((p for p, lane in named if lane == local_lane), None)
        if pool is None:
            pool = env.pool_names(CHAMPIONS_BY_ROLE[POOL_LANE_KEYS[local_lane]])
        draft = {
            "ally": ally,
            "lanes": lanes,
            "enemy": enemy,
            "side": "blue" if rowid % 2 == 0 else "red",
            "local": local,
            "bans": [],
            "pool": pool,
            "strategy": strategy_name or None,
            "mastery_games": _mastery_games(random.Random(rowid), pool),
        }
        yield _draft_recommend_case(env, draft)

    yield from _crawl_recommend_cases(env, named)


def _crawl_drafts(env: _RecommendEnv) -> Iterable[dict[str, Any]]:
    """Les `DRAFT_CRAWL_GAMES` premières parties de `crawl_parity.db` (par `game_id`) qui ont 10
    participants et 5 postes distincts par équipe, décrites comme une draft de `parity.db`.

    Le rang `i` donne le côté (bleu si pair), la stratégie (les stratégies système tour à tour) et
    le poste du joueur local (`i` modulo 5 : un joueur au poste `top` joue le premier pick et n'a
    rien à anticiper). Les bans sont ceux du JSON brut, sans les `-1` (pas de ban).
    """
    rank = 0
    for game_id, data in _crawl_games().items():
        game = data["game"]
        participants = game["participants"]
        roles = co_metrics.participant_roles(game)
        by_team: dict[int, dict[str, int]] = {100: {}, 200: {}}
        for p in participants:
            by_team.setdefault(p["teamId"], {})[roles[p["participantId"]]] = p["championId"]
        if len(participants) != 10 or any(set(team) != set(LANES) for team in by_team.values()):
            continue
        if any(p["championId"] not in env.names for p in participants):
            continue
        blue = rank % 2 == 0
        ally, enemy = by_team[100 if blue else 200], by_team[200 if blue else 100]
        yield {
            "game_id": game_id,
            "ally": [ally[lane] for lane in LANES],
            "lanes": list(LANES),
            "enemy": [enemy[lane] for lane in LANES],
            "side": "blue" if blue else "red",
            "local": rank % len(LANES),
            "bans": [
                ban["championId"]
                for team in sorted(game["teams"], key=lambda t: t["teamId"])
                for ban in team.get("bans") or []
                if ban["championId"] > 0
            ],
            "strategy": strategy_module.SYSTEM_STRATEGIES[
                rank % len(strategy_module.SYSTEM_STRATEGIES)
            ].name,
        }
        rank += 1
        if rank == DRAFT_CRAWL_GAMES:
            return


def _crawl_recommend_cases(
    env: _RecommendEnv, named: list[tuple[list[str], str | None]]
) -> Iterable[tuple[Any, ...]]:
    """Cas `crawl_NNN` de `draft_recommend` : les drafts de `crawl_parity.db` (tâche 348)."""
    for draft in _crawl_drafts(env):
        game_id = draft.pop("game_id")
        local_lane = draft["lanes"][draft["local"]]
        pool = next((p for p, lane in named if lane == local_lane), None)
        if pool is None:
            pool = env.pool_names(CHAMPIONS_BY_ROLE[POOL_LANE_KEYS[local_lane]])
        draft["pool"] = pool
        draft["mastery_games"] = _mastery_games(random.Random(game_id), pool)
        case_input, output = _draft_recommend_case(env, draft)
        yield case_input, output, TOLERANCE, "crawl_"


def _blind_pick_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `blind_pick` : le champion survolé à l'entrée en champ select, par pool et stratégie."""
    env = _RecommendEnv(conn)
    pools = [(pool, lane) for pool, lane in _named_pools(env.db) if pool]
    pools += [
        (env.pool_names(CHAMPIONS_BY_ROLE[POOL_LANE_KEYS[lane]])[:12], lane) for lane in LANES
    ]
    pools += [(pool, None) for pool, _ in pools[:2]]  # pool sans rôle, file sans poste
    pools.append((pools[0][0], "support"))  # presque aucun champion exploitable : repli
    for rank, (pool, lane) in enumerate(pools):
        for strategy in strategy_module.SYSTEM_STRATEGIES:
            games = _mastery_games(random.Random(rank), pool)
            term = mastery.MasteryTerm(
                mastery.masteries(
                    [(name, points) for name, points in games], analysis_config.MASTERY_K
                )
            )
            hover = HoverAutomation(env.monitor(pool, strategy, term))
            hover.m.assistant.db = env.db
            hover.m.pool_lane = lane
            picks = []
            for with_bans in (False, True):
                # Le n° 1 sans ban est banni au second tour : seule la règle D lit les bans.
                banned = [env.ids[picks[0]]] if with_bans else []
                hover.m.last_draft_state = DraftState(ally_bans=banned)
                best, _ = _silently(hover.get_best_champion_from_pool)
                picks.append(best)
            case_input = {
                **env.ks,
                "pool": [env.ids[name] for name in pool],
                "lane": lane,
                "strategy": strategy.name,
                "mastery_games": games,
            }
            yield case_input, [env.ids[name] for name in picks]


def _bans_state(spec: dict[str, Any]) -> DraftState:
    """`DraftState` des cas de `draft_bans` : picks, bans (identifiants) et postes assignés."""
    return DraftState(
        ally_picks=list(spec["ally_picks"]),
        enemy_picks=list(spec["enemy_picks"]),
        ally_bans=list(spec["ally_bans"]),
        enemy_bans=list(spec["enemy_bans"]),
        ally_positions={int(cell): lane for cell, lane in spec["ally_positions"].items()},
        local_player_cell_id=spec["local_cell"],
    )


def _threat_json(row: tuple[Any, ...], ids: dict[str, int]) -> list[Any]:
    """Une ligne de menace `(ennemi, menace, valeur, réponse, matchups)` en identifiants."""
    return [ids[row[0]], row[1], row[2], ids[row[3]], row[4]]


def _draft_bans_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `draft_bans` : le conseil de ban d'un moniteur minimal, cache présent ou non."""
    db = _memory_database(conn)
    ks = _evaluator(db)[1]
    ids = {name: champion_id for champion_id, name in db.get_all_champion_names().items()}
    lower_ids = {name.lower(): champion_id for name, champion_id in ids.items()}
    recommender = BanRecommender(db)
    _silently(db.init_pool_ban_recommendations_table)  # la copie mémoire, jamais parity.db
    empty = {
        "ally_picks": [],
        "enemy_picks": [],
        "ally_bans": [],
        "enemy_bans": [],
        "ally_positions": {},
        "local_cell": None,
    }

    def case(
        pool: list[str],
        pool_name: str | None,
        pool_lane: str | None,
        declared: str | None,
        spec: dict[str, Any],
        limit: int,
    ) -> tuple[Any, ...]:
        monitor = SimpleNamespace(
            verbose=False,
            pool_name=pool_name,
            pool_lane=pool_lane,
            pool_declared_lane=declared,
            current_pool=pool,
            last_draft_state=None,
            assistant=SimpleNamespace(
                db=db, get_ban_recommendations=recommender.get_ban_recommendations
            ),
            _get_display_name=lambda champion_id: db.get_all_champion_names().get(
                champion_id, f"Champion{champion_id}"
            ),
        )
        advisor = BanAdvisor(monitor)
        state = _bans_state(spec)
        cached = (
            [_threat_json(row, ids) for row in db.get_pool_ban_recommendations(pool_name, 15)]
            if pool_name
            else []
        )
        lane, _ = _silently(advisor._ban_lane, state)
        recommendations, _ = _silently(advisor._recommendations, state)
        (advice, gains), _ = _silently(advisor.advice, state, limit, lower_ids)
        case_input = {
            **ks,
            "pool": [ids[name] for name in pool],
            "pool_lane": pool_lane,
            "declared_lane": declared,
            "has_pool_name": bool(pool_name),
            "cached": cached,
            "state": spec,
            "limit": limit,
        }
        output = {
            "ban_lane": lane,
            "recommendations": [_threat_json(row, ids) for row in recommendations],
            "advice": [
                [
                    item.champion_id,
                    item.gain,
                    ids[item.best_response],
                    item.best_response_value,
                    item.matchups,
                ]
                for item in advice
            ],
            "gains": {str(champion_id): gain for champion_id, gain in gains.items()},
        }
        return case_input, output

    for index, (pool, lane) in enumerate(_named_pools(db)):
        name = f"pool-{index}"
        # Comme `precalculate_pool_bans`, avec l'ordre de départage des égalités de la décision 5.
        threats = sorted(
            recommender._rank_threats(pool, lane), key=lambda row: (-row[1], row[0].casefold())
        )
        db.save_pool_ban_recommendations(name, threats)
        top = [ids[row[0]] for row in threats[:15]]
        other = next(candidate for candidate in LANES if candidate != lane)
        bans = {**empty, "ally_bans": top[:1], "enemy_bans": top[1:2], "ally_picks": top[2:3]}
        exhausted = {**empty, "ally_bans": top[:8], "enemy_bans": top[8:15]}
        position = {**empty, "ally_positions": {"2": lane}, "local_cell": 2}
        yield case(pool, name, lane, lane, empty, 3)
        yield case(pool, name, lane, lane, bans, 4)
        yield case(pool, name, lane, lane, exhausted, 3)
        yield case(pool, name, other, lane, bans, 3)
        yield case(pool, None, lane, lane, bans, 4)
        yield case(pool, None, None, None, position, 3)
        yield case(pool, name, None, None, bans, 4)
        yield case(pool, "absent-pool", lane, lane, bans, 3)
    yield case([], None, "top", "top", empty, 3)


FINAL_ANALYSIS_DRAFTS = 24  # drafts de `parity.db` analysées (une toutes les `step`)
FINAL_ANALYSIS_PARTIAL_EVERY = 8  # une analyse sur 8 porte sur une draft à 6 picks
FINAL_REALITY_CASES = 24
FINAL_OUTCOME_CASES = 8
FINAL_POSITION_OF = {lane: position for position, lane in co_metrics.EOG_POSITIONS.items()}
FINAL_DUEL_POINTS = [
    None, 0.0, -0.0, 0.04, -0.04, 0.99, 1.0, -1.0, 1.0001, 1.5, 2.0, -2.0, 2.5, 3.0, -3.0,
    12.34, -57.8, 0.95, 49.96,
]  # fmt: skip
FINAL_DIFFS = [
    -80.0, -10.0, -5.01, -5.0, -4.99, -2.51, -2.5, -2.49, -0.001, -0.0, 0.0, 0.004, 2.49, 2.5,
    4.99, 5.0, 7.777, 100.0,
]  # fmt: skip
FINAL_TRIGGER_COUNTS = (0, 10, 29, 30, 31, 49, 50, 51, 69, 70, 71, 100, 130)
FINAL_VERSIONS = [
    "spec43-v1", "spec13-v1+cal1", "spec43-v1+cal9", "+cal3", "x+cal", "x+cal1+cal2", "", "v+cal01",
    "a+cal1b", "spec43-v1+cal19",
]  # fmt: skip
FINAL_CREATED = [
    "2026-12-01 20:00:00", "2026-1-5 3:4:5", "2024-02-29 23:59:59", "2023-02-29 12:00:00",
    "2026-02-30 10:00:00", "2026-13-01 10:00:00", "2026-00-10 10:00:00", "2026-12-00 10:00:00",
    "2026-12-01T10:00:00", "2026-12-01  10:00:00", " 2026-12-01 10:00:00", "2026-12-01 10:00:00 ",
    "2026-12-01 24:00:00", "2026-12-01 10:60:00", "2026-12-01 10:00:60", "2026-12-01 10:00:59",
    "0000-12-01 10:00:00", "0001-01-01 00:00:00", "9999-12-31 23:59:59", "26-12-01 10:00:00",
    "20260-12-01 10:00:00", "2026-12-01", "2026-12-01 10:00", "2026-12-01 10:00:00:00",
    "2026/12/01 10:00:00", "1970-01-01 00:00:00", "", None,
]  # fmt: skip
FINAL_CALIBRATION_SYNTHETIC = ((300, 0.5), (300, 1.0), (300, 1.6), (150, 0.0))  # (lignes, échelle)


def _prediction_drafts(env: _RecommendEnv, conn: sqlite3.Connection) -> Iterable[dict[str, Any]]:
    """Les prédictions complètes de `parity.db` comme drafts de `_recommend_session`.

    Mêmes filtres et mêmes règles de côté et de joueur local que `_draft_recommend_probe` ; sans pool
    ni maîtrise, que l'appelant choisit.
    """
    rows = conn.execute(
        "SELECT rowid, ally_champions, ally_lanes, enemy_champions, picked_champion_id "
        "FROM predictions ORDER BY rowid"
    ).fetchall()
    for rowid, ally_csv, lanes_csv, enemy_csv, picked in rows:
        ally = [int(c) for c in (ally_csv or "").split(",") if c]
        enemy = [int(c) for c in (enemy_csv or "").split(",") if c]
        lanes = [lane for lane in (lanes_csv or "").split(",") if lane]
        if len(ally) != 5 or len(enemy) != 5 or len(set(lanes)) != 5 or set(lanes) - set(LANES):
            continue
        if any(champion not in env.names for champion in ally + enemy):
            continue
        local = ally.index(picked) if picked in ally else lanes.index("top")
        yield {
            "rowid": rowid,
            "ally": ally,
            "lanes": lanes,
            "enemy": enemy,
            "side": "blue" if rowid % 2 == 0 else "red",
            "local": local,
            "bans": [],
        }


def _final_indices(rng: random.Random, champions: list[int]) -> dict[str, Any]:
    """Indices de poste synthétiques : un effet par champion et poste (15 % absents), un gain par
    poste et indice dont certains sous `LANE_INDEX_MIN_GAIN`."""
    metrics = lane_indices.METRICS
    return {
        "games": {lane: 1000 for lane in LANES},
        "gain": {lane: {m: rng.choice([0.0, 0.005, 0.02, 0.1]) for m in metrics} for lane in LANES},
        "effects": {
            lane: {
                str(champion): {m: [rng.uniform(-8, 8), rng.randint(1, 900)] for m in metrics}
                for champion in champions
                if rng.random() > 0.15
            }
            for lane in LANES
        },
    }


def _final_lanes(
    rng: random.Random, state: DraftState, variant: int, enemy: list[int]
) -> dict[int, str]:
    """Postes passés à l'analyse : ceux de la draft, puis une variante (écart de SPEC-27, lane
    absente, deux ennemis sur la même lane, aucune lane)."""
    lanes = dict(state.inferred_roles)
    mode = variant % 6
    allies = [c for c in lanes if c not in enemy]
    if mode == 1 and len(allies) >= 2:
        first, second = rng.sample(allies, 2)
        lanes[first], lanes[second] = lanes[second], lanes[first]
    elif mode == 2:
        for champion in (rng.choice(allies or list(lanes)), rng.choice(enemy)):
            lanes.pop(champion, None)
    elif mode == 3 and len(enemy) >= 2 and enemy[0] in lanes:
        lanes[enemy[1]] = lanes[enemy[0]]
    elif mode == 4:
        lanes = {}
    return lanes


def _final_analysis_case(
    env: _RecommendEnv, draft: dict[str, Any], variant: int
) -> tuple[dict[str, Any], dict[str, Any]]:
    """Une analyse de fin de draft : `build_final_analysis` d'un moniteur minimal, ses lectures
    externes (fiche, duel, indices, build) remplacées par des valeurs fixées dans l'entrée."""
    rng = random.Random(draft["rowid"] * 100 + variant)
    picked = 6 if variant % FINAL_ANALYSIS_PARTIAL_EVERY == FINAL_ANALYSIS_PARTIAL_EVERY - 1 else 10
    if variant % 5 == 4:
        draft = {**draft, "lanes": [*draft["lanes"]]}
        draft["lanes"][draft["local"]] = None  # poste du joueur local non assigné par la file
    session = _recommend_session(draft, picked)
    state, _ = env.parser.parse(copy.deepcopy(session), {}, env.distributions)
    lanes = _final_lanes(rng, state, variant, state.enemy_picks)
    champions = [*state.ally_picks, *state.enemy_picks]

    extras = variant % 4  # 0 rien, 1 fiche, 2 indices et duel, 3 tout
    indices = _final_indices(rng, champions) if extras >= 2 else {}
    # La build écrite : absente, un objet, un autre type (ignoré), un objet.
    loadouts = [None, {"champion_id": 1, "state": "written"}, [], {"champion_id": 2, "manual": 1}]
    loadout = loadouts[extras]
    fallback = rng.choice([None, *LANES]) if variant % 3 == 0 else None
    mine_name = env.names[draft["ally"][draft["local"]]]
    pool_names = env.pool_names(CHAMPIONS_BY_ROLE[POOL_LANE_KEYS[LANES[variant % 5]]])
    games = _mastery_games(rng, pool_names)
    if variant % 2 == 0:  # ma maîtrise du champion que je joue, sinon sa maîtrise est nulle
        games += [[mine_name, rng.uniform(-30, 30)] for _ in range(rng.randint(3, 15))]
    term = mastery.MasteryTerm(
        mastery.masteries([(n, p) for n, p in games], analysis_config.MASTERY_K)
    )

    captured: dict[str, Any] = {}

    def resolve(_conn, champion: int, role: str, opponent: int | None) -> GamePlan | None:
        if extras not in (1, 3):
            return None
        plan = GamePlan(
            champion=champion,
            role=role,
            opponent=opponent or 0,
            identity="Assassin",
            prio_1="moi",
            wave_plan="freeze",
            threats="Gank" if opponent else None,
            inherited=frozenset({"threats", "wave_plan"}) if opponent else frozenset(),
        )
        captured["fiche"] = {**asdict(plan), "inherited": sorted(plan.inherited)}
        return plan

    def duel_of(names: dict[str, str], _mine: int, _lane: str, opponent: int | None):
        if not opponent or extras < 2:
            return None
        captured["duel"] = {"opponent": names[str(opponent)], "games": 321, "win_rate": 0.53}
        return captured["duel"]

    connection = sqlite3.connect(":memory:")
    monitor = SimpleNamespace(
        verbose=False,
        _get_display_name=lambda champion_id: env.names.get(champion_id, f"Champion{champion_id}"),
        evaluator=env.evaluator,
        mastery=term,
        assistant=SimpleNamespace(
            get_matchups_for_draft=env.cache.get_matchups_for_draft,
            db=SimpleNamespace(connection=connection),
        ),
        last_draft_state=state,
        loadout=SimpleNamespace(state=lambda with_duel=False: loadout),
        hover=SimpleNamespace(_resolve_player_lane=lambda: fallback),
    )
    with (
        mock.patch.object(final_analysis, "resolve", resolve),
        mock.patch.object(final_analysis, "load_indices", lambda _conn: indices),
        mock.patch.object(final_analysis, "_duel_of", duel_of),
    ):
        analysis = final_analysis.build_final_analysis(
            monitor, state.ally_picks, state.enemy_picks, lanes
        )
    connection.close()
    allies = [(env.names[c], lanes.get(c)) for c in state.ally_picks]
    enemies = [(env.names[c], lanes.get(c)) for c in state.enemy_picks]
    case_input = {
        "kind": "analysis",
        "part": "draft",
        **env.ks,
        "session": session,
        "mastery_games": games,
        "lanes": {str(champion): lane for champion, lane in lanes.items()},
        "fallback_lane": fallback,
        "fiche": captured.get("fiche"),
        "duel": captured.get("duel"),
        "indices": indices,
        "loadout": loadout,
    }
    output = {
        "analysis": asdict(analysis),
        "duel_cells": [final_analysis.duel_cell(line.duel) for line in analysis.lines],
        "evaluation_line": final_analysis.evaluation_of(analysis.draft_diff)[1],
        "face_offs": [list(row) for row in final_analysis.face_offs(allies, enemies)],
    }
    return case_input, output


def _final_face_offs_case(rng: random.Random) -> tuple[dict[str, Any], dict[str, Any]]:
    """`face_offs` sur des équipes de 0 à 5 champions, lanes tirées avec doublons et absences."""
    teams = []
    for _ in range(40):
        size = rng.randint(0, 5)
        teams.append(
            {
                "allies": [rng.choice([None, *LANES, *LANES]) for _ in range(rng.randint(0, 5))],
                "enemies": [rng.choice([None, *LANES, *LANES]) for _ in range(size)],
            }
        )
    teams.append({"allies": list(LANES), "enemies": list(LANES)})
    teams.append({"allies": list(LANES), "enemies": list(reversed(LANES))})
    rows = [
        [
            list(row)
            for row in final_analysis.face_offs(
                [(f"a{i}", lane) for i, lane in enumerate(team["allies"])],
                [(f"e{i}", lane) for i, lane in enumerate(team["enemies"])],
            )
        ]
        for team in teams
    ]
    return {"kind": "analysis", "part": "face_offs", "teams": teams}, {"face_offs": rows}


def _final_analysis_cases(
    env: _RecommendEnv, conn: sqlite3.Connection
) -> Iterable[tuple[Any, ...]]:
    """Cas `analysis_` : l'analyse de drafts de `parity.db`, `duel_cell`/`evaluation_of` sur des
    valeurs limites et `face_offs` sur des équipes tirées."""
    drafts = list(_prediction_drafts(env, conn))
    step = len(drafts) // FINAL_ANALYSIS_DRAFTS
    for variant in range(FINAL_ANALYSIS_DRAFTS):
        case_input, output = _final_analysis_case(env, drafts[variant * step], variant)
        yield case_input, output, TOLERANCE, "analysis_"
    format_input = {
        "kind": "analysis",
        "part": "format",
        "points": FINAL_DUEL_POINTS,
        "diffs": FINAL_DIFFS,
    }
    format_output = {
        "duel_cells": [final_analysis.duel_cell(points) for points in FINAL_DUEL_POINTS],
        "evaluations": [list(final_analysis.evaluation_of(diff)) for diff in FINAL_DIFFS],
    }
    yield format_input, format_output, TOLERANCE, "analysis_"
    face_input, face_output = _final_face_offs_case(random.Random(0))
    yield face_input, face_output, TOLERANCE, "analysis_"


def _roster_entry(name: str, team: str, position: str) -> dict[str, str]:
    """Un joueur du relevé de la Live Client API : nom brut sans ponctuation, comme Riot."""
    return {
        "champion": name,
        "raw": re.sub(r"[^A-Za-z0-9]", "", name),
        "team": team,
        "position": position,
    }


def _final_reality_case(env: _RecommendEnv, draft: dict[str, Any], scenario: int):
    """Un relevé de poste en partie, la draft prédite et une des dix dégradations du relevé."""
    rng = random.Random(draft["rowid"] * 10 + scenario)
    real_enemy = rng.sample(list(co_metrics.EOG_POSITIONS), 5)
    roster = [
        _roster_entry(env.names[c], "ORDER", FINAL_POSITION_OF[lane])
        for c, lane in zip(draft["ally"], draft["lanes"])
    ] + [
        _roster_entry(env.names[c], "CHAOS", position)
        for c, position in zip(draft["enemy"], real_enemy)
    ]
    picks = [*draft["ally"], *draft["enemy"]]
    names = [[c, env.names[c]] for c in picks]
    predicted = [
        [c, lane]
        for c, lane in zip(picks, [*draft["lanes"], *map(co_metrics.EOG_POSITIONS.get, real_enemy)])
    ]
    if scenario == 1:  # deux ennemis prédits à la place l'un de l'autre
        predicted[5][1], predicted[6][1] = predicted[6][1], predicted[5][1]
    elif scenario == 2:  # un allié absent du relevé : son équipe n'est plus lue
        roster[2] = _roster_entry("Zzz", "ORDER", roster[2]["position"])
    elif scenario == 3:  # un nom présent deux fois : jamais deviné
        roster[7]["raw"] = roster[6]["raw"]
        roster[7]["champion"] = roster[6]["champion"]
    elif scenario == 4:  # un poste vide : l'équipe n'est plus lue
        roster[1]["position"] = ""
    elif scenario == 5:  # deux ennemis au même poste
        roster[8]["position"] = roster[9]["position"]
    elif scenario == 6:  # neuf joueurs seulement
        roster.pop(7)
    elif scenario == 7:  # nom brut vide : le nom du champion prend le relais
        roster[0]["raw"] = ""
    elif scenario == 8:  # nom brut sans rapport avec la draft (Wukong / MonkeyKing)
        roster[5]["raw"] = "MonkeyKing"
    elif scenario == 9:  # ponctuation du nom, nom vide, prédictions partielles
        roster[6] = _roster_entry("Kai'Sa", "CHAOS", roster[6]["position"])
        names[6][1] = "Kai'Sa"
        names[1][1] = ""
        predicted = predicted[1:4] + predicted[5:]
    resolved = reality_check.resolve_champions(roster, {c: name for c, name in names})
    real = reality_check.real_lanes(resolved)
    comparison = reality_check.compare({c: lane for c, lane in predicted}, real)
    case_input = {"kind": "reality", "roster": roster, "names": names, "predicted": predicted}
    output = {
        "resolved": {str(c): entry for c, entry in resolved.items()},
        "real": {str(c): lane for c, lane in real.items()},
        "comparison": comparison,
    }
    return case_input, output


def _final_pending(drafts: list[dict[str, Any]], base: datetime) -> list[dict[str, Any]]:
    """Prédictions en attente : créées à des instants variés, dont une sans date et une illisible."""
    created = [
        base.strftime("%Y-%m-%d %H:%M:%S"),
        (base + timedelta(seconds=60)).strftime("%Y-%m-%d %H:%M:%S"),
        (base - timedelta(hours=2)).strftime("%Y-%m-%d %H:%M:%S"),
        None,
        "pas une date",
    ]
    return [
        {
            "id": 100 + index,
            "created_utc": text,
            "ally_champions": drafts[index % len(drafts)]["ally"],
            "enemy_champions": drafts[index % len(drafts)]["enemy"],
        }
        for index, text in enumerate(created)
    ]


def _final_participants(draft: dict[str, Any], scenario: int) -> list[list[Any]]:
    """Équipes d'une partie (ordre du client) : la draft, dégradée selon le scénario."""
    ally, enemy = list(draft["ally"]), list(draft["enemy"])
    if scenario == 1:  # le joueur est dans l'équipe 200
        return [[100, enemy], [200, ally]]
    if scenario == 2:  # un champion remplacé de chaque côté : 4 sur 5, accepté
        return [[100, [*ally[:4], 99999]], [200, [*enemy[:4], 99998]]]
    if scenario == 3:  # trois alliés en commun seulement : refusé
        return [[100, [*ally[:3], 99999, 99997]], [200, enemy]]
    if scenario == 4:  # détail indisponible
        return []
    if scenario == 5:  # une seule équipe
        return [[100, ally]]
    if scenario == 6:  # trois équipes : la première autre que la sienne est la 300
        return [[300, enemy], [100, ally], [200, [99999] * 5]]
    return [[100, ally], [200, enemy]]


def _final_outcome_case(drafts: list[dict[str, Any]], index: int):
    """Un lot de prédictions en attente et de parties : paires temporelles, tri, confirmations."""
    rng = random.Random(index)
    base = datetime(2026, 12, 1, 20, 0, 0, tzinfo=timezone.utc)
    pool = [drafts[(index * 5 + k) % len(drafts)] for k in range(5)]
    pending = _final_pending(pool, base)
    start_ms = int(base.timestamp()) * 1000
    offsets_ms = [
        -5_000, 0, 1, 3_600_000, 21_599_999, 21_600_000, 30_000_000, 61_000, 90_000, None,
    ]  # fmt: skip
    matches = [
        {
            "game_id": 900 + k,
            "game_creation_ms": None if offset is None else start_ms + offset,
            "team_id": None if (k + index) % 9 == 8 else (200 if k % 4 == 1 else 100),
            "win": rng.random() < 0.5,
        }
        for k, offset in enumerate(offsets_ms)
    ]
    participants = {
        match["game_id"]: _final_participants(pool[0], (k + index) % 8)
        for k, match in enumerate(matches)
    }
    tracker = outcome_tracker.OutcomeTracker(None)
    pairs = tracker._temporal_candidates(pending, matches)
    ordered = sorted(pairs, key=lambda pair: pair[2])
    confirms = [
        tracker._composition_confirms(
            prediction,
            match,
            {team: champions for team, champions in participants[match["game_id"]]},
        )
        for prediction, match, _ in ordered
    ]

    def ids(rows: list[tuple[Any, ...]]) -> list[list[Any]]:
        return [[p["id"], m["game_id"], delta] for p, m, delta in rows]

    case_input = {
        "kind": "outcome",
        "part": "match",
        "pending": pending,
        "matches": matches,
        "participants": [[game_id, teams] for game_id, teams in participants.items()],
    }
    return case_input, {"pairs": ids(pairs), "sorted": ids(ordered), "confirms": confirms}


def _final_calibration_rows(
    rng: random.Random, count: int, scale: float
) -> list[list[float | int]]:
    """Prédictions synthétiques : l'issue suit `sigmoid(scale · logit(p))`, `scale` 1 = calibré."""
    rows: list[list[float | int]] = []
    for _ in range(count):
        probability = rng.uniform(0.2, 0.8)
        true = 1 / (1 + math.exp(-scale * math.log(probability / (1 - probability))))
        rows.append([probability, 1 if rng.random() < true else 0])
    return rows


def _final_calibration_cases(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Cas `calibration_` : `should_trigger`, `next_version` et `diagnose`."""
    pairs = [[b, a] for b in FINAL_TRIGGER_COUNTS for a in FINAL_TRIGGER_COUNTS if a >= b]
    yield {
        "kind": "calibration",
        "part": "trigger",
        "pairs": pairs,
    }, {
        "triggers": [calibration_notice.should_trigger(b, a) for b, a in pairs]
    }, TOLERANCE, "calibration_"
    yield {
        "kind": "calibration",
        "part": "version",
        "versions": FINAL_VERSIONS,
    }, {"next": [next_version(v) for v in FINAL_VERSIONS]}, TOLERANCE, "calibration_"

    def labelled(model_version: str | None) -> list[list[Any]]:
        return [
            list(row)
            for row in conn.execute(
                "SELECT predicted_probability, outcome FROM predictions "
                "WHERE outcome IS NOT NULL AND (? IS NULL OR model_version = ?) ORDER BY rowid",
                (model_version, model_version),
            )
        ]

    everything, current, previous = labelled(None), labelled("spec43-v1"), labelled("spec13-v1")
    rng = random.Random(0)
    sets = [
        ("toutes", everything, "spec43-v1"),
        ("spec43-v1", current, "spec43-v1"),
        ("spec43-v1, déjà calibré", current, "spec43-v1+cal2"),
        ("spec13-v1", previous, "spec13-v1"),
        ("aucune", [], "spec43-v1"),
        ("40", current[:40], "spec43-v1"),
        ("99", current[:99], "spec43-v1"),
        ("100", current[:100], "spec43-v1"),
        ("150", current[:150], "spec43-v1"),
        *[
            (f"synthétique {n} x {s}", _final_calibration_rows(rng, n, s), "spec43-v1")
            for n, s in FINAL_CALIBRATION_SYNTHETIC
        ],
    ]
    for name, rows, version in sets:
        diagnostic = calibration_notice.diagnose([tuple(row) for row in rows], version)
        yield {
            "kind": "calibration",
            "part": "diagnose",
            "set": name,
            "rows": rows,
            "model_version": version,
        }, {
            "n": diagnostic.n,
            "scale": diagnostic.scale,
            "low": diagnostic.low,
            "high": diagnostic.high,
            "proposal": None if diagnostic.proposal is None else asdict(diagnostic.proposal),
            "refusal": diagnostic.refusal,
            "formatted": (
                None
                if diagnostic.proposal is None
                else calibration_notice.format_proposal(diagnostic.proposal)
            ),
        }, TOLERANCE, "calibration_"


def _final_analysis_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `final_analysis` : le calcul de la fin de draft, ses quatre `kind`."""
    env = _RecommendEnv(conn)
    yield from _final_analysis_cases(env, conn)
    drafts = list(_prediction_drafts(env, conn))
    step = len(drafts) // FINAL_REALITY_CASES
    for index in range(FINAL_REALITY_CASES):
        case_input, output = _final_reality_case(env, drafts[index * step], index % 10)
        yield case_input, output, TOLERANCE, "reality_"
    parse_output = {"seconds": [_final_created_seconds(text) for text in FINAL_CREATED]}
    yield {
        "kind": "outcome",
        "part": "parse",
        "created": FINAL_CREATED,
    }, parse_output, TOLERANCE, "outcome_"
    for index in range(FINAL_OUTCOME_CASES):
        case_input, output = _final_outcome_case(drafts, index)
        yield case_input, output, TOLERANCE, "outcome_"
    yield from _final_calibration_cases(conn)


def _final_created_seconds(text: str | None) -> int | None:
    """`OutcomeTracker._parse_created_utc` en secondes depuis l'époque Unix, `None` si illisible."""
    parsed = outcome_tracker.OutcomeTracker._parse_created_utc(text)
    return None if parsed is None else int(parsed.timestamp())


ADVICE_PICK_CASES = 160
ADVICE_SWAP_CASES = 120
ADVICE_SWAP_STATES = ("AVAILABLE", "SENT", "RECEIVED", "INVALID")
PICK_RANK = {cell: rank for rank, cell in enumerate(PICK_ORDER_CELLS, start=1)}  # cellule -> slot
PICK_SIDES = ("blue", "red", "red", "blue", "blue", "red", "red", "blue", "blue", "red")
DUEL_FIXTURES = (
    "onetricks_tabs_malphite_top_vs_nasus",
    "onetricks_tabs_teemo_top_vs_darius",
    "onetricks_teemo_top_vs_darius",
)
SNAPSHOT_CASES = 30
SNAPSHOT_BAN_ROWS = 10


def _random_pick_meta(rng: random.Random) -> str:
    """Une ligne de picks tirée au sort (un poste distinct par camp), en `db_meta`."""
    lanes = {side: rng.sample(LANES, len(LANES)) for side in ("blue", "red")}
    taken = {"blue": 0, "red": 0}
    line = []
    for slot, side in enumerate(PICK_SIDES, start=1):
        line.append(pick_order.Pick(slot, side, lanes[side][taken[side]]))
        taken[side] += 1
    return pick_order.to_meta(line)


def _random_swaps(rng: random.Random, cells: list[int], kinds: tuple[str, ...], count: int):
    """`count` échanges de ces types, avec une cellule alliée, inconnue ou absente."""
    others = [*cells] * 4 + [99, None]
    return [
        Swap(
            rng.choice(kinds),
            index + 1,
            rng.choice(others),
            rng.choices(ADVICE_SWAP_STATES, weights=(4, 1, 2, 1))[0],
        )
        for index in range(count)
    ]


def _swaps_json(swaps: list[Swap]) -> list[dict[str, Any]]:
    return [{"kind": s.kind, "id": s.id, "cell_id": s.cell_id, "state": s.state} for s in swaps]


def _pick_meta(conn: sqlite3.Connection) -> str:
    """La ligne principale de picks de `parity.db`, telle que `db_meta` la garde."""
    real = blindability.compute_blindability(conn)
    line = pick_order.pick_order(_role_matrix(real["matchups"]), _role_matrix(real["synergies"]))
    return pick_order.to_meta(line)


def _pick_advice_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `pick_advice` : `pick_advice` et `request_effect` sur des rangs, des postes et des échanges
    d'ordre tirés (graine fixe), la ligne de `parity.db`, des lignes tirées ou illisibles."""
    rng = random.Random(53)
    real_meta = _pick_meta(conn)
    metas = [real_meta, real_meta, _random_pick_meta(rng), _random_pick_meta(rng), real_meta]
    metas += [None, "pas du json"]
    for index in range(ADVICE_PICK_CASES):
        meta = metas[index % len(metas)]
        cells = list(range(5)) if rng.random() < 0.5 else list(range(5, 10))
        slots = sorted(PICK_RANK[cell] for cell in cells)
        rng.shuffle(slots)  # les rangs après des échanges d'ordre
        ranks = dict(zip(cells, slots))
        if rng.random() < 0.1:
            ranks.pop(rng.choice(cells))
        my_cell = rng.choice(cells) if rng.random() < 0.92 else rng.choice([None, 99, 0, 7])
        lane = rng.choice(LANES) if rng.random() < 0.92 else None
        swaps = _random_swaps(rng, cells, ("pick_order",) * 5 + ("position",), rng.randint(1, 6))
        advice = draft_pick_advice.pick_advice(
            pick_order.from_meta(meta), lane, my_cell, ranks, swaps
        )
        effects = {}
        if advice is not None:
            effects = {
                str(cell): draft_pick_advice.request_effect(advice, ranks, cell)
                for cell in (*range(10), 99)
            }
        yield (
            {
                "meta": meta,
                "lane": lane,
                "my_cell": my_cell,
                "ranks": {str(cell): rank for cell, rank in ranks.items()},
                "swaps": _swaps_json(swaps),
            },
            {"advice": None if advice is None else asdict(advice), "effects": effects},
        )


def _swap_advice_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `swap_advice` : `has_open_swap` et `role_swaps` sur des drafts de `parity.db` (alliés
    absents ou sans poste, postes mélangés, 0 à 5 ennemis, échanges tirés ; graine fixe)."""
    env = _RecommendEnv(conn)
    drafts = list(_prediction_drafts(env, conn))
    rng = random.Random(24)
    step = len(drafts) // ADVICE_SWAP_CASES
    for index in range(ADVICE_SWAP_CASES):
        draft = drafts[index * step]
        cells = list(range(5)) if draft["side"] == "blue" else list(range(5, 10))
        lanes = list(draft["lanes"])
        first, second = rng.sample(range(5), 2)
        wrong = rng.random() < 0.6
        if wrong:
            lanes[first], lanes[second] = (
                lanes[second],
                lanes[first],
            )  # que l'échange peut corriger
        allies = [
            [cell, champion, None if rng.random() < 0.08 else lane]
            for cell, champion, lane in zip(cells, draft["ally"], lanes)
            if rng.random() >= 0.1
        ]
        enemy_lanes = rng.sample(LANES, len(LANES))
        enemies = [
            [champion, None if rng.random() < 0.15 else lane]
            for champion, lane in list(zip(draft["enemy"], enemy_lanes))[: rng.randint(0, 5)]
        ]
        me = rng.choice(cells) if rng.random() < 0.9 else rng.choice([None, 99])
        swaps = _random_swaps(
            rng, cells, ("position", "position", "position", "pick_order"), rng.randint(0, 3)
        )
        if wrong:
            me = cells[first]
            swaps.append(Swap("position", 9, cells[second], rng.choice(["AVAILABLE", "RECEIVED"])))
        advice = draft_swap_advice.role_swaps(
            env.evaluator,
            {cell: (env.names[champion], lane) for cell, champion, lane in allies},
            [(env.names[champion], lane) for champion, lane in enemies],
            me,
            swaps,
        )
        yield (
            {**env.ks, "allies": allies, "enemies": enemies, "me": me, "swaps": _swaps_json(swaps)},
            {
                "open_position": draft_swap_advice.has_open_swap(swaps, "position"),
                "open_pick_order": draft_swap_advice.has_open_swap(swaps, "pick_order"),
                "advice": [asdict(item) for item in advice],
            },
        )


def _duel_edits(frame: dict[str, Any]) -> dict[str, list[list[Any]]]:
    """Modifications d'une page de duel, chemins depuis la page `{"matchupSummary": ...}`."""
    selected = ["matchupSummary", "selected"]
    curves = ["matchupSummary", "frame"]
    return {
        "low_sample": [[selected + ["lowSample"], True]],
        "low_sample_one": [[selected + ["lowSample"], 1]],
        "low_sample_text": [[selected + ["lowSample"], "oui"]],
        "low_sample_zero": [[selected + ["lowSample"], 0]],
        "low_sample_absent": [[selected + ["lowSample"], _DELETE]],
        "fight_null": [[selected + ["fightWR"], None]],
        "fight_absent": [[selected + ["fightWR"], _DELETE]],
        "fight_zero": [[selected + ["fightWR"], 0]],
        "games_decimal": [[selected + ["games"], 17.8]],
        "games_absent": [[selected + ["games"], _DELETE]],
        "winrate_absent": [[selected + ["wr"], _DELETE]],
        "winrate_integer": [[selected + ["wr"], 1]],
        "gold_diff_absent": [[selected + ["gd15"], _DELETE]],
        "id_integer": [[selected + ["id"], 7]],
        "id_absent": [[selected + ["id"], _DELETE]],
        "selected_list": [[selected, []]],
        "selected_null": [[selected, None]],
        "frame_null": [[curves, None]],
        "frame_absent": [[["matchupSummary", "frame"], _DELETE]],
        "summary_null": [[["matchupSummary"], None]],
        "summary_absent": [[["matchupSummary"], _DELETE]],
        "no_game_at_5": [[curves + ["tF", 5], 0]],
        "negative_games_at_10": [[curves + ["tF", 10], -3]],
        "no_game_at_all": [[curves + ["tF", minute], 0.0] for minute in (5, 10, 15)],
        "decimal_games_at_10": [[curves + ["tF", 10], 12.9], [curves + ["gF", 10], 1234.5]],
        "variance_clamped": [[curves + ["gF2", 10], 0], [curves + ["cF2", 5], 0]],
        "short_games": [[curves + ["tF"], frame["tF"][:12]]],
        "short_gold": [[curves + ["gF"], frame["gF"][:3]]],
        "gold_absent": [[curves + ["gF"], _DELETE]],
        "solo_floats": [[curves + ["skF"], [0.1, 0.1, 0.1, 0.1, 2.3, 0.3, 9.0]]],
        "solo_mixed": [[curves + ["skF"], [1, 2.5, 3]], [curves + ["sdF"], [1, 2, 3, 4, 5, 6, 7]]],
        "solo_empty": [[curves + ["skF"], []]],
        "solo_null": [[curves + ["sdF"], None]],
        "durations_mismatch": [[curves + ["wF"], frame["wF"][:-1]]],
        "durations_short": [[curves + ["wF"], [3, 4, 5]], [curves + ["lF"], [1, 2, 3]]],
        "durations_long": [
            [curves + ["wF"], [*frame["wF"], 4, 5]],
            [curves + ["lF"], [*frame["lF"], 6, 7]],
        ],
        "durations_decimal": [[curves + ["wF"], [1.9, 2.5, 3.1, 4.0, 5.9, 6.2]]],
    }


def _duel_probe(_conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `duel_summary` : `read` sur les pages OneTricks enregistrées (`tests/fixtures/onetricks_*`
    qui portent un duel), modifiées de plusieurs façons, et sur des pages illisibles."""
    fixtures = {
        name: json.loads((PROJECT_ROOT / "tests" / "fixtures" / f"{name}.json").read_text("utf-8"))
        for name in DUEL_FIXTURES
    }

    def case(name: str | None, edits: list[list[Any]], literal: Any = None):
        if name is None:
            page = copy.deepcopy(literal)
        else:
            page = {"matchupSummary": copy.deepcopy(fixtures[name]["matchupSummary"])}
            _apply_edits(page, copy.deepcopy(edits))
        summary = duel_summary.read(page)
        return {"fixture": name, "edits": edits, "page": literal}, (
            None if summary is None else asdict(summary)
        )

    for name in DUEL_FIXTURES:
        yield case(name, [])
    base = DUEL_FIXTURES[1]
    for edits in _duel_edits(fixtures[base]["matchupSummary"]["frame"]).values():
        yield case(base, edits)
    yield case(DUEL_FIXTURES[0], [[["matchupSummary", "selected", "fightWR"], None]])
    for literal in (None, [], {}, {"matchupSummary": None}, {"matchupSummary": {"selected": {}}}):
        yield case(None, [], literal)


def _thin_champion(env: _RecommendEnv, lane: str, pool: list[str]) -> str:
    """Le premier champion hors du pool dont les matchups à ce poste comptent moins de parties que
    `MIN_CHAMPION_GAMES`."""
    for name in sorted(env.names.values()):
        matchups = env.cache.get_matchups_for_draft(name, lane=lane)
        total = sum(m.games for m in matchups) if matchups else 0
        if name not in pool and total < draft_config.MIN_CHAMPION_GAMES:
            return name
    raise SystemExit("[ERREUR] aucun champion sans données")


def _snapshot_extras(
    rng: random.Random, env: _RecommendEnv, index: int
) -> tuple[list[list[Any]], dict[str, Any] | None]:
    """Les bans conseillés que le moniteur factice rend (`[id, gain, id de la réponse, valeur,
    matchups]`) et la build écrite dans le client (`None` un cas sur trois)."""
    champions = rng.sample(sorted(env.names), SNAPSHOT_BAN_ROWS * 2)
    gains = sorted((rng.uniform(0.5, 6.0) for _ in range(SNAPSHOT_BAN_ROWS)), reverse=True)
    rows = [
        [
            champions[i],
            gains[i],
            champions[SNAPSHOT_BAN_ROWS + i],
            rng.uniform(-2, 8),
            rng.randint(5, 60),
        ]
        for i in range(SNAPSHOT_BAN_ROWS)
    ]
    loadout = (
        None if index % 3 == 0 else {"champion_id": 12, "state": "written", "manual": index % 2}
    )
    return rows, loadout


def _snapshot_case(
    env: _RecommendEnv, draft: dict[str, Any], options: dict[str, Any], extras: dict[str, Any]
) -> tuple[dict[str, Any], dict[str, Any]]:
    """Un instantané : `DraftRecommender.provide` sur un moniteur minimal, la charge utile du bus.

    `draft` : `ally`, `lanes`, `enemy`, `strategy`, `pool`, `mastery_games` ; `options` : ceux de
    `_synthetic_session` ; `extras` : `pool_name`, `strategies`, `meta`, `ban_rows`, `loadout`,
    `swaps` (échanges de la session, remplacés).
    """
    strategy = strategy_module.find_strategy(draft["strategy"], ())
    term = mastery.MasteryTerm(
        mastery.masteries(
            [(name, points) for name, points in draft["mastery_games"]], analysis_config.MASTERY_K
        )
    )
    session = _synthetic_session(draft["ally"], draft["lanes"], draft["enemy"], options)
    if extras["swaps"]:
        session["pickOrderSwaps"] = extras["swaps"]["pick_order"]
        session["positionSwaps"] = extras["swaps"]["position"]
    state, _ = env.parser.parse(copy.deepcopy(session), {}, env.distributions)

    rows = [
        SnapshotBanAdvice(env.names[champion], champion, gain, env.names[response], value, matchups)
        for champion, gain, response, value, matchups in extras["ban_rows"]
    ]
    published: list[Any] = []
    monitor = env.monitor(draft["pool"], strategy, term)
    monitor.bus = SimpleNamespace(publish=lambda topic, payload: published.append(payload))
    monitor._is_player_turn = draft_phases.is_player_turn
    monitor.lane_distributions = env.distributions
    monitor.pool_name = extras["pool_name"]
    monitor.strategy_names = extras["strategies"]
    monitor.loadout = SimpleNamespace(state=lambda: extras["loadout"])
    monitor.ban_advisor = SimpleNamespace(
        advice=lambda _state, limit, _ids: (
            rows[:limit],
            {row.champion_id: row.gain for row in rows},
        )
    )
    monitor.assistant = SimpleNamespace(
        get_matchups_for_draft=env.cache.get_matchups_for_draft,
        db=SimpleNamespace(get_meta=lambda _key: extras["meta"]),
    )
    monitor.last_snapshot = None
    recommender = DraftRecommender(monitor)
    _silently(recommender.provide, state)
    assert published, "snapshot non publié"
    case_input = {
        **env.ks,
        "pool": [env.ids[name] for name in draft["pool"]],
        "pool_name": extras["pool_name"],
        "strategy": strategy.name,
        "strategies": extras["strategies"],
        "mastery_games": draft["mastery_games"],
        "session": session,
        "ban_rows": extras["ban_rows"],
        "loadout": extras["loadout"],
        "pick_order_meta": extras["meta"],
    }
    return case_input, published[-1]


def _snapshot_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `snapshot` : 30 préfixes de drafts de `parity.db` (0 à 10 picks, côtés, bans en cours ou
    posés, survols, minuteur, échanges d'ordre et de rôle, build écrite, règle D et stratégies
    système tour à tour), l'instantané publié par `DraftRecommender.provide`."""
    env = _RecommendEnv(conn)
    named = _named_pools(env.db)
    drafts = list(_prediction_drafts(env, conn))
    strategies = [s.name for s in strategy_module.SYSTEM_STRATEGIES]
    meta = _pick_meta(conn)
    rng = random.Random(21)
    step = len(drafts) // SNAPSHOT_CASES
    prefixes = (0, 5, 6, 2, 7, 8, 3, 9, 10, 4, 1, 0)
    for index in range(SNAPSHOT_CASES):
        draft = {**drafts[index * step + 1]}
        picked = prefixes[index % len(prefixes)]
        if index % 2 == 0:  # mon poste et celui d'un allié échangés : l'échange de rôle les corrige
            lanes = list(draft["lanes"])
            partner = (draft["local"] + 1 + index // 2) % 5
            lanes[draft["local"]], lanes[partner] = (lanes[partner], lanes[draft["local"]])
            draft["lanes"] = lanes
        local_lane = draft["lanes"][draft["local"]]
        pool = next((p for p, lane in named if lane == local_lane), None)
        if pool is None:
            pool = env.pool_names(CHAMPIONS_BY_ROLE[POOL_LANE_KEYS[local_lane]])
        if index % 3 == 0:  # un champion sans données à ce poste : écarté du classement
            pool = [*pool, _thin_champion(env, local_lane, pool)]
        other = drafts[(index * step + 7) % len(drafts)]
        options = {
            "side": draft["side"],
            "local": draft["local"],
            "picked": picked,
            "blind": index % 7 == 6,
            "hover": index % 3 != 0,
            "bans": other["ally"] + other["enemy"],
            "ban_stage": 4 if picked == 0 and index % 2 == 0 else 10,
            "swaps": False,
            "timer": index % 3 == 0,
        }
        mine = list(range(5)) if draft["side"] == "blue" else list(range(5, 10))
        others = [cell for cell in mine if cell != mine[draft["local"]]]
        swaps = None
        if index % 2 == 0:
            swaps = {
                "pick_order": [
                    {"id": 1, "cellId": others[0], "state": "AVAILABLE"},
                    {"id": 2, "cellId": others[1], "state": "RECEIVED"},
                    {"id": 3, "cellId": others[2], "state": "SENT"},
                ],
                "position": [
                    {"id": 4, "cellId": others[2], "state": "AVAILABLE"},
                    {"id": 5, "cellId": others[0], "state": "RECEIVED"},
                    {"id": 6, "cellId": others[3], "state": "INVALID"},
                ],
            }
        ban_rows, loadout = _snapshot_extras(rng, env, index)
        draft_spec = {
            **draft,
            "pool": pool,
            "strategy": strategies[index % len(strategies)],
            "mastery_games": _mastery_games(random.Random(draft["rowid"]), pool),
        }
        extras = {
            "pool_name": None if index % 4 == 3 else f"Pool {local_lane}",
            "strategies": strategies,
            "meta": meta,
            "ban_rows": ban_rows,
            "loadout": loadout,
            "swaps": swaps,
        }
        yield _snapshot_case(env, draft_spec, options, extras)


LOADOUT_FIXTURES = (
    "onetricks_ambessa_top",
    "onetricks_jinx_bot",
    "onetricks_jinx_bot_vs_draven",
    "onetricks_malphite_top",
    "onetricks_malphite_top_vs_nasus",
    "onetricks_skills_yorick_top",
    "onetricks_tabs_malphite_top",
    "onetricks_tabs_malphite_top_vs_nasus",
    "onetricks_tabs_teemo_top",
    "onetricks_tabs_teemo_top_vs_darius",
    "onetricks_teemo_top_vs_darius",
)
LOADOUT_PAIRS = (
    ("onetricks_jinx_bot", "onetricks_jinx_bot_vs_draven"),
    ("onetricks_malphite_top", "onetricks_malphite_top_vs_nasus"),
    ("onetricks_tabs_malphite_top", "onetricks_tabs_malphite_top_vs_nasus"),
    ("onetricks_tabs_teemo_top", "onetricks_tabs_teemo_top_vs_darius"),
    ("onetricks_tabs_teemo_top", "onetricks_teemo_top_vs_darius"),
    ("onetricks_teemo_top_vs_darius", "onetricks_tabs_teemo_top_vs_darius"),
    ("onetricks_malphite_top", "onetricks_tabs_malphite_top_vs_nasus"),
    ("onetricks_tabs_malphite_top", "onetricks_malphite_top_vs_nasus"),
    ("onetricks_jinx_bot", "onetricks_jinx_bot"),
    ("onetricks_tabs_teemo_top", "onetricks_skills_yorick_top"),
    ("onetricks_ambessa_top", "onetricks_malphite_top_vs_nasus"),
    ("onetricks_skills_yorick_top", "onetricks_jinx_bot_vs_draven"),
)
LOADOUT_EDITED_PAIRS = LOADOUT_PAIRS[:4]  # les paires dont les pages sont modifiées
_LOADOUT_ALL = ["firstItemStats", "all", "all"]
_LOADOUT_FIELD_EDITS: tuple[tuple[list[Any], Any], ...] = (
    (["patchStats", "all"], 0),
    (["patchStats", "all"], "12"),
    (["patchStats"], _DELETE),
    (["runes"], _DELETE),
    (_LOADOUT_ALL + ["popKeystone"], _DELETE),
    (_LOADOUT_ALL + ["popKeystone"], []),
    (_LOADOUT_ALL + ["popRunes"], {}),
    (_LOADOUT_ALL + ["sSpells"], []),
    (_LOADOUT_ALL + ["popStat"], _DELETE),
    (_LOADOUT_ALL + ["popCore"], []),
    (_LOADOUT_ALL + ["popPath"], _DELETE),
    (_LOADOUT_ALL + ["bootsTimingSequences"], _DELETE),
    (_LOADOUT_ALL + ["boots"], []),
    (_LOADOUT_ALL + ["startingItems"], []),
    (_LOADOUT_ALL + ["popularItems"], _DELETE),
    (_LOADOUT_ALL + ["maxSkillOrders"], _DELETE),
)


def _loadout_fixture(name: str) -> dict[str, Any]:
    """Une page `OneTricks` enregistrée, telle quelle."""
    return json.loads((PROJECT_ROOT / "tests" / "fixtures" / f"{name}.json").read_text("utf-8"))


def _loadout_page(spec: dict[str, Any]) -> dict[str, Any]:
    """Page de `get_page` : la fixture modifiée, réduite par `_trim` quand elle est brute."""
    page = _loadout_fixture(spec["fixture"])
    _apply_edits(page, copy.deepcopy(spec["edits"]))
    try:
        return draft_loadout._trim(page)
    except (KeyError, TypeError, AttributeError):
        return page


def _has_path(data: Any, path: list[Any]) -> bool:
    """Le chemin existe dans `data`."""
    for key in path:
        try:
            data = data[key]
        except (KeyError, IndexError, TypeError):
            return False
    return True


def _loadout_edits(general: dict[str, Any], duel: dict[str, Any]) -> list[tuple[str, Any]]:
    """Modifications `(page, [[chemin, valeur]…])` d'une paire : structure abîmée, puis duel qui
    change tout. L'appelant écarte les chemins absents de la page."""
    found: list[tuple[str, Any]] = []
    for target, page in (("general", general), ("duel", duel)):
        found += [(target, [[path, value]]) for path, value in _LOADOUT_FIELD_EDITS]
        tabs = [key for key in page["firstItemStats"]["all"] if key.isdigit()]
        if tabs:
            tab = ["firstItemStats", "all", tabs[0]]
            found += [
                (target, [[tab + ["playrate"], 0]]),
                (target, [[tab + ["playrate"], _DELETE]]),
                (target, [[tab + ["playrate"], "x"]]),
                (target, [[tab, _DELETE]]),
                (target, [[tab + ["popCore"], []]]),
                (
                    target,
                    [[["firstItemStats", "all", tabs[-1], "startingItems"], _DELETE]],
                ),
                (target, [[["firstItemStats", "all", key], _DELETE] for key in tabs]),
                (
                    target,
                    [[["firstItemStats", "all", key, "playrate"], 0.1] for key in tabs],
                ),
            ]
    stats = duel["firstItemStats"]["all"]["all"]
    top = general["firstItemStats"]["all"]["all"]["popKeystone"][0][0]
    others = [key for key in stats.get("popRunes", {}) if key != str(top)]
    if others:
        keystones = [[others[0], 0.9], [str(top), 0.1]]
        found.append(("duel", [[_LOADOUT_ALL + ["popKeystone"], keystones]]))
        found.append(("duel", [[_LOADOUT_ALL + ["popKeystone"], [[others[-1], "0.9"]]]]))
    spells = [[6, 4], 0.9]
    found.append(("duel", [[_LOADOUT_ALL + ["sSpells"], [spells, [[4, 14], 0.1]]]]))
    duel_pages = stats.get("popRunes", {}).get(str(top))
    if duel_pages and len(duel_pages) > 1:
        for hot in (len(duel_pages) - 1, 1):
            pages = copy.deepcopy(duel_pages)
            for index, page in enumerate(pages):
                page[1] = 0.9 if index == hot else 0.01
            edits = [
                [_LOADOUT_ALL + ["popRunes", str(top)], pages],
                [_LOADOUT_ALL + ["popKeystone"], [[str(top), 1.0]]],
            ]
            found.append(("duel", edits))
            found.append(("duel", edits + [[["runes"], _DELETE]]))
            found.append(("duel", edits + [[_LOADOUT_ALL + ["sSpells"], [spells]]]))
    orders = general["firstItemStats"]["all"]["all"].get("maxSkillOrders")
    if orders and len(orders) > 1:
        reverse = copy.deepcopy(orders)[::-1]
        for index, order in enumerate(reverse):
            order["playrate"] = 0.85 if index == 0 else 0.05
        bare = [{"order": [2, 1, 0], "playrate": 0.9}]
        bad_slots = [[[[{"skillSlot": "0"}], [{"skillSlot": "5"}]]]]
        skills = _LOADOUT_ALL + ["maxSkillOrders"]
        found += [
            ("duel", [[skills, reverse]]),
            ("duel", [[skills, reverse + reverse[:1]]]),
            ("duel", [[skills, bare]]),
            ("duel", [[skills, bare], [_LOADOUT_ALL + ["skillPaths"], _DELETE]]),
            ("duel", [[skills, [{**bare[0], "skillPaths": bad_slots}]]]),
        ]
    for key in [key for key in duel["firstItemStats"]["all"] if key.isdigit()][:2]:
        playrate = ["firstItemStats", "all", key, "playrate"]
        found.append(("duel", [[playrate, 0.9], [["patchStats", "all"], 100]]))
    for games in (0, 1, 40.7):
        found.append(("duel", [[["patchStats", "all"], games]]))
    return found


def _loadout_name(page: dict[str, Any], category: str, option: Any) -> Any:
    """`option_name`, ou `None` quand le Python lève."""
    try:
        return draft_loadout.option_name(page, category, tuple(option))
    except (KeyError, IndexError, TypeError, AttributeError, ValueError):
        return None


def _loadout_record(
    general_spec: dict[str, Any], duel_spec: dict[str, Any] | None, with_trim: bool
) -> tuple[dict[str, Any], dict[str, Any]]:
    """Entrée et sortie d'un cas `loadout_build` : tout ce que `_compute` et l'écran lisent."""
    general = _loadout_page(general_spec)
    duel = _loadout_page(duel_spec) if duel_spec else None
    plain = build = draft_loadout.pick_build(general)
    pair = None
    names: list[Any] = []
    runes = runes_five = None
    if build is not None:
        subs: list[Any] = []
        adapted = draft_loadout.adapt_to_matchup(general, duel) if duel else None
        if adapted is not None:
            build, subs = adapted
        pair = [asdict(build), [asdict(sub) for sub in subs]]
        for sub in subs:
            names.append(
                [
                    _loadout_name(general, sub.category, sub.old),
                    _loadout_name(general, sub.category, sub.new),
                ]
            )
        names += [
            _loadout_name(general, "Sorts", build.spells),
            _loadout_name(general, "Keystone", build.perks[:1]),
            _loadout_name(general, "Rune 1", build.perks[1:2]),
            _loadout_name(general, "Secondaire", build.perks[-2:]),
            _loadout_name(general, "Objets", [*build.item_blocks[0][1], *build.boots]),
            _loadout_name(general, "Compétences", build.skills[0] if build.skills else (0, 2, 1)),
            _loadout_name(general, "Compétences", (4,)),
        ]
        runes = [asdict(r) for r in draft_loadout.rune_pages(general, build, duel)]
        runes_five = [asdict(r) for r in draft_loadout.rune_pages(general, build, duel, 5)]
    trim = None
    if with_trim:
        raw = _loadout_fixture(general_spec["fixture"])
        _apply_edits(raw, copy.deepcopy(general_spec["edits"]))
        try:
            trim = draft_loadout._trim(raw)
        except (KeyError, TypeError, AttributeError):
            trim = None
    output = {
        "build": None if plain is None else asdict(plain),
        "pair": pair,
        "ranked": [asdict(i) for i in draft_loadout.rank_builds(general, duel)],
        "ranked_one": [asdict(i) for i in draft_loadout.rank_builds(general, duel, 1)],
        "ranked_five": [asdict(i) for i in draft_loadout.rank_builds(general, duel, 5)],
        "runes": runes,
        "runes_five": runes_five,
        "names": names,
        "trim": trim,
    }
    return {"general": general_spec, "duel": duel_spec, "with_trim": with_trim}, output


def _loadout_build_probe(_conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `loadout_build` : la sélection de `loadout.py` sur les pages OneTricks enregistrées
    (`tests/fixtures/onetricks_*`), seules, par paires général + duel, abîmées ou truquées.
    """

    def spec(name: str, edits: list[list[Any]] | None = None) -> dict[str, Any]:
        return {"fixture": name, "edits": edits or []}

    for name in LOADOUT_FIXTURES:
        yield _loadout_record(spec(name), None, True)
    for general, duel in LOADOUT_PAIRS:
        yield _loadout_record(spec(general), spec(duel), False)
    for general, duel in LOADOUT_EDITED_PAIRS:
        raws = {"general": _loadout_fixture(general), "duel": _loadout_fixture(duel)}
        for target, edits in _loadout_edits(
            _loadout_page(spec(general)), _loadout_page(spec(duel))
        ):
            if not all(
                _has_path(raws[target], path if value == _DELETE else path[:-1])
                for path, value in edits
            ):
                continue
            yield _loadout_record(
                spec(general, edits if target == "general" else None),
                spec(duel, edits if target == "duel" else None),
                False,
            )


LOADOUT_ALLIES = (
    "Ambessa",
    "Vi",
    "Ahri",
    "Ashe",
    "Leona",
)  # haut, jungle, milieu, bas, soutien
LOADOUT_ENEMIES = ("Nasus", "Vi", "Zed", "Draven", "Nautilus")


def _loadout_session(
    mine: list[int | None],
    theirs: list[int | None],
    local: int,
    locked: set[int],
    lanes: list[str | None],
    hover: int | None = None,
) -> dict[str, Any]:
    """Session de champ select réduite aux champs que lit `loadout_import` : `mine` (cellules 0 à 4),
    `theirs` (5 à 9), `local` la cellule du joueur, `locked` les cellules dont le pick est terminé,
    `lanes` les postes assignés aux alliés, `hover` le champion que le joueur survole.
    """
    champion_of = {cell: champion for cell, champion in enumerate([*mine, *theirs])}
    actions = []
    for index, cell in enumerate(PICK_ORDER_CELLS):
        done = cell in locked
        hovering = cell == local and hover is not None and not done
        champion = champion_of[cell] if done else (hover if hovering else 0)
        actions.append(
            [
                {
                    "actorCellId": cell,
                    "championId": champion or 0,
                    "completed": done,
                    "id": index,
                    "isAllyAction": cell < 5,
                    "isInProgress": False,
                    "pickTurn": 0,
                    "type": "pick",
                }
            ]
        )

    def player(cell: int, lane: str | None = None) -> dict[str, Any]:
        champion = champion_of[cell] if cell in locked else (hover if cell == local else 0)
        return {
            "cellId": cell,
            "championId": champion or 0,
            "championPickIntent": 0,
            "selectedSkinId": 0,
            "assignedPosition": LCU_POSITIONS[lane] if lane else "",
        }

    return {
        "actions": actions,
        "localPlayerCellId": local,
        "myTeam": [player(cell, lanes[cell]) for cell in range(5)],
        "theirTeam": [player(cell) for cell in range(5, 10)],
        "timer": {"phase": "BAN_PICK"},
    }


def _loadout_scenarios(ids: dict[str, int]) -> list[dict[str, Any]]:
    """Séquences de ticks de `loadout_target` : chacune est une liste d'étapes `{session,
    forced_roles, fallback_lane}` et la table des pages disponibles `[champion, poste, adversaire,
    fixture]`."""
    allies = [ids[name] for name in LOADOUT_ALLIES]
    enemies: list[int | None] = [ids[name] for name in LOADOUT_ENEMIES]
    lanes: list[str | None] = list(LANES)
    pages = {
        ("Jinx", "bottom", None): "onetricks_jinx_bot",
        ("Jinx", "bottom", "Draven"): "onetricks_jinx_bot_vs_draven",
        ("Jinx", "bottom", "Caitlyn"): "onetricks_jinx_bot_vs_draven",
        ("Malphite", "top", None): "onetricks_malphite_top",
        ("Malphite", "top", "Nasus"): "onetricks_malphite_top_vs_nasus",
        ("Teemo", "top", None): "onetricks_tabs_teemo_top",
        ("Teemo", "top", "Darius"): "onetricks_tabs_teemo_top_vs_darius",
        ("Ambessa", "top", None): "onetricks_ambessa_top",
    }

    def step(
        team: dict[int, str | int] | list[int],
        locked: set[int],
        local: int,
        enemy: list[str | int | None] | None = None,
        forced: dict[str, str] | None = None,
        fallback: str | None = None,
        hover: int | None = None,
        positions: list[str | None] | None = None,
    ) -> dict[str, Any]:
        mine = list(allies) if isinstance(team, dict) else list(team)
        if isinstance(team, dict):
            for cell, name in team.items():
                mine[cell] = ids[name] if isinstance(name, str) else name
        theirs = [ids[x] if isinstance(x, str) else x for x in (enemy or enemies)]
        session = _loadout_session(mine, theirs, local, locked, positions or lanes, hover)
        return {
            "session": session,
            "forced_roles": {str(ids[name]): lane for name, lane in (forced or {}).items()},
            "fallback_lane": fallback,
        }

    bottom, top = 3, 0
    jinx = {bottom: "Jinx"}
    sequences = {
        "survol_lock_adversaire": [
            step(jinx, set(), bottom, hover=ids["Jinx"]),
            step(jinx, {bottom}, bottom),
            step(jinx, {bottom}, bottom),
            step(jinx, {bottom, 8}, bottom),
            step(jinx, {bottom, 8, 5}, bottom),
            step(jinx, {bottom, 5}, bottom),
        ],
        "meme_build_autre_adversaire": [
            step(jinx, {bottom, 8}, bottom),
            step(jinx, {bottom, 8}, bottom, enemy=[*enemies[:3], "Caitlyn", enemies[4]]),
            step(jinx, {bottom, 8}, bottom, enemy=[*enemies[:3], "Caitlyn", enemies[4]]),
        ],
        "deux_ennemis_sur_la_lane": [
            step(jinx, {bottom}, bottom),
            step(
                jinx,
                {bottom, 7, 8},
                bottom,
                enemy=[enemies[0], enemies[1], "Caitlyn", "Draven", enemies[4]],
                forced={"Caitlyn": "bottom", "Draven": "bottom"},
            ),
            step(
                jinx,
                {bottom, 7, 8},
                bottom,
                enemy=[enemies[0], enemies[1], "Caitlyn", "Draven", enemies[4]],
            ),
        ],
        "trade": [
            step({top: "Malphite"}, {top}, top),
            step({top: "Teemo"}, {top}, top),
            step({top: "Teemo"}, {top, 5}, top, enemy=["Darius", *enemies[1:]]),
            step({top: "Malphite"}, {top, 5}, top, enemy=["Nasus", *enemies[1:]]),
        ],
        "correction_de_poste": [
            step({top: "Malphite"}, {top}, top, positions=[None] * 5, fallback="top"),
            step(
                {top: "Malphite"},
                {top},
                top,
                positions=[None] * 5,
                forced={"Malphite": "bottom"},
            ),
            step(
                {top: "Malphite"},
                {top},
                top,
                positions=[None] * 5,
                forced={"Malphite": "top"},
            ),
            step(
                {top: "Malphite"},
                {top},
                top,
                positions=[None] * 5,
                forced={"Malphite": "top"},
            ),
        ],
        "pas_de_lock": [
            step(jinx, {7}, 7),
            step({bottom: "Jinx"}, {bottom}, bottom, hover=0),
            step([0, 0, 0, 0, 0], {bottom}, bottom),
            step(jinx, {bottom, 8}, bottom, positions=lanes),
        ],
        "page_absente": [
            step({2: "Zed"}, {2}, 2),
            step({2: "Zed"}, {2}, 2),
            step({2: "Zed"}, {2, 5}, 2),
        ],
        "champion_inconnu": [
            step({2: 999999}, {2}, 2, positions=[None] * 5, fallback="middle"),
            step({2: 999999}, {2}, 2, positions=[None] * 5, fallback="middle"),
            step({2: 999999}, {2}, 2, positions=[None] * 5, fallback="top"),
            step({2: 999999}, {2}, 2, positions=[None] * 5),
        ],
        "duel_sans_page": [
            step({top: "Ambessa"}, {top}, top),
            step({top: "Ambessa"}, {top, 5}, top, enemy=["Darius", *enemies[1:]]),
            step({top: "Ambessa"}, {top, 5}, top, enemy=["Malphite", *enemies[1:]]),
        ],
        "duel_teemo_darius": [
            step({top: "Teemo"}, {top}, top, enemy=["Darius", *enemies[1:]]),
            step({top: "Teemo"}, {top, 5}, top, enemy=["Darius", *enemies[1:]]),
            step({top: "Teemo"}, {top, 5, 6}, top, enemy=["Darius", "Zed", *enemies[2:]]),
        ],
    }
    return [
        {
            "name": name,
            "pages": [
                [ids[c], lane, ids.get(o), fixture] for (c, lane, o), fixture in pages.items()
            ],
            "steps": steps,
        }
        for name, steps in sequences.items()
    ]


def _loadout_target_probe(conn: sqlite3.Connection) -> Iterable[tuple[Any, ...]]:
    """Sonde `loadout_target` : `LoadoutImporter.on_tick` sur des séquences de ticks, avec les pages
    OneTricks enregistrées pour seul réseau et un `apply_build` qui note ses appels."""
    db = _memory_database(conn)
    names = db.get_all_champion_names()
    ids = {name: champion_id for champion_id, name in names.items()}
    distributions = db.get_all_champion_lane_distributions()
    parser = DraftStateParser(
        SimpleNamespace(
            get_assigned_positions=lambda data: LCUClient.get_assigned_positions(None, data)
        ),
        lambda champion_id: champion_id,
    )
    for scenario in _loadout_scenarios(ids):
        library = {
            (
                names[champion],
                lane,
                None if opponent is None else names[opponent],
            ): _loadout_page({"fixture": fixture, "edits": []})
            for champion, lane, opponent, fixture in scenario["pages"]
        }
        fallback: dict[str, str | None] = {"lane": None}
        written: list[Any] = []
        monitor = SimpleNamespace(
            _get_display_name=lambda champion_id: names.get(champion_id, f"Champion{champion_id}"),
            hover=SimpleNamespace(_resolve_player_lane=lambda: fallback["lane"]),
            lcu=None,
        )

        def get_page(name: str, lane: str | None, opponent: str | None = None):
            return library.get((name, lane, opponent))

        def apply_build(_lcu: Any, build: Any, *_rest: Any) -> dict[str, None]:
            written.append(build)
            return {"runes": None}

        importer = draft_loadout_import.LoadoutImporter(monitor)
        results = []
        with (
            mock.patch.object(draft_loadout_import, "get_page", get_page),
            mock.patch.object(draft_loadout_import, "apply_build", apply_build),
        ):
            for step in scenario["steps"]:
                fallback["lane"] = step["fallback_lane"]
                forced = {int(k): v for k, v in step["forced_roles"].items()}
                state, _ = parser.parse(copy.deepcopy(step["session"]), forced, distributions)
                before, count = importer._last_key, len(written)
                _silently(importer.on_tick, copy.deepcopy(step["session"]), state)
                key = importer._last_key
                results.append(
                    {
                        "target": (
                            None
                            if key == before
                            else [
                                key[0],
                                key[1],
                                None if key[2] is None else ids[key[2]],
                            ]
                        ),
                        "written": (None if len(written) == count else asdict(written[-1])),
                    }
                )
        yield {"pages": scenario["pages"], "steps": scenario["steps"]}, results


PROBES: dict[str, Callable[[sqlite3.Connection], Iterable[tuple[Any, ...]]]] = {
    "champion_names": _champion_names_probe,
    "reference_tables": _reference_tables_probe,
    "predictions_split": _predictions_split_probe,
    "one_per_opponent": _one_per_opponent_probe,
    "select_lanes": _select_lanes_probe,
    "completeness": _completeness_probe,
    "mt_random": _mt_random_probe,
    "shrink": _shrink_probe,
    "champion_scores": _champion_scores_probe,
    "scoring": _scoring_probe,
    "calibration": _calibration_probe,
    "game_eval": _game_eval_probe,
    "mastery": _mastery_probe,
    "strategy": _strategy_probe,
    "exposure": _exposure_probe,
    "blindability": _blindability_probe,
    "pick_order": _pick_order_probe,
    "pool": _pool_probe,
    "bans": _bans_probe,
    "recommend": _recommend_probe,
    "winprob_state": _winprob_state_probe,
    "winprob_infer": _winprob_infer_probe,
    "form": _form_probe,
    "impact": _impact_probe,
    "lane_indices": _lane_indices_probe,
    "winprob_fit": _winprob_fit_probe,
    "coaching_metrics": _coaching_metrics_probe,
    "grid": _grid_probe,
    "coaching_findings": _coaching_findings_probe,
    "progression": _progression_probe,
    "results": _results_probe,
    "draft_parse": _draft_parse_probe,
    "draft_recommend": _draft_recommend_probe,
    "draft_bans": _draft_bans_probe,
    "blind_pick": _blind_pick_probe,
    "final_analysis": _final_analysis_probe,
    "pick_advice": _pick_advice_probe,
    "swap_advice": _swap_advice_probe,
    "duel_summary": _duel_probe,
    "snapshot": _snapshot_probe,
    "loadout_build": _loadout_build_probe,
    "loadout_target": _loadout_target_probe,
    "live_replay": live_replay.cases,
    "client_home": _client_home_probe,
    "client_draft": client_draft.cases,
    "client_loadout": client_loadout.cases,
    "client_ingame": client_ingame.cases,
    "client_data": client_data.cases,
    "client_meta": client_meta.cases,
    "client_pool": client_pool.cases,
    "client_plans": client_plans.cases,
    "client_games": client_games.cases,
    "client_progress": client_progress.cases,
    "client_lol": client_lol.cases,
}


def _encode(case: dict[str, Any]) -> bytes:
    """Sérialise un cas de façon déterministe (octets UTF-8, fin de ligne LF)."""
    text = json.dumps(case, sort_keys=True, indent=1, ensure_ascii=False) + "\n"
    return text.encode("utf-8")


def dump_probe(name: str, conn: sqlite3.Connection) -> int:
    """Réécrit `cases/<name>/` à partir de la sonde `name` ; retourne le nombre de cas."""
    target = CASES_DIR / name
    if target.exists():
        for old in target.glob("*.json"):
            old.unlink()
    target.mkdir(parents=True, exist_ok=True)
    counts: dict[str, int] = {}
    with loadout_fix.corrected():
        for item in PROBES[name](conn):
            # rest : tolérance, puis préfixe du nom du fichier
            case_input, case_output, *rest = item
            prefix = rest[1] if len(rest) > 1 else ""
            case = {
                "probe": name,
                "input": case_input,
                "output": case_output,
                "tolerance": rest[0] if rest else TOLERANCE,
            }
            index = counts.get(prefix, 0)
            (target / f"{prefix}{index:03d}.json").write_bytes(_encode(case))
            counts[prefix] = index + 1
    return sum(counts.values())


def main(probe: str | None = None) -> None:
    """Régénère les cas de la sonde `probe` (ou de toutes les sondes si `None`)."""
    names = [probe] if probe else sorted(PROBES)
    unknown = [n for n in names if n not in PROBES]
    if unknown:
        raise SystemExit(f"[ERREUR] sonde inconnue : {', '.join(unknown)}")
    uri = f"file:{PARITY_DB.resolve().as_posix()}?mode=ro"
    conn = sqlite3.connect(uri, uri=True)
    try:
        for name in names:
            count = dump_probe(name, conn)
            print(f"[OK] {name} : {count} cas dans {CASES_DIR / name}")
    finally:
        conn.close()


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else None)
