# SPEC-60 — Trois builds OneTricks dans le shop, classées par leur avantage au duel

**Statut** : 🟠 Implémentée le 2026-11-29 (tâches 302 et 303) ; reste la recette en draft réelle (tâche 304). Rédigée le 2026-11-29, tous les arbitrages validés par @pj35 le 2026-11-29 (§2).

**Origine** : @pj35, 2026-11-29 — « Plutôt que d'afficher des variantes dans le shop, il faudrait qu'on importe
plusieurs builds OneTricks à chaque game. Disons le Top 3, trié par p_matchup. » Précisé en interview :
p_matchup est « un taux, l'avantage de la build dans le matchup », soit la part de la build au duel divisée par sa
part en général.

**Effort** : ~1,5 jour, 3 tâches (§5, 9 pts).

---

## 1. Constat

Lecture du code et de quatre pages OneTricks réelles le 2026-11-29 (Malphite top, Malphite top contre Nasus,
Teemo top, Teemo top contre Darius).

- **Un seul set d'objets, rempli de variantes.** `pick_build` (`src/draft/loadout.py:374`) lit l'onglet ALL
  (`firstItemStats["all"]["all"]`) et `_item_blocks` (`src/draft/loadout.py:256`) en tire un set de sept blocs :
  Départ, Autres départs, Core (bottes à leur rang), Autres bottes, Composants, Situationnels, Autres cores.
  `_apply_items` (`src/draft/loadout_lcu.py:67`) l'écrit comme l'unique set « LS <champion> <lane> ».
- **OneTricks publie déjà des builds complètes, une par premier objet terminé.** `firstItemStats["all"]` contient,
  en plus de `"all"` et de `"top"` (l'id du premier objet le plus joué), un onglet par premier objet (6 pour
  Malphite top). Chaque onglet a les 18 clés de l'onglet ALL (départ, cores, chemin du core, bottes, runes, sorts,
  compétences) et une clé de plus, `playrate` : la part des parties de la page qui commencent par cet objet. Les
  parts internes à un onglet (`popCore`, `startingItems`…) sont des parts **de toutes les parties de la page** :
  le core Sunfire + Thornmail pèse 13,3 % de la page et 47 % de l'onglet Sunfire (13,3 / 28,3).
- **`_trim` (`src/draft/loadout.py:113`) ne garde que l'onglet ALL** : les onglets sont lus par la requête mais
  jetés. Les garder porte `firstItemStats` de 6 à 8 Ko à 29 à 32 Ko par page en cache. Aucune requête de plus
  (ADR-003 : deux pages par draft).
- **Le duel publie ses propres onglets** sur 40 parties (`patchStats["all"]`), dont des premiers objets absents
  de la page générale. Classement au ratio part au duel ÷ part générale, un premier objet absent en général majoré
  comme dans `_significant` (`src/draft/loadout.py:500`) : `max(min(plus petite part publiée, masse non publiée),
  1 / parties générales)`.

  | Duel | Majorant | Onglets du duel au ratio (parties du duel, page qui porte le contenu) |
  |---|---|---|
  | Malphite contre Nasus | 7,0 % | Thornmail 3,43 (10, duel) · Iceborn Gauntlet 1,56 (4, duel) · Frozen Heart 1,35 (4, général) · Sunfire Aegis 1,02 (12, général) · Hollow Radiance 0,66 (3) · Malignance 0,35 (2) |
  | Teemo contre Darius | 1,5 % | Dusk and Dawn 2,02 (6, général) · Dead Man's Plate 1,80 (1, duel) · Statikk Shiv 0,94 (27) · Liandry's Torment 0,74 (2) · Nashor's Tooth 0,71 (1) |

  Sans duel, les trois onglets les plus joués : Malphite top Sunfire Aegis 28 %, Malignance 14 %, Hollow
  Radiance 11 % ; Teemo top Statikk Shiv 72 %, Dusk and Dawn 8 %, Liandry's Torment 7 %.
- **Aucun winrate par build n'est publié** : `matchupSummary.selected` donne le winrate du duel entier, et
  `matchHistory` (40 parties au duel) n'est pas gardé par `_trim`.
- **Les écrans lisent le set n° 1 seulement** : la colonne loadout de la draft (`_items`,
  `src/client/draft_loadout.py:164`, blocs Départ, Core, Bottes) et l'écran En partie (`build_view`,
  `src/client/en_partie.py:357`, blocs et prochain objet tirés de `item_blocks` et `boots`).
- **L'affinage au duel substitue aujourd'hui des objets** (SPEC-15 §3.2.1, SPEC-31, SPEC-56) : départ, core
  (plancher `LOADOUT_CORE_MIN_GAMES` = 9), bottes, items sur-représentés en tête des Situationnels ou des Autres
  cores (`adapt_to_matchup`, `src/draft/loadout.py:615`). Le même test binomial affine la keystone, les runes, les
  sorts et l'ordre des compétences.

