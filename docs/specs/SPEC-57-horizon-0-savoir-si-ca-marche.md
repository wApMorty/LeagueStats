# SPEC-57 — Horizon 0 : compte sur chaque partie, adhérence, écran Résultats

**Statut** : ✅ Livrée le 2026-11-10 (tâches 283 à 289). `alembic upgrade head` sur `data/db.db` et recette @pj35 en partie réelle à faire (§6, vérification de bout en bout). Arbitrages validés par @pj35 le 2026-11-10 (§2).

**Origine** : @pj35, 2026-11-10 — `/spec Horizon 0`, roadmap de `docs/AUDIT_2026_11.md` §9 (chantiers 0.2,
0.3 et 0.4 ; 0.1, la recette groupée, est soldée).

**Effort** : ~3 jours, 8 tâches (§5).

---

## 1. Constat

Mesuré le 2026-11-10 sur `data/db.db` (lecture `mode=ro`, tête Alembic `b52d1e7c9a40`) et sur le code.

- **Trois comptes, un seul est séparé.** Le joueur de chaque partie (`player_participant_id` dans
  `raw_game.participantIdentities[].player.puuid`) : `d06f7c3b…` (principal) 234 parties, `ff212dce…` 34,
  `67777b36…` 27. Seule `rank_snapshots` porte le compte (SPEC-52). `game_records` (9 colonnes) et
  `predictions` (10 colonnes) n'en ont pas.
- **Les lectures mêlent les comptes.**
  - Maîtrise : `MasteryTerm.read` (`src/analysis/mastery.py:146`) lit
    `CoachingRepository.player_champion_impacts` (`src/repositories/coaching.py:341`), toutes parties confondues.
    Impact calculé sur 229 parties du principal, 34 de `ff212dce`, 25 du smurf.
  - Coaching : `norm_values` (`coaching.py:60`, la norme du lobby sur les `NORM_WINDOW_GAMES = 50` parties
    précédentes), `player_history` (`:98`), `player_roles` (`:130`), `player_impact` (`:359`), `verdicts`
    (`:420`), `recent_games` (`:213`) lisent toute la table.
  - Calibration : `fetch_labeled_predictions` (`src/analysis/calibration.py:18`) lit toutes les lignes
    labellisées : 202 liées à une partie du principal, 20 à `ff212dce`, 10 au smurf, 71 à une partie jamais
    capturée.
- **71 prédictions labellisées orphelines** (91 avec les non labellisées) : `game_id` NULL ou absent de
  `game_records`, créées du 2026-09-01 au 2026-11-10, dont 66 avant la première capture (2026-09-28 22:47).
- **32 parties sans prédiction** (SoloQ et Flex capturées sans ligne `predictions`) : 3 le 2026-10-30, 12 le
  11-01, 4 le 11-02, 4 le 11-03, 9 le 11-07. Le 2026-10-30, SPEC-46 a ajouté la colonne `strategy` ;
  `insert_prediction` (`src/repositories/predictions.py:17`) l'écrit, échoue sur une base non migrée et ne le dit
  qu'en `[ERROR]` dans la console. Aucun contrôle de révision au démarrage : `grep -rn alembic_version src`
  ne renvoie rien, et `alembic/` n'est pas embarqué dans l'exe (`LeagueStatsCoach.spec`).
- **Aucune adhérence journalisée.** `insert_prediction` est appelé une fois par draft, à l'analyse finale
  (`src/draft/final_analysis.py:329`), avec les dix champions mais sans le mien isolé ni le conseil reçu. Le
  classement (`Analysis.results`, liste de `SearchResult(champion, win_probability, …)`) est rempli à chaque
  tick par `DraftRecommender._provide` (`src/draft/recommendations.py:518`) puis oublié.
- **L'accueil ne montre pas le résultat.** `home_view` (`src/client/home.py:261`) : axes, constats, dix
  dernières parties, carte de rang, revue du rôle. Aucun bilan de victoires par durée, par écart d'or ou par
  rang dans la session ; les tableaux de l'audit §3.2 ont été faits à la main. Les données y sont :
  `game_metrics.gold_diff_15` (284 lignes du joueur), `game_records.duration_s`, `game_creation_utc`.

## 2. Objectif et arbitrages

Chaque partie et chaque prédiction portent leur compte ; maîtrise, coaching et calibration ne lisent que le
compte joué ; chaque draft journalise le conseil n° 1 et mon pick ; l'accueil s'ouvre sur les résultats.

