# SPEC-59 — Le duel OneTricks dans le plan de jeu

**Statut** : 🟠 Implémentée le 2026-11-25 (tâches 298 à 300) ; reste la recette en draft réelle (tâche 301). Rédigée le 2026-11-25 ; arbitrages validés par @pj35 le 2026-11-25 (§2).

**Origine** : @pj35, 2026-11-25 — « OneTricks a sorti une mise à jour de leur site pour afficher de
nouvelles données de matchup. Est-ce qu'il y a des informations intéressantes à aller chercher ? », puis
« Oui, rédige la spec » pour les afficher dans le plan de jeu.

**Effort** : ~2 jours, 4 tâches (§5). Complète le chantier 1.6 de l'horizon 1 (SPEC-58) : même plan de
jeu, une source mesurée de plus. Pas un terme du moteur, le gel du moteur tient.

---

## 1. Constat

**Une nouvelle clé dans les pages déjà lues.** Mesure du 2026-11-25 sur deux pages
(`fetch_page("Teemo", "top")` et `fetch_page("Teemo", "top", "Darius")`, `src/draft/loadout.py:90`) :
`pageProps` contient maintenant `matchupSummary`. Aujourd'hui, `_trim` (`src/draft/loadout.py:112`) le
jette : il ne garde que `firstItemStats`, `patchStats`, `itemData`, `summonerSpells` et `runes`.

Structure de `matchupSummary`, la même sur les deux pages :

| Clé | Contenu | Teemo top contre Darius |
|---|---|---|
| `overallWR`, `overallGD15`, `overallFightWR` | Le champion sur son poste, tous duels confondus | 0,544 ; +402 ; 0,539 |
| `fightMode` | `"solo"` : `fightWR` compte des combats en solo, définition non publiée | `"solo"` |
| `hardest` | Les 4 duels les plus durs : `id`, `games`, `wr`, `score`, `gd15`, `fightWR`, `banRate`, `lowSample` | Cassiopeia, Gangplank, Olaf, Jayce |
| `selected` | Même forme, pour l'adversaire de `?matchup=` ; `null` sur la page générale | 93 parties, `wr` 0,548, `gd15` +554, `fightWR` 0,529, `lowSample` false |
| `charts.frames[<id>]` | Pour `hardest` et `selected`, des courbes minute par minute (indices 0 à 30) : voir ci-dessous | — |

Courbes d'un duel (`charts.frames["Darius"]`), vues du champion de la page :

- `tF[m]` : parties qui ont une image à la minute `m` (93 de 0 à 16, 41 à 30).
- `gF`/`gF2`, `cF`/`cF2`, `eF`/`eF2` : somme et somme des carrés de l'écart d'or, de CS et d'XP à la
  minute `m`. Moyenne `F[m] / tF[m]`, variance `F2[m] / tF[m] − moyenne²`. Recoupement : `gF[15] / tF[15]`
  = 51 481 / 93 = 553,6, soit le `gd15` de `selected` (554).
- `skF`/`sdF` : solo kills et solo morts par minute (indice 30 = 30 min et plus). Avant 6:00, somme des
  indices 0 à 5 : 39 et 39.
- `wF`/`lF` : victoires et défaites par tranche de durée, 6 tranches. Bornes déduites en comparant les
  cumuls à `tF` sur la courbe d'ensemble de Teemo (5 431 parties) : la tranche 1 compte les parties sans
  image 15 (35 = 5 431 − 5 396), le cumul des tranches 1 et 2 celles sans image 20 (708 = 5 431 − 4 723),
  puis 25 (1 634) et 30 (3 332). Les quatre premières bornes sont donc < 15, 15-20, 20-25, 25-30 min.
  Les courbes s'arrêtent à 30 min : la frontière entre les tranches 5 et 6 n'est pas vérifiée (30-35
  et 35+ supposés).

Teemo contre Darius, écarts moyens (intervalle à 95 %) :

| Minute | Or | CS | XP |
|---:|---:|---:|---:|
| 5 | +116 ± 71 | +5,8 ± 2 | +66 ± 62 |
| 10 | +279 ± 153 | +11,8 ± 3 | +220 ± 148 |
| 15 | +554 ± 293 | +18,8 ± 5 | +669 ± 307 |

Victoires par tranche : 0/0, 5/7, 10/17, 13/28, 12/24, 11/17.

**Une fenêtre plus large que celle des builds.** Le résumé couvre 5 431 parties de Teemo, contre 370 pour
`patchStats["all"]` (les 500 dernières parties que lisent les builds), et 93 parties contre Darius au lieu
de 40. La fenêtre du résumé n'est pas publiée : elle couvre plusieurs patchs.