## 2. Objectif et arbitrages

À chaque draft, le shop reçoit trois sets d'objets « LS », un par build OneTricks (onglet par premier objet),
classés par l'avantage de la build au duel ; chaque set ne contient que sa build, sans variantes.

| Sujet | Décision |
|---|---|
| Classement (« p_matchup ») | **Validé (@pj35, 2026-11-29)** : ratio part de l'onglet au duel ÷ part du même onglet en général. Un onglet absent en général prend le majorant de §1. Conséquence acceptée : la build la plus jouée peut sortir du top 3 (Sunfire, 29 % contre Nasus, est 4e). |
| Sans page du duel | **Validé (@pj35, 2026-11-29)** : adversaire pas encore locké, page indisponible ou lane ambiguë : les trois onglets les plus joués de la page générale. Le lock de l'adversaire réimporte les sets au ratio (principe actuel de la build cible, `src/draft/loadout_import.py:132`). |
| Plancher | **Validé (@pj35, 2026-11-29)** : un onglet du duel n'entre au classement qu'avec 3 parties au duel au moins (`round(playrate × parties du duel)`). S'il en reste moins de trois, on complète par les onglets généraux les plus joués, sans doublon. |
| Contenu d'un set | **Validé (@pj35, 2026-11-29)** : lu sur l'onglet de la page générale (500 parties) s'il existe, sinon sur l'onglet du duel. |
| Blocs d'un set | **Validé (@pj35, 2026-11-29)** : Départ, Core avec les bottes à leur rang (SPEC-56), Situationnels (suites du core de l'onglet, SPEC-31). Autres départs, Autres bottes, Composants et Autres cores disparaissent. |
| Runes et sorts | **Validé (@pj35, 2026-11-29)** : inchangés, une page « LS » lue sur l'onglet ALL et affinée au duel ; l'écran des trois pages de runes (SPEC-38) reste le moyen d'en changer. |
| Affinage des objets au duel | **Validé (@pj35, 2026-11-29)** : retiré. Le set est choisi pour le duel, son contenu est l'onglet tel quel. L'affinage reste pour la keystone, les runes, les sorts et l'ordre des compétences. |
| Écrans | **Validé (@pj35, 2026-11-29)** : la colonne loadout de la draft et l'écran En partie (prochain objet compris) suivent le set n° 1. |

## 3. Approches considérées

1. **Trois sets, un par onglet OneTricks (retenue).** Le shop de League propose déjà un sélecteur de sets par
   champion ; chaque set est une build cohérente que les one-tricks jouent vraiment. Aucune requête de plus, et le
   code des blocs se simplifie (quatre blocs et deux paramètres de moins dans `_item_blocks`).
2. **Un set, un bloc par build** (« Build 1 », « Build 2 »…). Un seul set à écrire, mais c'est le principe des
   variantes que @pj35 veut quitter : tout est dans la même liste.
3. **Trois sets et trois pages de runes.** Runes cohérentes avec chaque set, mais trois emplacements de pages pris
   au joueur, refusés quand le compte n'en a pas assez (`_apply_runes`, `src/draft/loadout_lcu.py:51`) ; SPEC-38
   couvre déjà le choix de la page. Écartée en interview.

## 4. Détail

### 4.1 `src/draft/loadout.py`

- **`_trim`** garde tous les onglets : `"firstItemStats": {"all": {key: tab for key, tab in
  page["firstItemStats"]["all"].items() if key != "top"}}`. Le reste ne change pas (`matchupSummary` de
  SPEC-59 compris).
- **Nouvelle dataclass** :

  ```python
  @dataclass(frozen=True)
  class ItemSet:
      """Un set d'objets écrit dans le client : une build OneTricks (onglet par premier objet)."""

      first_item: int
      blocks: Tuple[Tuple[str, Tuple[int, ...]], ...]  # (titre, items), comme Build.item_blocks
      share: float  # playrate de l'onglet sur la page générale (au duel s'il n'y est pas publié)
      ratio: Optional[float]  # part au duel ÷ part générale ; None sans duel
      duel_games: Optional[int]  # parties du duel de l'onglet ; None sans duel
  ```

  `Build` gagne `item_sets: Tuple[ItemSet, ...] = ()`. `Build.item_blocks` reste le contenu du set n° 1 (les
  écrans et `state()` n'en lisent pas d'autre) ; `path_games` et `boots` se lisent aussi sur l'onglet du set n° 1.
- **`_tabs(page) -> Dict[int, dict]`** : onglets par premier objet (clés numériques de `firstItemStats["all"]`),
  `{}` si la page n'en publie pas (fixtures antérieures à cette spec).