| Sujet | Décision |
|---|---|
| Compte lu par la maîtrise, le coaching et la calibration | **Validé (@pj35, 2026-11-10)** : le compte connecté dans le client, à défaut le dernier vu (règle de SPEC-52). Sur un compte neuf, la maîtrise part vide. |
| Axes de travail | **Validé (@pj35, 2026-11-10)** : partagés (aucune colonne dans `coaching_goals`), jugés seulement sur les parties du compte lu. |
| Norme du lobby | Une partie est comparée aux lobbys **de son propre compte** (les 50 parties précédentes du même puuid). Changement de calcul : `GRID_VERSION` 2 → 3, recalcul complet au démarrage suivant (mécanisme existant, `findings.py:166`). |
| Prédictions orphelines | **Validé (@pj35, 2026-11-10)** : rattachées au compte principal, défini par la migration comme le puuid le plus fréquent de `game_records` (`d06f7c3b…`). |
| N° 1 comparé à mon pick | **Validé (@pj35, 2026-11-10)** : le dernier classement calculé avant que mon champion soit verrouillé. |
| « Conseil suivi » | **Validé (@pj35, 2026-11-10)** : même champion que le n° 1. L'écart en points est stocké à part, pour un découpage ultérieur. |
| Accueil | **Validé (@pj35, 2026-11-10)** : Résultats en tête, axes en dessous. Les constats et la revue du rôle quittent l'accueil (ils restent sur Progression). |
| Files des tableaux de Résultats | **Validé (@pj35, 2026-11-10)** : SoloQ seule (`420`), comme les LP affichés. Flex ajoutable par la constante. |
| Session | **Validé (@pj35, 2026-11-10)** : une pause de plus de 90 min ouvre une nouvelle session (découpage de l'audit §3.2). |

## 3. Approches considérées

1. **Compte porté par le dépôt** (retenue). `CoachingRepository(db, account=puuid)` : chaque lecture ajoute
   `(? IS NULL OR g.puuid = ?)`. Un seul point de passage par appelant ; `account=None` garde le comportement
   actuel, donc les scripts de mesure et les tests existants ne changent pas.
2. **Un paramètre `puuid` par méthode.** Plus explicite, mais une vingtaine de signatures et autant d'appelants
   à toucher, avec le risque d'en oublier un. Écartée.
3. **Vue SQL filtrée par une table de session** (`current_account`). Aucune signature ne change, mais un état
   global caché dans la base, écrit par le Live Coach et lu par le client en lecture seule. Écartée.

Pour l'adhérence : colonnes dans `predictions` (une ligne par draft, déjà liée à l'issue) plutôt qu'une table
à part, qui dupliquerait la jointure avec l'issue.

## 4. Détail

### 4.1 Migration Alembic (tâche 283)

Révision après `b52d1e7c9a40`, `alembic/versions/<rev>_account_and_adherence.py`, autonome (n'importe rien de
`src/`, comme `b52d1e7c9a40`) :

- `game_records` : `ADD COLUMN puuid TEXT`, index `idx_game_records_puuid (puuid, game_creation_utc)`.
- `predictions` : `ADD COLUMN puuid TEXT`, `recommended_champion_id INTEGER`, `picked_champion_id INTEGER`,
  `adherence_gap_pts REAL` ; index `idx_predictions_puuid (puuid)`.
- Rattachement, SQL paramétré :
  1. `game_records.puuid` : puuid du participant `player_participant_id` dans `raw_game` (JSON lu en Python).
  2. `predictions.puuid` : celui de `game_records` par `game_id`.
  3. Le reste des prédictions (orphelines) : le compte principal, puuid le plus fréquent de `game_records`
     après l'étape 1, calculé dans la migration (pas de constante figée : la base de test n'a pas les vrais
     puuid).
  4. Colonnes d'adhérence : NULL (pas d'historique).
- Affiche `[DATA] game_records : N rattachées, M sans compte ; predictions : P par partie, Q au principal`.
- `downgrade` : index puis colonnes (`batch_alter_table`).
- `tests/conftest.py` (`predictions` en `:157`, `game_records` en `:177`) : colonnes et index ajoutés.

Tests `tests/test_migration_account_adherence.py` (base temporaire, comme
`tests/test_migration_rank_snapshots_puuid.py`) : montée et descente ; partie → puuid de son participant ;
prédiction liée → compte de sa partie ; orpheline → compte le plus fréquent ; `raw_game` sans le participant →
NULL.

### 4.2 Écriture du compte (tâche 284)