**Aucune requête de plus.** La page du duel est déjà téléchargée et mise en cache par `get_page`
(`src/draft/loadout.py:130`), une fois par processus et par clé :

- dans le client, par `/draft/loadout` dès que le vis-à-vis est connu (`src/client/draft_loadout.py:269`) ;
- dans le Live Coach, par l'import du lock-in (`src/draft/loadout_import.py:169`), avant l'analyse de fin
  de draft.

`/draft/plan` et `/draft/loadout` partent en même temps (`src/client/static/draft_plan.js:17`,
`src/client/static/runes.js:51`). Deux appels concurrents à `get_page` sur la même clé feraient deux
requêtes : il faut un verrou (§4.2).

**Ce qui ne sert pas ici.** `hardest` et `banRate` : les conseils de ban existent déjà
(`src/analysis/ban_recommendations.py`). La liste complète des duels n'est pas publiée : il faudrait une
page par adversaire, environ 170 par champion, alors que le checkpoint du site bloque après ~17 pages en
5 minutes (ADR-003).

## 2. Objectif et arbitrages

Afficher, sous le plan de jeu de la draft et de l'écran En partie, ce que les one-tricks de mon champion
font contre mon vis-à-vis, lu dans la page du duel déjà en cache.

| Sujet | Décision |
|---|---|
| Données affichées | **Validé (@pj35, 2026-11-25)** : résumé du duel (winrate, écart d'or à 15 min, combats en solo gagnés, parties) ; écarts d'or, de CS et d'XP à 5, 10 et 15 min avec leur intervalle à 95 % ; solo kills et solo morts avant 6 min ; victoires par tranche de durée. |
| Où | **Validé (@pj35, 2026-11-25)** : plan compact de la colonne loadout (draft) et bloc « Plan de jeu » de l'écran En partie. Pas sur l'écran « Plans de jeu », qui demanderait une requête par fiche. |
| Échantillon | **Validé (@pj35, 2026-11-25)** : seul le drapeau `lowSample` de OneTricks masque le duel. Le nombre de parties et les intervalles sont toujours affichés. |
| Volume | Pas de changement d'ADR-003 : aucune requête en plus, un verrou empêche le doublon concurrent (§1). |
| Stockage | Mémoire du processus seulement, comme les builds (ADR-003 : pas de collecte). |
| Tranches 30-35 et 35+ | **Vérifié le 2026-11-25 (tâche 298)** : l'onglet « Game length » de la page Teemo top contre Darius affiche six barres « ≤15, 15–20, 20–25, 25–30, 30–35, 35+ », et leurs hauteurs concordent avec `wF`/`lF` (5/7 = 71 %, 12/24 = 50 %, 11/17 = 65 %). Les six tranches sont gardées, sans fusion. |
| Libellé de `fightWR` | « Combats en solo gagnés » : c'est le sens de `fightMode: "solo"` ; la définition exacte n'est pas publiée. |
| Distinction avec `crawl.db` | Bloc séparé, titré « One-tricks », sous les indices de SPEC-58 : ceux-ci viennent de toute la population (modèle additif), le duel OneTricks est mesuré sur la paire, chez des joueurs qui maîtrisent leur champion. |

## 3. Approches considérées

1. **Lire le résumé dans la page du duel déjà en cache (retenue).** Zéro requête, quelques Ko de plus en
   mémoire. Limité au vis-à-vis direct.
2. **Charger le résumé à la demande sur l'écran « Plans de jeu ».** Une requête par fiche matchup ouverte,
   volume humain. Écarté par @pj35 : l'information sert en draft et en partie.
3. **Collecter les duels du pool pour les matrices ou le moteur.** Plusieurs centaines de pages par
   mise à jour : contraire à ADR-003, et le moteur est gelé.

## 4. Détail

### 4.1 Lecture pure : `src/draft/duel_summary.py` (tâche 298)

Nouveau module (`loadout.py` fait déjà 688 lignes).

```python
@dataclass(frozen=True)
class DuelSummary:
    opponent: str                    # id OneTricks de l'adversaire (« Darius »)
    games: int                       # selected.games
    win_rate: float                  # selected.wr
    gold_diff_15: float              # selected.gd15
    fight_win_rate: Optional[float]  # selected.fightWR, None si absent
    gaps: Tuple[Tuple[int, str, float, float, int], ...]
    # (minute, métrique "gold" | "cs" | "xp", moyenne, demi-intervalle à 95 %, parties à cette minute),
    # pour chaque minute de DUEL_GAP_MINUTES où tF[m] > 0
    solo_kills: int                  # somme de skF[0:DUEL_SOLO_KILL_MINUTES]
    solo_deaths: int                 # somme de sdF[0:DUEL_SOLO_KILL_MINUTES]
    by_duration: Tuple[Tuple[str, int, int], ...]  # (libellé, victoires, parties) par tranche

def read(page: Optional[dict]) -> Optional[DuelSummary]
    """Résumé du duel d'une page réduite par `_trim`. None si la page est None, sans
    `matchupSummary`, sans `selected`, marquée `lowSample`, ou si sa structure diffère.
    Ne lève jamais."""
```

- Demi-intervalle : `DUEL_Z * sqrt(max(variance, 0) / n)`.
- Tranches : `DUEL_DURATION_LABELS` donne les libellés. Si la tâche 298 ne vérifie pas les bornes 30-35
  et 35+, les tranches 5 et 6 sont additionnées sous « 30+ » ; les autres sont gardées, même vides.
- `asdict(summary)` est sérialisable en JSON (tuples → listes) : c'est ce qui circule vers les vues.

### 4.2 `src/draft/loadout.py` (tâche 298)

- `_trim` garde en plus `"matchupSummary": {"selected": ..., "frame": charts.frames[selected.id]}`
  quand `selected` existe, rien sinon. L'absence de `matchupSummary`, de `charts` ou de `frames` ne doit
  pas faire échouer `_trim` : les builds n'en dépendent pas (lecture par `.get`).
- `get_page` prend un verrou de module (`threading.Lock`) autour de la lecture du cache et du
  téléchargement : deux appels concurrents sur la même clé ne font qu'une requête.

### 4.3 Constantes (`src/config_constants.py`, classe `GamePlanConfig`)

| Constante | Valeur | Origine |
|---|---|---|
| `DUEL_GAP_MINUTES` | `(5, 10, 15)` | Validé (@pj35, 2026-11-25) |
| `DUEL_SOLO_KILL_MINUTES` | `6` | Même borne que l'indice `kills_6` de SPEC-58 |
| `DUEL_Z` | `1.96` | Intervalle à 95 % |
| `DUEL_DURATION_LABELS` | `("< 15", "15-20", "20-25", "25-30", "30-35", "35+")` | Bornes du §1, vérifiées sur la page (§2) |
| `DUEL_GAP_LABELS` | `{"gold": "Or", "cs": "CS", "xp": "XP"}` | Libellés |

### 4.4 Vue : `src/client/game_plans.py` (tâche 299)

```python
def duel_view(duel: Optional[Mapping[str, Any]], me: Optional[str]) -> Optional[Dict[str, Any]]
    """Le bloc « One-tricks » en texte, depuis `asdict(DuelSummary)`. None si `duel` est None ou
    illisible. Clés : `title` (« One-tricks Teemo contre Darius, 93 parties »), `summary`
    (« 55 % de victoires · +554 or à 15 min · 53 % des combats en solo gagnés »), `gaps` (une ligne par
    métrique : libellé puis une cellule par minute, « +116 ± 71 », CS à une décimale), `solo`
    (« Solo kills avant 6 min : 39 pour, 39 contre »), `durations` (« 15-20 min : 71 % (5/7) », tranches
    vides omises)."""
```

`plan_view` gagne le paramètre `duel: Optional[Mapping[str, Any]] = None` et la clé `duel`
(`duel_view(duel, champion_name)`). Les appels existants sans `duel` ne changent pas.

### 4.5 Draft (tâche 299)

- `src/client/draft_loadout.py` : `duel_of(snapshot, champion_id) -> Optional[Dict[str, Any]]`.
  Retrouve le nom du champion dans `snapshot["champions"]` comme `pages`, puis
  `asdict(read(onetricks.get_page(nom, local_role, versus)))` si `versus` est connu. None sinon ou en
  cas d'erreur.
- `/draft/plan` (`src/client/app.py:987`) passe `duel=duel_of(snapshot, champion_id)` à `plan_view`.
  Le fragment s'affiche aussi sans fiche ni indice dès qu'un duel existe.
- `partials/plan_compact.html` : sous les indices, titre et résumé visibles ; écarts, solo kills et
  durées repliés dans un `<details>` « One-tricks ». Tout chiffre en 13 px au moins.

### 4.6 En partie (tâche 300)

- `_plan_of` (`src/draft/final_analysis.py:461`) ajoute `"duel"` à sa charge :
  `asdict(read(get_page(nom, lane, nom_adverse)))` avec les noms de `monitor._get_display_name`, None si
  pas de vis-à-vis unique. Il ne rend plus None quand seule la clé `duel` est remplie. La page est en
  cache depuis l'import du lock-in ; sinon `get_page` la télécharge dans la limite de
  `LOADOUT_TIMEOUT_SECONDS`, dans le `try` existant.
- `plan_block` (`src/client/en_partie.py:408`) passe `data.get("duel")` à `plan_view`.
- `partials/en_partie_stage.html` : bloc « One-tricks » déplié dans la section « Plan de jeu », après les
  indices ; écarts en petit tableau (minutes en colonnes). Rendu à vérifier en 1280 × 800 et 1906 × 972.

### 4.7 Tests (hermétiques)

- Fixture `tests/fixtures/onetricks_teemo_top_vs_darius.json` : la page du duel passée par `_trim`
  (téléchargée une fois par la tâche 298).
- `test_duel_summary.py` : sur la fixture, or à 15 min = `gd15` du site à 1 près, CS à 5 min ≈ 5,8,
  39 solo kills et 39 solo morts, somme des parties par tranche = `games` ; `lowSample` vrai → None ;
  page générale (`selected` null) → None ; clés manquantes → None ; tranches fusionnées en « 30+ » si
  configuré ainsi.
- `test_loadout.py` : les fixtures existantes, sans `matchupSummary`, donnent toujours les mêmes builds ;
  deux threads sur la même clé avec `requests.get` simulé et lent → un seul appel.
- `test_client_game_plans.py` : `duel_view` (signes, décimales, tranches vides omises) ; `/draft/plan`
  avec un duel et sans fiche → fragment non vide ; page indisponible → fragment inchangé.
- `test_client_en_partie.py` et `test_final_analysis_data.py` : charge avec `duel` seul → bloc rendu ;
  charge sans `duel` → rendu identique à aujourd'hui.

## 5. Tâches

| # | Tâche | Pts | Dépend de |
|---|---|---|---|
| 298 | `duel_summary.py`, `_trim` et verrou de `get_page`, constantes, fixture, vérification des tranches sur la page, tests | 3 | — |
| 299 | `duel_view`, `plan_view(duel=)`, `duel_of`, `/draft/plan`, `plan_compact.html`, tests | 3 | 298 |
| 300 | En partie : `_plan_of`, `plan_block`, `en_partie_stage.html`, tests | 3 | 298, 299 |
| 301 | Clôture : CHANGELOG, statuts, recette en draft réelle à @pj35 | 1 | 300 |

Total : 10 pts.

## 6. Critères d'acceptation

1. `python -m pytest tests/ -v` vert, avec les tests de la §4.7.
2. `python -c "from src.draft.loadout import get_page; from src.draft.duel_summary import read; s = read(get_page('Teemo', 'top', 'Darius')); assert s and s.games > 0 and abs(dict(((m, k), v) for m, k, v, _, _ in s.gaps)[(15, 'gold')] - s.gold_diff_15) < 1, s"`
   passe (réseau réel, une page).
3. `python -c "from src.draft.loadout import get_page; from src.draft.duel_summary import read; assert read(get_page('Teemo', 'top')) is None"`
   passe (page générale : pas de duel).
4. `grep -n "DUEL_" src/config_constants.py` montre les constantes de la §4.3 ; aucune n'est en dur dans
   `src/draft/duel_summary.py` ni dans `src/client/game_plans.py`.
5. Les tests de `test_loadout.py` qui existaient avant la tâche 298 passent sans modification.
6. `/draft/plan` ne lève jamais : page OneTricks absente, `matchupSummary` absent ou malformé rendent le
   fragment d'avant cette spec (test dédié).
7. La spec note dans §2 le résultat de la vérification des tranches 30-35 et 35+ (libellés vus sur la page,
   ou fusion en « 30+ »).
8. `CHANGELOG.md` (`[Unreleased]`), statut de cette spec, `docs/specs/README.md` et `TODO.md` à jour.

**Vérification de bout en bout** : dans une draft réelle top, verrouiller un champion du pool avec le
vis-à-vis connu. La colonne loadout montre le bloc « One-tricks » sous le plan. En partie, le bloc
« Plan de jeu » le montre déplié, aux deux tailles de fenêtre. Le journal du Live Coach ne compte pas
plus de deux pages OneTricks pour la draft.

## 7. Hors périmètre

- ❌ `hardest` et `banRate` : les conseils de ban existent déjà (`src/analysis/ban_recommendations.py`).
- ❌ Collecte des duels pour les matrices ou le moteur : contraire à ADR-003, moteur gelé (§3).
- ❌ Écran « Plans de jeu » : une requête par fiche, écarté par @pj35 le 2026-11-25.
- ❌ Résumé de la page générale (`overallWR`, `overallGD15`) : non demandé.
- ❌ Stockage ou historique des résumés : pas de collecte (ADR-003).
- ❌ Courbes complètes minute par minute (graphique) : trois minutes suffisent au plan de jeu ; à rouvrir
  si la recette les réclame.
