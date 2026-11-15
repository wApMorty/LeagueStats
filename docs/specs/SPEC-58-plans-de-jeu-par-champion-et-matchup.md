# SPEC-58 — Plans de jeu par champion et par matchup

**Statut** : 🟠 Tâches 291 à 296 livrées le 2026-11-15 ; migration `c4e9a1f7b2d3` appliquée sur `data/db.db` et 51 fiches champion top importées (résumés des « Reference Points » de TLA, source notée sur chaque fiche). Restent la clôture 297 : `--recompute-only` pour les indices de lane, puis la recette en draft réelle par @pj35 (§6). Arbitrages validés par @pj35 le 2026-11-15 (§2).

**Origine** : @pj35, 2026-11-15 — « définir des stratégies pour chaque champion et chaque matchup. Au-delà
du build, un plan de jeu : la prio au niveau 1, 2, 3, crash vague 2, 3 ou 5, et une stratégie générale en mid
game », en s'appuyant sur Top Lane Academy, WTL, Coach Chippys et Coach Looca.

**Effort** : ~4 jours, 7 tâches (§5). Chantier 1.6 de l'horizon 1 (`TODO.md`).

---

## 1. Constat

**Ce qui existe.** Le Live Coach propose un build adapté au duel (runes, objets, compétences, SPEC-15, 31,
38, 56 : `src/draft/loadout.py`, colonne loadout de la draft chargée par `src/client/static/runes.js:51` via
`/draft/loadout`, bloc build de l'écran En partie, `src/client/en_partie.py:325`). Aucun plan de jeu :
`grep -rniE "plan de jeu|game ?plan|crash|wave" src` ne trouve rien qui s'en approche (2026-11-15).

**Les sources demandées n'en font qu'une.** WTL est We Teach League, éditeur de Top Lane Academy (TLA).
Chippys en est le head coach (main Olaf, 1 050+ VODs coachées), Looca un coach Challenger EUW (main Aatrox).
Constats du 2026-11-15, d'après les pages publiques du site :

- TLA est un abonnement (39 $/mois). Il donne 21 guides de champions top : Aatrox, Ambessa, Camille, Cho'Gath,
  Darius, Fiora, Garen, Gwen, Irelia, Jax, Jayce, Kayle, Mordekaiser, Olaf, Ornn, Renekton, Riven, Sett, Sion,
  Urgot, Zaahen. Chaque guide a quatre blocs : identité et repères, build et runes, séquences early et mid game,
  teamfight. Aucun guide de matchup n'est visible publiquement, et aucun contenu de guide n'est libre.
- `robots.txt` n'interdit aucun chemin (`Disallow:` vide, `Crawl-delay: 10`). Les CGU
  (`weteachleague.com/terms-of-service/`, 2025-08-03) autorisent le téléchargement à usage personnel non
  commercial, sous licence mono-utilisateur. Elles interdisent reproduction, distribution et partage, et ne
  disent rien du scraping.
- Contenu gratuit : la chaîne YouTube `@CoachChippys`, avec notamment « WAVE CONTROL GUIDE - Master the First
  3 Waves » (crash de la vague 2, crash de la vague 3) et « The NUMBER 1 RULE for 3 Wave Crashing ». Elle fixe
  le vocabulaire de la §4.1 ; on ne la cite pas au-delà.

**Les données mesurables.** `data/crawl.db` contient 13 804 parties avec timeline minute par minute : niveau,
XP, CS, or, position, plus les événements kills, bâtiments et monstres épiques. Les achats d'objets et les
plaques n'y figurent pas. Mesures du 2026-11-15 (script de session, reproduit par la tâche 292) :

- Top : 13 203 parties exploitables, 163 champions, 2 830 paires. 51 champions ont au moins 100 parties, mais
  seules 21 paires en ont au moins 30. Une statistique paire par paire n'a donc pas de puissance.
- Modèle additif : effet de chaque champion rétréci (`somme / (n + 30)`), écart prédit = effet(moi) −
  effet(lui). Il est appris sur les `game_id` pairs et jugé sur les impairs. Gain de MSE hors échantillon
  contre la prédiction nulle :

| Poste | CS à 5 min | Kills en lane avant 6 min | XP à 3 min | Niveau 2 atteint à 2:00 |
|---|---:|---:|---:|---:|
| top | +14,0 % | +2,3 % | +1,9 % | +0,2 % |
| middle | +14,2 % | +2,1 % | +1,6 % | −0,6 % |
| bottom | +9,0 % | +1,0 % | +0,9 % | +0,9 % |
| jungle | +0,6 % | +0,7 % | +9,5 % | +0,1 % |
| support | +5,9 % | −0,2 % | +1,1 % | +1,2 % |

Le CS à 5 min sert d'indicateur de qui tient la vague (la prio) ; il est bien prédit en lane. Les kills avant
6 min et l'XP à 3 min portent un signal faible mais positif. « Niveau 2 à 2:00 » n'apporte rien : les images
sont à la minute, trop grossières pour dater un niveau 2. La prio aux niveaux 1 à 3 ne se mesure donc pas
directement. Elle reste une saisie, et l'indice CS à 5 min la recoupe.

`champions.id` vaut le `championId` de Riot (Olaf = 2, Cho'Gath = 31, MonkeyKing = 62, vérifié dans
`data/db.db`) : les parties de `crawl.db` se rattachent aux champions sans table de correspondance.

## 2. Objectif et arbitrages

Pour chaque champion du pool et chacun de ses matchups : une fiche de plan de jeu (prio par niveau, plan de
vagues, menaces, mid game), saisie par @pj35. L'outil y joint des indices mesurés sur `crawl.db` et l'affiche
en draft et en partie.

| Sujet | Décision |
|---|---|
| Source du contenu | **Validé (@pj35, 2026-11-15)** : fiches saisies (TLA, notes, VODs) et indices mesurés sur `crawl.db`. Pas de génération par LLM. |
| Guides TLA | **Validé (@pj35, 2026-11-15)** : aucun scraper TLA dans le code. Une fois, @pj35 se connecte lui-même dans le navigateur intégré (Claude ne saisit jamais d'identifiants). Claude lit les guides des champions du pool et en tire des brouillons de fiches courts, reformulés, que @pj35 valide (tâche 296). Usage personnel, conforme aux CGU §3 et §12. |
| Place dans la roadmap | **Validé (@pj35, 2026-11-15)** : chantier 1.6 de l'horizon 1, après 1.1. Il vise les parties perdues hors draft (audit 2026-11) ; ce n'est pas un terme du moteur, le gel du moteur tient. |
| Granularité | **Validé (@pj35, 2026-11-15)** : une fiche par (champion, poste), une fiche par (champion, adversaire, poste). Une rubrique remplie dans la fiche matchup remplace celle de la fiche champion ; une rubrique vide hérite de la fiche champion. |
| Rubriques | **Validé (@pj35, 2026-11-15)** : prio aux niveaux 1, 2, 3 ; plan de vagues ; menaces et fenêtres ; mid game. La fiche champion ajoute identité et pics de puissance. |
| Stockage | **Validé (@pj35, 2026-11-15)** : table `game_plans` dans `db.db` (migration Alembic), sauvegardée avec les backups existants. Les indices vont dans `db_meta`, comme l'ordre de pick (SPEC-53). |
| Postes | **Validé (@pj35, 2026-11-15)** : tous, même schéma ; indices calculés pour chaque poste. |
| Affichage | **Validé (@pj35, 2026-11-15)** : draft (colonne loadout, dès qu'un champion est survolé ou locké), écran En partie, écran d'édition « Plans de jeu ». Pas de rappel post-game. |
| Indices affichés | **Validé (@pj35, 2026-11-15)** : CS à 5 min, kills en lane avant 6 min, XP à 3 min. Un indice ne s'affiche pour un poste que si son gain hors échantillon, recalculé à chaque mise à jour, atteint `LANE_INDEX_MIN_GAIN`. « Niveau 2 à 2:00 » est écarté (§1). |
| Valeurs du plan de vagues | **Validé (@pj35, 2026-11-15)** : `crash_2`, `crash_3`, `crash_5`, `slow_push` (slow push sans crash fixé), `freeze`, `let_push` (laisser pousser, jouer sous sa tour), plus une note libre. |
| Seuil d'affichage d'un indice | **Validé (@pj35, 2026-11-15)** : `LANE_INDEX_MIN_GAIN = 0.01` (gain de MSE de 1 %). Top garde alors les trois indices, la jungle garde seulement l'XP à 3 min. |

## 3. Approches considérées

1. **Saisie et indices mesurés (retenue).** @pj35 écrit les fiches ; l'outil n'invente rien, il mesure ce
   que `crawl.db` permet (§1) et l'affiche avec son échantillon. Coût : la saisie. Les brouillons tirés de TLA
   (tâche 296) l'amorcent pour le pool top.
2. **Saisie seule.** Le plus court, mais rien ne recoupe la prio saisie. L'indice CS à 5 min coûte une tâche
   et prédit 14 % de la variance en top.
3. **Plan généré (LLM ou règles sur le kit).** Il couvrirait les 25 000 matchups sans saisie, mais il est
   invérifiable. La mémoire du projet rejette les heuristiques sans métrique (items vs matchups indirects,
   2026-09-25).

Également écarté : un importeur TLA automatique avec le cookie de session de @pj35. Il stockerait la copie
intégrale d'un contenu sous licence mono-utilisateur, que les CGU (§12) interdisent de reproduire, et il
dépend du DOM.

## 4. Détail

### 4.1 Table `game_plans` (migration Alembic, tâche 291)

Nouvelle révision, `down_revision = "f3a8c2d61e57"`.

```sql
CREATE TABLE game_plans (
    id INTEGER PRIMARY KEY,
    champion INTEGER NOT NULL,          -- champions.id (= championId Riot)
    role TEXT NOT NULL,                 -- top | jungle | middle | bottom | support
    opponent INTEGER NOT NULL DEFAULT 0,-- 0 : fiche champion ; sinon champions.id de l'adversaire
    identity TEXT,                      -- fiche champion : identité, repères
    power_spikes TEXT,                  -- fiche champion : pics de puissance
    prio_1 TEXT CHECK (prio_1 IN ('moi', 'lui', 'egal')),
    prio_2 TEXT CHECK (prio_2 IN ('moi', 'lui', 'egal')),
    prio_3 TEXT CHECK (prio_3 IN ('moi', 'lui', 'egal')),
    prio_note TEXT,
    wave_plan TEXT CHECK (wave_plan IN ('crash_2', 'crash_3', 'crash_5', 'slow_push', 'freeze', 'let_push')),
    wave_note TEXT,
    threats TEXT,                       -- sorts à esquiver, fenêtres de trade, pic adverse
    mid_game TEXT,                      -- split, groupe, side, TP, objectifs
    source TEXT,                        -- « TLA (résumé) », « perso », « VOD du 2026-11-20 »…
    updated_utc TEXT NOT NULL,
    UNIQUE (champion, role, opponent)
);
```

Pas de clé étrangère : `opponent = 0` ne référence aucun champion. Rubriques vides = `NULL`.

### 4.2 Dépôt `src/repositories/game_plans.py` (tâche 291)

```python
WAVE_PLANS: Tuple[str, ...]          # les six valeurs, dans l'ordre d'affichage
WAVE_LABELS: Dict[str, str]          # "crash_2" -> "Crash vague 2", …, "let_push" -> "Laisser pousser"
PRIO_LABELS: Dict[str, str]          # "moi" -> "Moi", "lui" -> "Lui", "egal" -> "Égal"

@dataclass
class GamePlan:
    champion: int; role: str; opponent: int
    identity, power_spikes, prio_1, prio_2, prio_3, prio_note, wave_plan, wave_note,
    threats, mid_game, source: Optional[str]
    inherited: FrozenSet[str]        # rubriques venues de la fiche champion (résolution seulement)

def get_plan(conn, champion: int, role: str, opponent: int = 0) -> Optional[GamePlan]
def save_plan(conn, plan: GamePlan) -> None        # upsert (UNIQUE), updated_utc = maintenant
def delete_plan(conn, champion: int, role: str, opponent: int) -> None
def list_plans(conn, role: str, champions: Sequence[int]) -> List[GamePlan]
def resolve(conn, champion: int, role: str, opponent: Optional[int]) -> Optional[GamePlan]
    """Fiche matchup complétée par la fiche champion rubrique par rubrique (`inherited` dit lesquelles) ;
    la fiche champion seule sans adversaire ou sans fiche matchup ; None si aucune des deux."""
```

SQL paramétré. Une valeur hors des CHECK lève `ValueError` avant l'écriture.

### 4.3 Indices mesurés `src/analysis/lane_indices.py` (tâche 292)

```python
METRICS = ("cs_5", "kills_6", "xp_3")

def lane_rows(game: dict, timeline: dict) -> Dict[str, Tuple[int, int, Dict[str, float]]]
    """Poste -> (championId bleu, championId rouge, écarts bleu − rouge). Postes par
    `metrics.participant_roles`. Exclut remake, timeline de moins de 7 images, poste ambigu.
    cs_5 : minionsKilled à l'image 5 ; xp_3 : xp à l'image 3 ; kills_6 : kills de l'un sur l'autre
    avant 6:00, moins l'inverse."""

def compute(crawl_path: Path) -> Dict[str, Any]
    """Lit `crawl_games` (raw non vide), apprend les effets sur les game_id pairs, mesure le gain de MSE
    sur les impairs, puis réapprend les effets sur toutes les parties. Rend
    {"computed_utc", "games": {poste: n}, "gain": {poste: {métrique: gain}},
     "effects": {poste: {str(championId): {métrique: [effet, n]}}}}."""

def expected(indices: dict, role: str, champion: int, opponent: int) -> List[Dict[str, Any]]
    """Pour chaque métrique dont gain[role] >= LANE_INDEX_MIN_GAIN : {"metric", "label", "value"
    (effet(moi) − effet(lui)), "n_me", "n_them"}. Liste vide si un des deux champions est absent."""
```

Effet d'un champion = somme de ses écarts (vus de son côté) / (n + `LANE_INDEX_SHRINK_K`). Pipeline : étape
**4d** de `src/pipeline.py`, juste après l'ordre de pick, best-effort comme lui (une exception est journalisée
et n'écrit pas la clé). Elle écrit `db_meta["lane_indices"]` (JSON) et une ligne de log
`lane_indices recalculé: N parties top, gain cs_5 top +14,0 %`. `crawl.db` absent : étape sautée, log `[INFO]`.

### 4.4 Constantes (`src/config_constants.py`, nouvelle classe `GamePlanConfig`, instance `game_plan_config`)

| Constante | Valeur | Origine |
|---|---|---|
| `LANE_INDEX_SHRINK_K` | `30` | Rétrécissement de la mesure du 2026-11-15 (§1) |
| `LANE_INDEX_MIN_GAIN` | `0.01` | Validé (@pj35, 2026-11-15) : gain de MSE minimal pour afficher un indice |
| `LANE_INDEX_MIN_FRAMES` | `7` | Image 6 requise pour les kills avant 6:00 |
| `LANE_INDEX_LABELS` | `{"cs_5": "CS à 5 min", "kills_6": "Kills en lane avant 6 min", "xp_3": "XP à 3 min"}` | Libellés |

### 4.5 Écran « Plans de jeu » (tâche 293)

Routeur `APIRouter` dans `src/client/game_plans.py` (le premier, dans l'esprit du chantier 3.1), inclus par
`app.py` ; entrée `NavItem("plans", "Plans de jeu", …, "/plans")` dans le groupe « Partie », après « Pool ».

- `GET /plans?role=top` : sélecteur de poste (défaut : `load_meta_lane()`), puis les champions du pool
  désigné pour ce poste (`pools_by_role`, repli sur le pool système du rôle comme SPEC-44). Pour chacun : la
  fiche champion (formulaire), la liste de ses fiches matchup, et « Ajouter un matchup » avec un `<select>`
  des adversaires de `matchups` pour ce champion et cette lane, triés par pickrate décroissant.
- `POST /plans` (formulaire htmx) : enregistre une fiche, rend le fragment de la fiche. `prio_*` et
  `wave_plan` en `<select>` (vide = `NULL`), le reste en `<textarea>`.
- `POST /plans/supprimer` : supprime une fiche matchup (pas la fiche champion, qu'on vide).
- Chaque fiche matchup affiche en tête les indices mesurés (`expected`), avec leur échantillon :
  « CS à 5 min : +4,2 pour toi (Olaf 1 170 parties, Sion 653) ».

Templates `plans.html` et `partials/plan_card.html`. Police ≥ 13 px pour tout chiffre (audit 2026-11).

### 4.6 Draft (tâche 294)

`GET /draft/plan?champion_id=` rend `partials/plan_compact.html` : `resolve(champion, local_role, versus)`
avec les noms tirés du snapshot (`local_role`, `versus` → id via `champions`), et les indices si `versus` est
connu. `runes.js` le charge sous la page de runes, au même moment que `/draft/loadout` (survol ou lock, et à
chaque changement de signature de la colonne). Format compact : une ligne « Niv. 1 Moi · Niv. 2 Égal · Niv. 3
Lui · Crash vague 3 », puis menaces et mid game repliés (`<details>`). Sans fiche : « Pas de plan pour
Olaf contre Sion — l'écrire » (lien vers `/plans?role=top`), avec les indices s'ils existent. Toute erreur
renvoie un fragment vide : la colonne loadout ne doit jamais casser (règle du Live Coach).

### 4.7 En partie (tâche 295)

`FinalAnalysis` gagne `plan: Optional[Dict[str, Any]] = None`, rempli en fin de draft par
`_plan_of(monitor)`, best-effort comme `_loadout_of` (`src/draft/final_analysis.py:446`). Il contient la fiche
résolue (`asdict`), les libellés, les indices, mon champion et le vis-à-vis. `en_partie_view` passe
`plan_view(analysis)` au template ; `partials/en_partie_stage.html` affiche un bloc « Plan de jeu » à côté du
build, toutes rubriques dépliées, en vérifiant les deux tailles de fenêtre (1280 × 800 et 1906 × 972). Sans
plan : rien, pas de bloc vide.

### 4.8 Tests (`tests/`, hermétiques)

- `test_game_plans_repository.py` : upsert, unicité, héritage rubrique par rubrique (`inherited`), CHECK →
  `ValueError`, `resolve` sans aucune fiche → `None`.
- `test_lane_indices.py` : `crawl.db` temporaire rempli par `winprob.crawl.store_game` avec des timelines
  synthétiques. Champion A toujours +10 CS à 5 min contre B : effet signé, rétréci (valeur exacte avec K),
  gain > 0 ; remake et timeline courte exclus ; métrique sous le seuil absente d'`expected`.
- `test_pipeline.py` : étape 4d en échec → pipeline vert, clé non écrite.
- Client (`TestClient`, base temporaire) : `/plans` liste le pool du poste ; `POST /plans` puis relecture ;
  `/draft/plan` sans snapshot → 200 vide ; `en_partie_view` avec et sans `plan`.

## 5. Tâches

| # | Tâche | Pts | Dépend de |
|---|---|---|---|
| 291 | Migration `game_plans`, dépôt `src/repositories/game_plans.py`, tests | 3 | — |
| 292 | `src/analysis/lane_indices.py`, étape 4d du pipeline, `GamePlanConfig`, tests | 5 | — |
| 293 | Écran « Plans de jeu » : routeur, templates, navigation, tests | 5 | 291, 292 |
| 294 | Draft : `/draft/plan`, fragment compact chargé par `runes.js`, tests | 3 | 291, 292 |
| 295 | En partie : `FinalAnalysis.plan`, bloc « Plan de jeu », tests | 3 | 291, 292 |
| 296 | Fiches de départ : @pj35 connecté dans le navigateur intégré, brouillons résumés des guides TLA du pool top, validés puis saisis par l'écran (aucun code) | 2 | 293 |
| 297 | Clôture : CHANGELOG, statuts, `alembic upgrade head` et recette à @pj35 | 1 | 294, 295, 296 |

Total : 22 pts.

## 6. Critères d'acceptation

1. `python -m pytest tests/ -v` vert, avec les tests de la §4.8.
2. `python -m alembic upgrade head` puis `sqlite3 data/db.db ".schema game_plans"` montre la table de la §4.1 ;
   `python -m alembic downgrade -1` la retire.
3. `grep -rn "f\"" src/repositories/game_plans.py src/analysis/lane_indices.py` ne trouve aucune requête SQL
   en f-string.
4. `python -c "from pathlib import Path; from src.analysis.lane_indices import compute; g = compute(Path('data/crawl.db'))['gain']['top']; assert g['cs_5'] > 0.05 and g['kills_6'] > 0, g"`
   passe (mesure du 2026-11-15 : 0,140 et 0,023 ; `crawl.db` ne garde que le patch en cours, vérifier
   `games["top"]` avant de conclure en début de patch).
5. Après `python scripts/update_all.py --recompute-only`, `sqlite3 data/db.db "select length(value) from
   db_meta where key='lane_indices'"` rend une valeur non nulle.
6. Toutes les valeurs de réglage de la §4.4 sont dans `src/config_constants.py`
   (`grep -n "LANE_INDEX" src/config_constants.py`), aucune en dur ailleurs.
7. `GET /plans?role=top` liste les champions du pool top ; une fiche saisie y est relue après rechargement.
8. Une fiche matchup sans `mid_game` affiche celui de la fiche champion, marqué comme hérité.
9. `/draft/plan` ne lève jamais : un snapshot absent, un champion inconnu ou une base sans `game_plans`
   rendent un fragment vide (test dédié).
10. Aucun fichier de `src/` ne contient d'URL `weteachleague.com` ni de code de connexion à TLA
    (`grep -rn weteachleague src` vide).
11. `CHANGELOG.md` (`[Unreleased]`), statut de cette spec, `docs/specs/README.md` et `TODO.md` (1.6) à jour.

**Vérification de bout en bout** : `alembic upgrade head`, puis `--recompute-only`. Saisir sur `/plans` une
fiche Olaf et une fiche Olaf contre Sion. Dans une draft réelle top : survoler Olaf avec Sion en face, la
colonne loadout montre la prio, le crash prévu et les indices. En partie : le bloc « Plan de jeu » s'affiche
à côté du build, aux deux tailles de fenêtre.

## 7. Hors périmètre

- ❌ Scraper ou importeur TLA dans le code, saisie d'identifiants par Claude (§2, CGU §12).
- ❌ Plan généré par LLM ou par règles sur le kit : invérifiable (§3).
- ❌ Statistiques paire par paire : 21 paires top seulement ont 30 parties (§1). Le modèle additif suffit
  jusqu'à l'archive multi-patch (chantier 2.1), qui pourra les rouvrir.
- ❌ Prio par niveau mesurée : images à la minute, « niveau 2 à 2:00 » sans gain (§1). Positions par minute
  pour mesurer la poussée de la vague : non mesuré, à rouvrir avec 2.1.
- ❌ Rappel du plan au post-game et comparaison plan/réalité : non retenu par @pj35 le 2026-11-15.
- ❌ Plan dans le moteur de draft (classement, Arbre) : le moteur est gelé.
- ❌ Fiches par archétype adverse (tank, duelliste…) : granularité champion + matchup retenue.