- `GameRecordRepository.insert_game_record(..., puuid: Optional[str] = None)` ; `GameCapture.capture_recent`
  (`src/coaching/capture.py:239`) passe le puuid du participant `match["participant_id"]` lu dans `game`
  (fonction pure `player_puuid(game: dict, participant_id: Optional[int]) -> Optional[str]` dans
  `src/coaching/capture.py`).
- `PredictionsRepository.insert_prediction(..., puuid: Optional[str] = None, recommended_champion_id=None,
  picked_champion_id=None, adherence_gap_pts=None)` ; façade `Database.insert_prediction` relayée.
- `FinalDraftAnalyzer.analyze` passe `puuid=ranked.current_puuid(self.m.lcu)` (best-effort : une exception donne
  None, la prédiction est écrite quand même).

Tests (`tests/test_coaching_capture.py`, `tests/test_final_analysis.py` ou équivalents, faux LCU) : partie
capturée avec le puuid ; prédiction avec le puuid de `current-summoner` ; LCU muet → puuid NULL, ligne écrite.

### 4.3 Lecture par compte (tâche 285)

- `CoachingRepository.__init__(self, db, account: Optional[str] = None)`. Toutes les lectures sur
  `game_records` (directes ou par jointure) filtrent `(? IS NULL OR g.puuid = ?)` : `player_history`,
  `player_roles`, `player_champion_impacts`, `player_impact`, `recent_games`, `latest_game_id`,
  `captured_game_ids`, `verdicts` (jointure `goal_verdicts.game_id`) ; `labelled_versions` filtre `predictions.puuid`. Les lectures d'une
  partie nommée (`game_record`, `game_roles`, `prediction`, `impact_rows`, `rank_after_game`) ne filtrent pas.
- `CoachingRepository.last_account() -> Optional[str]` : puuid de la partie capturée la plus récente, à défaut
  `rank_account()`.
- Norme : `norm_values(role, metric, before_utc, window, puuid: Optional[str])` ne prend que les parties du
  même puuid ; `findings.py:107` passe le puuid de la partie analysée. `coaching_config.GRID_VERSION = 3`.
- Maîtrise : `MasteryTerm.read(db, account: Optional[str] = None)` ; `MonitorLifecycle._reload_mastery`
  (`src/draft/lifecycle.py:175`) et le chargement initial passent `ranked.current_puuid(self.m.lcu)`. Toujours
  best-effort : en cas d'erreur, le terme précédent reste.
- Calibration : `fetch_labeled_predictions(db, model_version=None, account: Optional[str] = None)`.
  Appelants : écran Calibration (`src/client/data.py:562`, compte connecté ou dernier vu), rappel du Live Coach
  (`src/draft/calibration_notice.py:55` et `:171`, compte connecté), `outcome_tracker.py`.
  `scripts/calibrate_model.py` garde toutes les lignes (pas de compte).
- Client : le helper `coaching()` (`src/client/app.py:292`) construit
  `CoachingRepository(db, account=current_puuid(proxy) or <dernier vu>)` ; tous les écrans du coaching en
  héritent. Bilan console (`src/coaching/report.py:73`) : `account=repo.last_account()`.
