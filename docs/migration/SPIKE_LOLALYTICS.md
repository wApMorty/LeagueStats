# Spike Lolalytics : appel réseau ou navigateur headless ?

**Date** : 2026-12-09, commit de mesure `873d4b2` (SPEC-61 §4.6, tâche 310).
**Outil** : `rust/tools/spike-lolalytics` (Chrome headless par CDP, domaine `Network` écouté pendant le
défilement du carrousel, lecture du DOM comme `src/parser.py`).

```text
cd rust
cargo run -p spike-lolalytics -- --champion malphite --lane top --compare ../tests/fixtures/parity/parity.db
```

## Verdict

**Ni appel réseau, ni navigateur : un simple GET HTTP suffit.** Les matchups ne transitent par aucune
requête XHR ou fetch. Ils sont déjà sérialisés dans le HTML rendu côté serveur, dans l'état Qwik
(`<script type="qwik/json">`). Cet état contient **tous** les adversaires des **5 postes**, avec les mêmes
6 valeurs que le carrousel. La phase 2 (`ls-scrape`) peut donc lire chaque page par `reqwest` et
désérialiser l'état Qwik, sans `chromiumoxide`. Le headless n'est à garder qu'en repli, si Lolalytics
cessait le rendu serveur.

## Preuve

### 1. Aucune réponse XHR ou fetch ne porte les matchups

Pendant le chargement et le défilement des 5 lignes du carrousel (15,3 s, 249 cases lues dans le DOM),
seules trois réponses contiennent au moins 3 des nombres de parties lus dans le DOM :

| Type | MIME | Taille | Noms d'adversaires | Nombres de parties retrouvés (sur 249) |
|---|---|---:|---:|---:|
| Document (la page elle-même) | `text/html` | 746 948 | 171 | **225** |
| Other (`assets/…-bundle-graph.json`) | `application/json` | 21 261 | 2 | 119 (coïncidences : index de modules) |
| Fetch (feuille de style) | `text/css` | 14 365 | 3 | 33 (coïncidences : valeurs CSS) |

Toutes les autres réponses (scripts, images, polices) ne contiennent aucun matchup.

### 2. Le HTML obtenu sans navigateur contient tout

`curl` sans JavaScript ni cookie, avec un User-Agent de navigateur
(`Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36`)
sur `https://lolalytics.com/lol/malphite/build/?lane=top&tier=master_plus&patch=14` :
`200`, 746 351 octets en **0,23 s**, avec un bloc `qwik/json` de 454 Ko.

Chemin dans l'état Qwik : `objs` est un tableau, et une référence est un index en base 36.
L'objet de la page de build (clés `header`, `summary`, …, `enemy_h`, `enemy`) porte
`enemy: {top, jungle, middle, bottom, support}`. Chaque poste est une liste de
`[id Riot du champion, winrate, delta1, delta2, pickrate, parties]` :

```text
enemy.top     166 adversaires   ex. [126, 57.6, 7.63, 1.9, 7.66, 2387]   (126 = Jayce)
enemy.jungle  115
enemy.middle  162
enemy.bottom  131
enemy.support 150
```

L'`id` est celui de `champions.id` en base (Jayce = 126), sans passer par le nom. Le carrousel s'arrête
au pickrate de 0,5 % (`MIN_PICKRATE`) ; l'état Qwik va au-delà, et le filtre se fera côté Rust.

Recette de décodage (Python, pour reproduire) :

```python
import json, re
d = json.loads(re.search(r'<script type="qwik/json">(.*?)</script>', html, re.S).group(1))
objs = d["objs"]
ref = lambda v: objs[int(v, 36)] if isinstance(v, str) and re.fullmatch(r"[0-9a-z]+", v) else v
page = next(o for o in objs if isinstance(o, dict) and "enemy" in o and "enemy_h" in o)
top = [[ref(x) for x in ref(row)] for row in ref(ref(page["enemy"])["top"])]
```

### 3. Le DOM et la base concordent

Avec `--compare parity.db` (base du 2026-11-25), une ligne par adversaire, Malphite top :
171 adversaires en base, 171 lus et 170 en commun. L'écart absolu médian est de 1,66 pt de winrate,
1,58 de delta1, 1,56 de delta2 et 0,29 de pickrate. Le nombre de parties lues vaut 0,17 fois celui de la
base en médiane : la fenêtre de 14 jours compte aujourd'hui environ 4 à 5 fois moins de parties
qu'au 25/11 (Jayce : 2 387 contre 10 640, pour un winrate de 57,6 % contre 57,0 %). C'est un effet de
calendrier, pas une erreur de lecture : le DOM et l'état Qwik donnent les mêmes nombres.

## Points pour la phase 2

- **Synergies** : l'état Qwik de la page de build ne contient pas de clé de coéquipiers (seulement
  `deltaSyn`, `deltaSyn2`, `$$team`). L'onglet « Common Teammates » charge donc ses données au clic,
  et le spike ne l'a pas exploré. À mesurer en phase 2 : requête dédiée, ou page `?tab=…` rendue
  côté serveur.
- **Durée** : 0,23 s par page en GET, contre 15,3 s par page en headless, et ~109 à 163 min pour le
  scrape Python complet (`TODO.md`, 3.5). Les délais `PAGE_LOAD_DELAY` et `SCROLL_DELAY` disparaissent.
  Il restera à fixer un débit poli envers Lolalytics.
- **Bug Python trouvé** : Wukong n'est jamais enregistré comme adversaire (0 ligne de `matchups` avec
  `enemy = 62`). Le slug `wukong` est cherché par nom (`get_champion_id`, `name = ? COLLATE NOCASE`),
  alors que la base nomme le champion `MonkeyKing` : l'adversaire est perdu. Le Rust s'en affranchit en
  lisant l'`id` Riot de l'état Qwik. Côté Python, selon l'ADR-005, on ne le corrige que s'il gêne l'usage.
- **Heimerdinger** : présent en base, absent du carrousel le 2026-12-09 (pickrate sous 0,5 %).