- **`rank_builds(general, duel=None, count=draft_config.LOADOUT_ITEM_SETS) -> List[ItemSet]`** :
  - sans `duel` (ou duel sans onglets) : onglets généraux par `playrate` décroissant ;
  - avec `duel` : onglets du duel avec `round(playrate × parties du duel) >= LOADOUT_BUILD_MIN_DUEL_GAMES`, par
    ratio décroissant (majorant de §1 pour un onglet absent en général) ; complétés jusqu'à `count` par les
    onglets généraux les plus joués, sans doublon de premier objet (le complément a `ratio` et `duel_games` à
    None) ;
  - contenu : onglet général s'il existe, sinon onglet du duel, passé à `_set_blocks` avec les parties de sa page ;
  - page générale sans onglets : un seul `ItemSet` lu sur l'onglet ALL (`first_item` = premier objet de son core) ;
  - toute structure inattendue d'un onglet le saute ; jamais d'exception (boucle de draft).
- **`_set_blocks(stats, games) -> tuple`** remplace `_item_blocks` : Départ, Core (bottes à leur rang via
  `_boots_sequence` et `_boots_rank`), Situationnels (`_read_path`, repli `popularItems`, plafond
  `LOADOUT_SITUATIONAL_ITEMS`, sans doublon hors départ). Les pourcentages des titres sont **internes à l'onglet** :
  part de l'option ÷ `playrate` de l'onglet (1 pour l'onglet ALL), ex. « Core (47 %, bottes 83 %) ».
- **`pick_build(page)`** : runes, sorts et compétences inchangés (onglet ALL) ; `item_sets = rank_builds(page)`,
  `item_blocks = item_sets[0].blocks`.
- **`adapt_to_matchup(general, duel)`** : `CATEGORIES` ne garde que Keystone et Sorts ; les runes et l'ordre des
  compétences sont affinés comme aujourd'hui ; `item_sets = rank_builds(general, duel)`. Supprimés : le plancher
  du core du duel, `_matchup_items`, `_other_core_items`, `_ITEM_CHOICES` hors de `_chosen_items`, le calcul
  `followers` / `elsewhere`, les substitutions d'objets.

### 4.2 `src/draft/loadout_lcu.py`

`_apply_items` écrit un set par `ItemSet` (repli : un seul set sur `build.item_blocks` si `item_sets` est vide),
titres `LOADOUT_PREFIX + f"{name} {rang} {nom du premier objet}"` (ex. « LS Malphite top 1 Thornmail »),
`sortrank` = rang − 1. Tous les anciens sets « LS » sont retirés et les sets du joueur renvoyés à l'identique, en
un seul PUT comme aujourd'hui. Le nom du premier objet vient de `itemData` : `apply_build` reçoit un paramètre
`item_names: Dict[str, str]` (vide = id en repli).

### 4.3 `src/draft/loadout_import.py` (boucle de draft : modèle principal)

- `_import` passe les noms d'objets de la page (et du duel) à `apply_build`.
- `_report` : une ligne par set, ex. `[OK] Sets d'objets : 1 Thornmail (x3,4, 10 parties au duel) · 2 Iceborn
  Gauntlet (x1,6, 4) · 3 Frozen Heart (x1,4, 4)`, ou `(28 %)` sans duel. Les lignes de substitution ne portent
  plus que sur runes, sorts et compétences.
- `ITEM_CATEGORIES` disparaît (plus de substitution d'objet) ; `_describe` garde les noms des objets du set n° 1.

### 4.4 Constantes (`src/config_constants.py`, `draft_config`)

| Constante | Valeur | Origine |
|---|---|---|
| `LOADOUT_ITEM_SETS` | 3 | Demande de @pj35 du 2026-11-29 (« le Top 3 ») |
| `LOADOUT_BUILD_MIN_DUEL_GAMES` | 3 | Plancher validé le 2026-11-29, égal à `LOADOUT_PATH_MIN_GAMES` |

Supprimées (plus lues) : `LOADOUT_CORE_MIN_GAMES`, `LOADOUT_ALT_CORE_ITEMS`. `LOADOUT_MATCHUP_ALPHA` reste
(runes, sorts, compétences).

### 4.5 Données de test

Quatre fixtures enregistrées par `fetch_page` puis réduites par le nouveau `_trim` (aucun `matchHistory`, donc
aucun pseudo ni `puuid`) : `tests/fixtures/onetricks_tabs_malphite_top.json`,
`onetricks_tabs_malphite_top_vs_nasus.json`, `onetricks_tabs_teemo_top.json`,
`onetricks_tabs_teemo_top_vs_darius.json`. Les fixtures existantes restent (onglet ALL seul : elles couvrent le
repli « page sans onglets » et les tests de runes et de compétences).

### 4.6 Tests

- `tests/test_loadout.py` : classement Malphite contre Nasus = 3075, 6662, 3110 (Thornmail, Iceborn, Frozen
  Heart) ; Teemo contre Darius = 2510, 3087, 6653 (Dusk and Dawn, Statikk Shiv, puis Liandry en complément général,
  `ratio` None) ; sans duel Malphite = 3068, 3118, 6664 ; contenu de Thornmail lu au duel, de Frozen Heart en
  général ; blocs = Départ, Core, Situationnels ; pourcentages internes à l'onglet ; page sans onglets = un set.
  Les tests de substitution d'objets sont supprimés.
- `tests/regression/test_regression_loadout_alt_core_hides_items.py` et
  `test_regression_loadout_situational_ignores_matchup.py` sont supprimés : ils gardent des comportements que
  cette spec retire (Autres cores, items du duel en tête des Situationnels). `test_regression_loadout_duplicate_items.py`
  et `test_regression_malphite_vs_nasus_build.py` restent verts.
- `tests/test_loadout_lcu.py` : trois sets écrits avec leurs titres et `sortrank`, anciens « LS » retirés, sets
  du joueur intacts, repli sur `item_blocks`.
- `tests/test_loadout_import.py` : rapport console des trois sets, avec et sans duel.
- `scripts/bench_loadout_paths.py` et `scripts/measure_en_partie.py` importent des fonctions supprimées : les
  adapter, ou supprimer le bench s'il ne mesure plus rien (SPEC-31, clos).

## 5. Tâches

| # | Tâche | Pts | Dépend de |
|---|---|---|---|
| 302 | `loadout.py` : `_trim` avec onglets, `ItemSet`, `rank_builds`, `_set_blocks`, affinage des objets retiré ; constantes ; quatre fixtures ; tests et régressions (§4.6) ; scripts | 5 | — |
| 303 | `loadout_lcu.py` (trois sets) et `loadout_import.py` (noms, rapport, `ITEM_CATEGORIES`) ; tests. Boucle de draft : modèle principal | 3 | 302 |
| 304 | Clôture : CHANGELOG, statuts ; recette en draft réelle à @pj35 (trois sets « LS » dans le shop, puis réimport au lock de l'adversaire) | 1 | 303 |

## 6. Critères d'acceptation

1. `python -m pytest tests/ -v` vert, avec les tests de §4.6.
2. Sur `onetricks_tabs_malphite_top.json` et `onetricks_tabs_malphite_top_vs_nasus.json`,
   `[s.first_item for s in rank_builds(general, duel)]` vaut `[3075, 6662, 3110]` ; sans duel, `[3068, 3118, 6664]`.
3. Sur les fixtures Teemo, `rank_builds(general, duel)` vaut `[2510, 3087, 6653]` en premiers objets, le troisième
   avec `ratio` None.
4. `grep -nE "Autres (départs|bottes|cores)|Composants" src/draft/loadout.py` ne renvoie rien.
5. `grep -nE "LOADOUT_CORE_MIN_GAMES|LOADOUT_ALT_CORE_ITEMS|_matchup_items|ITEM_CATEGORIES" -r src scripts tests`
   ne renvoie rien ; `LOADOUT_ITEM_SETS` et `LOADOUT_BUILD_MIN_DUEL_GAMES` sont dans `src/config_constants.py`.
6. Un test de `tests/test_loadout_lcu.py` vérifie qu'un seul PUT écrit trois sets titrés « LS <label> <rang>
   <objet> » et garde les sets du joueur.
7. `python -m black --check src/ tests/ scripts/` et `python -m pylint src/ --fail-under=8.0` passent.
8. `CHANGELOG.md` (`[Unreleased]`), statut de cette spec, `TODO.md` et `docs/specs/README.md` à jour.

**Vérification de bout en bout** : une draft réelle (@pj35) : au lock-in, le shop propose trois sets « LS » (les
trois builds les plus jouées) ; au lock de l'adversaire direct, la console écrit les trois sets au ratio et le
shop les remplace ; la page de runes « LS » et les sorts sont ceux d'avant cette spec.

## 7. Hors périmètre

- ❌ Winrate par build : OneTricks ne le publie pas, et `matchHistory` (40 parties) donnerait 1 à 27 parties par
  build (§1).
- ❌ Trois pages de runes « LS » : emplacements du joueur, et SPEC-38 couvre le choix (§3).
- ❌ Afficher les trois builds dans la colonne loadout ou l'écran En partie : écrans sur le set n° 1 (§2).
- ❌ Plancher de parties en général ou intervalle sur le ratio : le plancher de 3 parties au duel est le seul filtre
  retenu.