- `src/winprob/pending.py:36`, `capture.py:135` et `:174`, `goals.py:147` (verdicts écrits pour la partie qui
  vient d'être analysée) : sans compte, inchangés.

Tests : deux comptes en base, chaque lecture filtrée ne rend que le sien ; `account=None` rend tout ; norme d'une
partie calculée sur les seules parties de son compte ; `MasteryTerm.read` par compte.

Test de régression `tests/regression/test_regression_mastery_mixes_accounts.py` : Olaf joué sur le principal
(ΔP modeste) et sur un smurf (ΔP élevé) ; la maîtrise lue pour le principal ignore les parties du smurf. Rouge
avant la tâche 285, vert après.

### 4.4 Alerte de base en retard (tâche 286)

- `src/repositories/meta.py` : `EXPECTED_DB_REVISION = "<rev de la tâche 283>"` et
  `db_revision(db) -> Optional[str]` (lecture de `alembic_version`, None si la table manque).
- Test `tests/test_db_revision.py` : `EXPECTED_DB_REVISION` égale la tête de `alembic/versions`
  (`alembic.script.ScriptDirectory`) ; chaque migration future doit donc mettre la constante à jour.
- Démarrage du Live Coach (`lol_coach.py`, à côté de l'alerte de fraîcheur) et du client : révision différente
  → `[ALERTE] Base en retard sur le code (révision X, attendue Y) : python -m alembic upgrade head`. Accueil :
  la ligne de statut existante (`home.py:294`) dit la même chose. Rien de bloquant.
- `insert_prediction` en échec : le `[ERROR]` existant devient `[ALERTE]` et cite la même commande quand
  l'erreur est `no such column`.

Test de régression `tests/regression/test_regression_db_behind_head.py` : base à une révision antérieure,
l'alerte est imprimée au démarrage. Rouge avant, vert après.

### 4.5 Journal d'adhérence (tâche 287)

- `DraftRecommender._provide`, après `analysis.results = results` (`recommendations.py:518`) : si ma cellule n'a
  pas de champion verrouillé (`champion_id` nul) et que `results` n'est pas vide, `self.m.adherence =
  {champion_id: win_probability}` dans l'ordre du classement (premier = n° 1 ; ids par l'inverse de
  `self.m.champion_id_to_name`). Sinon, la valeur précédente reste : c'est le dernier classement avant le lock.
- `_reset_for_next_game` remet `self.m.adherence = None`.
- `FinalDraftAnalyzer.analyze` : `picked_champion_id` = champion de ma cellule dans `self.m.last_draft_state` ;
  `recommended_champion_id` = premier de `adherence` ; `adherence_gap_pts = 100 × (p(n° 1) − p(mon pick))` si
  mon pick est dans le classement, sinon NULL (pick hors pool). Sans classement (aucun tick de picks), les trois
  colonnes restent NULL.
- Best-effort : tout dans le `try` existant de l'écriture de la prédiction ; aucune exception ne remonte.

Tests : n° 1 retenu = dernier classement avant le lock même si un tick suivant, après le lock, le change ; pick =
n° 1 → écart 0 ; pick hors classement → écart NULL ; aucun classement → NULL ; l'exception d'un classement
illisible n'empêche pas la prédiction.

### 4.6 Calculs des résultats (tâche 288)

Module pur `src/coaching/results.py` (aucun accès base, entrées = lignes lues par le dépôt) :

- `CoachingRepository.result_games(queue_ids) -> List[dict]` : pour le compte du dépôt, `game_id`, `created`,
  `duration_s`, `win` (équipe du participant dans `raw_game`), `gold_diff_15` (ligne `game_metrics` du joueur,
  None si absente), `champion_id`, prédiction liée (`recommended_champion_id`, `picked_champion_id`).
- `sessions(games, gap_min) -> List[List[dict]]` : découpe à plus de `gap_min` minutes entre la fin d'une partie
  et le début de la suivante.
- `by_gold(games)`, `by_duration(games)`, `by_session_rank(games)` : `[(libellé, parties, victoires)]` aux
  bornes de §2 de l'audit (±500 or ; 25 et 32 min ; parties 1 à 3, 4 et plus, 6 et plus).
- `adherence(games)` : `(suivies, victoires)` et `(non suivies, victoires)`, parties avec les deux ids seulement.
- `current_session(games, now, gap_min)` : parties, victoires et défaites de la session en cours (vide si la
  dernière partie date de plus de `gap_min`).

Constantes dans `coaching_config` (`src/config_coaching.py`) : `RESULTS_QUEUE_IDS = (420,)` (§2),
`RESULTS_SESSION_GAP_MIN = 90` (audit §3.2), `RESULTS_LAST_GAMES = 20` (audit §9, 0.4),
`RESULTS_GOLD_BAND = 500`, `RESULTS_DURATION_BOUNDS_MIN = (25, 32)`, `RESULTS_SESSION_RANKS = (4, 6)` (audit
§3.2).

Tests `tests/test_coaching_results.py` : découpage de sessions (pause de 89 et de 91 min), bornes incluses et
exclues, partie sans `gold_diff_15` hors du tableau d'or seulement, adhérence sans ids ignorée.

### 4.7 Écran Résultats à l'accueil (tâche 289)

- `home_view` : en tête, la carte de rang existante (courbe de LP du compte, `_rank_card`), la session en cours,
  les `RESULTS_LAST_GAMES` dernières parties (champion, issue, durée), puis trois tableaux (écart d'or à 15 min,
  durée, rang dans la session) et la ligne d'adhérence (« Conseil suivi : n parties, x % · non suivi : … »),
  avec le nombre de parties de chaque case. Sous 10 parties dans une case, le pourcentage est remplacé par
  « n/10 » (même convention que `trends()`).
- En dessous : les axes (`axes_view`, inchangé, seule écriture de l'accueil).
- Retirés de l'accueil : `_findings`, `_review` (et leurs blocs de gabarit). Le code reste s'il sert ailleurs,
  sinon il est supprimé.
- Gabarit `src/client/templates/accueil.html` et CSS existants ; aucune nouvelle dépendance.

Tests `tests/test_client_accueil.py` : sections présentes et dans l'ordre ; deux comptes en base, seul le compte
connecté ressort ; base vide → état vide lisible ; base non migrée → `empty_home`.

## 5. Tâches

| # | Tâche | Pts | Dépend de |
|---|---|---|---|
| 283 | Migration : `puuid` dans `game_records` et `predictions`, colonnes d'adhérence, rattachement de l'historique, `tests/conftest.py`, tests (§4.1) | 3 | — |
| 284 | Écriture du compte : `insert_game_record`, `insert_prediction`, `player_puuid`, `FinalDraftAnalyzer`, tests (§4.2) | 2 | 283 |
| 285 | Lecture par compte : `CoachingRepository(account)`, `last_account`, norme par compte et `GRID_VERSION` 3, `MasteryTerm.read`, `fetch_labeled_predictions`, client et bilan, régression, tests (§4.3) | 5 | 283 |
| 286 | Alerte de base en retard : `EXPECTED_DB_REVISION`, test contre la tête Alembic, alertes au démarrage et à l'accueil, régression (§4.4) | 2 | 283 |
| 287 | Journal d'adhérence : n° 1 avant le lock, pick, écart, tests (§4.5) | 3 | 284 |
| 288 | `src/coaching/results.py`, `result_games`, constantes, tests (§4.6) | 3 | 285, 287 |
| 289 | Écran Résultats à l'accueil, axes en dessous, constats et revue retirés, tests (§4.7) | 3 | 288 |
| 290 | Clôture : `CHANGELOG.md`, statut de cette spec, README des specs, `TODO.md` ; `alembic upgrade head` sur `data/db.db` et recette laissés à @pj35 | 1 | 286, 289 |

## 6. Critères d'acceptation

1. `python -m pytest tests/ -v` vert, avec les tests des tâches 283 à 289.
2. Sur une copie de `data/db.db` : `python -m alembic upgrade head`, `downgrade -1`, `upgrade head` passent.
3. Sur la copie migrée : `SELECT COUNT(*) FROM game_records WHERE puuid IS NULL` vaut 0 ;
   `SELECT puuid, COUNT(*) FROM game_records GROUP BY puuid` donne 234 / 34 / 27 (ou plus, parties capturées
   depuis le 2026-11-10) ; `SELECT COUNT(*) FROM predictions WHERE puuid IS NULL` vaut 0.
4. `grep -rn "CoachingRepository(db)" src/client` ne renvoie rien (tous les écrans passent par `coaching()`).
5. `python -m pytest tests/test_db_revision.py -v` vert : `EXPECTED_DB_REVISION` égale `alembic heads`.
6. `grep -n "RESULTS_" src/config_coaching.py` montre les six constantes de §4.6, et aucune de leurs valeurs
   n'apparaît en dur dans `src/coaching/results.py`.
7. Les deux tests de régression (§4.3, §4.4) sont rouges sur le code d'avant leur tâche et verts après.
8. `CHANGELOG.md` (`[Unreleased]`), statut de cette spec, `docs/specs/README.md` et `TODO.md` à jour.

**Vérification de bout en bout** (@pj35) : `alembic upgrade head`, lancer `python lol_coach.py --client`, jouer
une draft classée et la partie. Puis `SELECT puuid, recommended_champion_id, picked_champion_id,
adherence_gap_pts FROM predictions ORDER BY id DESC LIMIT 1` : quatre valeurs non nulles (écart NULL seulement
si le pick est hors pool) ; l'accueil s'ouvre sur les résultats du compte connecté ; connecté sur un autre
compte, l'accueil, la Progression et la Calibration changent.

## 7. Hors périmètre

- ❌ Sélecteur de compte dans le client : le compte lu est celui qui est connecté (SPEC-52).
- ❌ Stocker le Riot ID ou une table `accounts` : aucun écran ne nomme le compte.
- ❌ Collecte de `crawl.db` par voisinage de rang (audit §4.4, dernier point) : touche au moteur de draft, gelé.
- ❌ Garde-fou de session et coût par champion : chantiers 1.1 et 1.4, qui liront `results.py`.
- ❌ Adhérence des bans : le journal ne porte que le pick.
