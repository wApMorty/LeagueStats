# SPEC-70 — Thème « Cercle d'invocation »

**Statut** : ✅ Rédigée le 2026-12-27, arbitrages tranchés par @pj35 le même jour (§2). Code livré le 2026-12-28 (tâches 381 à 387, écarts au §8) ; recette validée par @pj35 le 2026-12-28.

**Origine** : @pj35, 2026-12-27 — review de la direction 1a et prototype,
[`docs/design/client_cercle/README.md`](../design/client_cercle/README.md).

**Effort** : ~5 jours, 7 tâches, 26 points (§5).

---

## 1. Constat

Lu et compté dans le code le 2026-12-27, au commit `393d737` (version 10.0.0).

- **Un thème ne peut pas remplacer une couleur sans nom.** `rust/crates/ls-ui/assets/static/style.css` contient, hors du
  bloc `:root`, 342 couleurs `oklch(L C H…)` écrites en dur, plus 20 dont la teinte est une variable (`--h`, `--hue`).
  `0.74 0.11 55` (le cuivre, qui a pourtant son jeton) en fait 98 à lui seul, `0.8 0.1 165` en fait 40.
- **La même couleur dit deux choses.** `0.8 0.1 165` et `var(--mint)` servent au camp allié (`.d-portrait`, `.ig-ally-ink`) et à
  une valeur positive (`.verdict-up`, `.review-good`). `0.74 0.12 355` et `var(--rose)` disent « adversaire » et « négatif ».
- **Des couleurs arrivent du Rust** : dans le SVG des graphiques (`ls-app/src/views/charts.rs` et ses appelants) et dans les
  constantes de `ls-domain/src/config/client.rs`. Les tests `ls-app/tests/parity_*.rs` comparent ces vues à des cas gelés
  (`rust/tests/fixtures/parity/`, 75 fichiers contiennent un `oklch`) : on ne peut pas les changer à la source.
- **`motion.js` a sa propre palette** (`Motion.C`, 9 couleurs), différente des jetons CSS (`mint` y vaut `0.88 0.12 165`). Elle
  peint un canvas, qui ne comprend pas `var(--x)`.
- **La draft place chacun par branche de pentacle**, pas par poste : `seals()` (`ls-app/src/views/draft.rs`) met toujours
  « moi » à la pointe haute, les alliés triés par rôle sur les branches 4, 3, 2, 1. Le poste affiché est dans `Member.role` et
  `Me.role` (« Top », « Jungle », « Mid », « Bot », « Support », ou « — »).
- **Le réglage Motion** suit un chemin complet jusqu'à la base (`nav.rs` → `api::set_motion` → `settings.motion`) et n'est lu
  qu'après le démarrage du WASM : sur le même chemin, un thème s'afficherait d'abord avec les mauvaises couleurs.
- **Le prototype** couvre 30 vues aux deux tailles. Il n'a vérifié ni un autre poste que top, ni les cartes de ban remplies, ni
  une demande d'échange reçue, ni les animations. Les trois scènes de draft de `demo/` ont toutes « moi » en top, aucune carte
  de ban, aucune demande.
- **Place au pied de la navigation** : une cinquantaine de pixels libres à 1280 × 800 (capture `donnees-1280x800-cercle.jpg`).

## 2. Objectif et arbitrages

Ajouter le thème « Cercle d'invocation » au client, en faire le thème par défaut, et garder Alchimie à un clic.

| Sujet | Décision |
|---|---|
| Portée | **Validé (@pj35, 2026-12-27)** : deux thèmes au choix, **Cercle par défaut** |
| Moment de la bascule | **Validé (@pj35, 2026-12-27)** : à la clôture (tâche 387). Alchimie reste le défaut pendant le chantier |
| Draft | **Validé (@pj35, 2026-12-27)** : grand cercle, chacun à la place de son poste, toi compris |
| Mémorisation | **Validé (@pj35, 2026-12-27)** : `localStorage`, posé avant le premier affichage. Le choix ne suit pas une copie de la base |
| Roadmap | **Validé (@pj35, 2026-12-27)** : chantier 3.7 de l'horizon 3, fait maintenant, avant 1.1 |
| Dossier de design | **Validé (@pj35, 2026-12-27)** : README, `index.html` et `prototype/` commités ; `captures/` (13 Mo) ignoré par git |
| Rouge | Repris du design : il dit « adversaire » et « négatif ». Le signe ou le mot accompagne toujours la couleur |
| Écran de draft | Repris du design : même DOM pour les deux thèmes, la composition vient du CSS |

## 3. Approches considérées

| Approche | Pour | Contre |
|---|---|---|
| **A. Jetons CSS, un bloc par thème** (retenue) | Un thème est une liste de valeurs ; un écran futur suit les deux thèmes s'il n'utilise que des jetons, ce qu'un test vérifie | 342 couleurs à nommer d'abord |
| B. Feuille de surcharge, comme le prototype | Livrée vite, `style.css` intact | Plus de 200 règles en double ; chaque nouvelle règle d'Alchimie fuit dans Cercle |
| C. Second écran de draft en Leptos | Liberté totale de composition | Deux écrans à maintenir sur le chemin critique ; le prototype prouve que le CSS suffit |

## 4. Détail

Tous les chemins partent de `rust/`. « La feuille » désigne `crates/ls-ui/assets/static/style.css`.

### 4.1 Jetons (tâche 381)

Avant toute modification, capturer l'état de départ : `cargo xtask shots --out target/shots-avant`.

La feuille garde **un seul bloc de couleurs**, `:root`. Chaque couleur hors du bloc est réécrite par la première règle qui
s'applique :

| # | Couleur en dur | Devient |
|---|---|---|
| R1 | Égale à un jeton existant | `var(--jeton)` |
| R2 | La même avec transparence | `oklch(from var(--jeton) l c h / a)` |
| R3 | Fond (L < 0.3, teinte 170) | `oklch(from var(--bg) L c h)`, avec C en clair s'il diffère de celui de `--bg` |
| R4 | Encre grise (C ≤ 0.03, L ≥ 0.5) | Relative à `--ink` (teinte 120), `--ink-2` (140) ou `--muted` (160), avec L et C en clair |
| R5 | Cuivre et or (teinte 45 à 95) | Relative à `--copper` ou `--gold`, L et C en clair, teinte `h` ou `calc(h + n)` |
| R6 | Dégradé de fond d'un grand bloc | Un jeton qui porte **toute la valeur** `background` (liste ci-dessous) |
| R7 | Le reste (verts, roses, violets, bleus) | Un jeton par valeur distincte, nommé d'après son usage |

Restent permis hors du bloc : `oklch(from var(…) …)`, le blanc translucide `oklch(1 0 0 / a)` et les couleurs dont la teinte
est `var(--h)` ou `var(--hue)`.

Nouveaux jetons imposés, valeurs d'Alchimie :

| Jeton | Valeur | Usage |
|---|---|---|
| `--ally`, `--ally-strong` | `0.8 0.1 165`, `0.82 0.13 165` | Camp allié |
| `--foe`, `--foe-strong` | `0.74 0.12 355`, `0.72 0.21 345` | Camp adverse |
| `--good`, `--bad` | `0.8 0.1 165`, `0.74 0.12 355` | Valeur positive, négative |
| `--ban`, `--ban-ink` | `0.72 0.22 345`, `0.78 0.2 345` | Action de bannir |
| `--chart-up`, `--chart-end` | `0.82 0.15 165`, `0.88 0.16 130` | Aires et fins de courbe des graphiques |
| `--titlebar-bg`, `--titlebar-line`, `--page-bg`, `--stage-bg`, `--loadout-bg`, `--grimoire-bg` | Leur `background` actuel | R6 |
| `--fx-mint`, `--fx-copper`, `--fx-gold`, `--fx-rose`, `--fx-white`, `--fx-violet`, `--fx-magenta`, `--fx-blue`, `--fx-ink` | Les valeurs de `Motion.C` | Palette de `motion.js` (tâche 383) |

**Camp ou valeur** : un vert (teinte 160 à 175) ou un rose (340 à 358), `var(--mint)` et `var(--rose)` compris, dit un **camp**
si son sélecteur commence par `.d-`, `.f-`, `.tr-`, `.g-`, ou contient `ally`, `enemy` ou `foe`. Font exception, et disent une
**valeur** : `.d-card-delta`, `.g-tone-win`, `.g-tone-gone`, et le bouton `.d-swap-decline`. Partout ailleurs, il dit une
valeur. `--mint` et `--rose` restent les jetons de valeur vifs ; `.d-ally-ink` et `.d-foe-ink` passent à `--ally-strong` et
`--foe-strong`.

Dans `crates/ls-ui/src/screens/draft/runes.rs`, `OFF` et le fond `oklch(0.205 0.02 170)` de `runes.rs:115` suivent R2 et R3.
`SHARD_COLOR` et les couleurs des arbres de runes ne changent pas.

Test : `crates/ls-ui/tests/theme.rs`, qui lit la feuille par `include_str!`.

- `aucune_couleur_en_dur_hors_des_jetons` : hors des blocs de jetons, tout `oklch(` est d'une forme permise ci-dessus.
- `chaque_jeton_de_couleur_utilise_existe` : tout `var(--x)` de la feuille est défini par `:root`, ou posé par un style en
  ligne (liste explicite dans le test : `--h`, `--hue`, `--hc`, `--tc`, `--l`, `--t`, `--w`, `--s`, `--a`, `--p`…).

### 4.2 Sélecteur (tâche 382)

- `crates/ls-domain/src/config/client.rs` : `THEMES: [(&str, &str); 2] = [("alchimie", "Alchimie"), ("cercle", "Cercle")]`,
  `THEME_DEFAULT: &str = "alchimie"`, `THEME_KEY: &str = "theme"`.
- `crates/ls-ui/index.html` : `<html … data-theme="alchimie">` porte le défaut. Un `<script src="/static/theme.js"></script>`
  **sans `defer`**, avant la feuille : `motion.js` est différé et la CSP interdit un script en ligne.
- `crates/ls-ui/assets/static/theme.js` (nouveau, ~5 lignes) : lit `localStorage.theme` dans un `try`, pose `data-theme` si la
  valeur est `alchimie` ou `cercle`, sinon laisse le défaut de la page.
- `crates/ls-ui/src/theme_logic.rs` (nouveau) : `pub(crate) fn known(name: &str) -> &'static str`, qui rend un nom de `THEMES`
  ou `THEME_DEFAULT`.
- `crates/ls-ui/src/shell.rs` : `ThemeMode(RwSignal<String>)`, sur le modèle de `MotionMode`, initialisé depuis l'attribut.
  L'effet pose l'attribut, écrit `localStorage` (feature `Storage` de `web-sys`) et appelle `motion::repaint()` (4.3 ; vide
  tant que la tâche 383 n'est pas faite). Une écriture refusée va dans la console, sans autre effet.
- `crates/ls-ui/src/nav.rs` : un second groupe `.seg` « Alchimie / Cercle » **au-dessus** de Motion, sans titre visible, avec
  `aria-label="Thème"` et `aria-pressed`.

Tests : `known` (connu, inconnu, vide) ; `index.html` porte `THEME_DEFAULT` ; `theme.js` nomme les deux thèmes et la clé
`THEME_KEY`.

### 4.3 Couleurs du Rust et de `motion.js` (tâche 383)

**Graphiques.** `pub(crate) fn themed(svg: &str) -> String` dans `theme_logic.rs` remplace cinq couleurs connues, avec ou sans
transparence. Le reste du texte ne bouge pas.

| Littéral | Jeton |
|---|---|
| `0.8 0.1 165` | `--good` |
| `0.74 0.11 55` | `--copper` |
| `0.82 0.15 165` | `--chart-up` |
| `0.72 0.21 345` | `--rose` |
| `0.88 0.16 130` | `--chart-end` |

Elle s'applique aux six SVG reçus de l'application : `screens/home.rs:79`, `calibration.rs:159`, `games/detail.rs:170`,
`ingame.rs:502`, `progression.rs:65`, `rank.rs:26`. Hors table, rien ne change, et c'est voulu : types d'événements, paliers de
rang, file flexible, arbres de runes.

**`motion.js`.**

- `C`, `PAL` et `COMP` se remplissent depuis `--fx-*` (`getComputedStyle` de `<html>`), au chargement puis à chaque
  `Motion.repaint()`. Ils sont modifiés **sur place** : `motion.rs` lit `Motion.C` à chaque appel. Un jeton vide garde la
  valeur actuelle.
- `data-pen` accepte `var(--x)` et le résout avant de peindre, puisque `themed` y met un jeton.
- `crates/ls-ui/src/motion.rs` expose `pub fn repaint()`.

Tests : `themed` sur chaque ligne de la table, avec et sans transparence, sur une couleur hors table, et sur le SVG réel d'une
scène de `demo/` (plus aucun littéral de la table). `theme.rs` vérifie que `motion.js` nomme les neuf `--fx-*`.

### 4.4 Palette Cercle (tâche 384)

Bloc `:root[data-theme="cercle"]`, juste après `:root` ; il ne redéfinit que des couleurs. Valeurs du prototype
(`docs/design/client_cercle/prototype/cercle.css`), qui font foi :

| Jeton | Valeur | Jeton | Valeur |
|---|---|---|---|
| `--bg` | `0.155 0.025 275` | `--copper`, `--gold` | `0.82 0.11 85` |
| `--bg-chrome`, `--bg-nav` | `0.125 0.022 275` | `--ally`, `--ally-strong`, `--blue` | `0.76 0.11 210` |
| `--surface` | `0.195 0.03 277` | `--foe`, `--foe-strong`, `--bad`, `--rose`, `--magenta`, `--ban` | `0.72 0.14 22` |
| `--surface-2` | `0.182 0.028 277` | `--good`, `--mint`, `--chart-up`, `--chart-end` | `0.78 0.13 155` |
| `--surface-pop` | `0.235 0.034 278` | `--ban-ink` | `0.74 0.14 22` |
| `--ink` | `0.94 0.015 85` | `--violet` | `0.82 0.05 285` |
| `--ink-2` | `0.83 0.018 285` | `--rule` | `0.82 0.11 85 / 0.18` |
| `--muted` | `0.74 0.02 280` | `--muted-2` | `0.68 0.025 280` |

- `--fx-*` : cuivre et or en or, menthe en bleu allié, rose et magenta en rouge, violet en `0.82 0.05 285`, bleu en
  `0.76 0.11 210`, blanc et encre inchangés.
- Jetons créés par R7 : la correspondance de `prototype/map.js` (`remap`) donne leur valeur.
- Quelques règles sous `[data-theme="cercle"]`, reprises du prototype : filet de la barre de titre, entrée active et runes de la
  navigation en or (`.nav-group { --h: 85 !important }`, la teinte étant posée en ligne), puces de poste en or, axes de
  l'accueil en or puis en bleu, `.d-card { --hc: var(--gold) !important }`, pilier de la partie trouvée en bleu et rouge.
- Les arbres de runes, `--font-*`, `--r-*`, `--ease-*` et `--d-*` ne changent pas.

Tests ajoutés à `theme.rs` : le bloc Cercle ne définit que des jetons connus de `:root` ; toutes les couleurs nommées de `:root`,
hors arbres de runes, y ont une valeur ; contraste d'au moins 4,5:1 **dans les deux thèmes** pour `--ink`, `--ink-2`, `--muted`,
`--muted-2`, `--copper`, `--gold`, `--mint`, `--rose`, `--ally` et `--foe` sur `--bg`, `--bg-nav`, `--surface` et
`--surface-pop` (conversion OKLCH vers luminance écrite dans le test, ~15 lignes). Calculé pour les dix encres le 2026-12-27 : au
moins 5,7:1 dans Alchimie, 5,8:1 dans Cercle (`--muted-2` sur `--surface-pop`).

### 4.5 Captures et scènes manquantes (tâche 385)

`xtask/src/shots.rs` :

- `--theme alchimie|cercle` : pose `localStorage.theme` par `page.evaluate_on_new_document` avant d'ouvrir l'adresse. Sans
  l'option, le défaut de l'application. Un thème inconnu est refusé.
- `Scene` gagne `click: Option<&'static str>` : sélecteur cliqué après `settle`, suivi d'un second `settle`.
- **Contrôle des chevauchements** sur les scènes de l'écran `draft` : un script compare deux à deux les rectangles des éléments
  visibles `.d-portrait`, `.d-name`, `.d-sub`, `.d-swap`, `.d-pick-advice`, `.d-swap-banner`, `.draft-alert`, `.d-title`,
  `.d-tick`, `.d-head-bans`, `.d-balance` et `.d-row`, et rend les paires qui se recouvrent de plus de 1 px. Une paire est
  ignorée si l'un des éléments contient l'autre. Dans Cercle, une paire met la capture en échec ; dans Alchimie, elle s'affiche
  en `[INFO]` (hors périmètre).

`crates/ls-ui/src/backend/demo.rs` : des **variantes** plutôt que des copies de 4 000 lignes. `demo/variantes.json` associe à un
nom une scène de base et des valeurs à poser par pointeur JSON (`Value::pointer_mut`) :

```json
{"draft-jungle": {"base": "draft-pick", "set": {
  "/commands/draft_view/seals/me/role": "Jungle",
  "/commands/draft_view/seals/allies/0/role": "Top"}}}
```

`read()` cherche la scène, sinon la variante. Un pointeur absent de la base est un refus, pas un silence.

| Scène | Base | Montre |
|---|---|---|
| `draft-jungle`, `draft-mid`, `draft-bot`, `draft-support` | `draft-pick` | Toi à chaque poste, avec sur un allié les libellés les plus longs (`⇄ ordre · conseillé`, `⇄ rôle +1,4 pts`) |
| `draft-bans-cartes` | `draft-bans` | Quatre cartes de ban, dont une au texte sur deux lignes |
| `draft-demandes` | `draft-pick` | Deux demandes d'échange reçues, une alerte et un conseil de place |
| `draft-skins` | `draft-lock` | Quinze skins |
| `draft-vide` | `draft-pick` | Pas de champ select |
| `grimoire`, `editeur-runes` | `draft-pick`, `draft-lock` | Calques ouverts par un clic : `[data-open-grid]`, `.lo-page` |

Tests : une variante remplace bien ses valeurs et garde le reste ; chaque variante se lit dans les types de `ls_domain::view` ;
un pointeur inconnu est refusé ; `chaque_scene_a_ses_donnees` accepte les variantes ; `--theme` lu, inconnu refusé.

### 4.6 Draft en grand cercle (tâche 386)

**Places.** `crates/ls-ui/src/slot_logic.rs` (nouveau), pur et testé :

```rust
/// Place de chaque joueur d'un camp, 0 (top) à 4 (support), d'après son poste affiché.
pub(crate) fn slots(roles: &[&str]) -> Vec<usize>
```

1. Dans l'ordre reçu, un poste connu (`ROLE_LABELS`) dont la place est libre la prend.
2. Les autres (« — », poste en double) prennent ensuite les places libres, de haut en bas.

Côté allié, « moi » passe en premier : en cas de doublon, je garde ma place. Côté adverse, l'ordre reçu est celui des branches,
donc un camp encore caché se range de haut en bas. Le calcul vit dans `ls-ui` : ajouter un champ à `Member` casserait la parité.

Tests : cinq postes connus ; moi à chaque poste ; un rôle inconnu ; deux fois le même rôle ; tout inconnu ; moins de cinq
joueurs. Dans tous les cas, les places rendues sont distinctes.

**Attributs**, dans `screens/draft/view.rs`, sans autre changement du DOM :

- `data-slot` sur `.d-member` et `.d-me`, **réactif** (mémo sur les rôles du camp) : un échange de rôle déplace un joueur sans
  recréer les autres, dont la clé `(rang, empreinte)` ne change pas.
- `--p` sur `.d-balance`, avec la valeur de `local.fill`, déjà animée par `glide()` : `style=("--p", …)`. Sans valeur, le CSS
  prend 0,5.

**CSS**, sous `[data-theme="cercle"]`. Le prototype (`cercle.css`, 2e passe comprise) donne les valeurs. Repères, dans la scène
de 1920 × 950 :

- Les deux `.d-seal` sont superposés en `left: 240px; top: 262px` ; centre commun (500, 522). Le décor du camp adverse est masqué.
- Places, dans le repère du sceau, pour un portrait de 92 px (le mien, de 104 px, est décalé de −6 px sur les deux axes) :

| `data-slot` | 0 top | 1 jungle | 2 mid | 3 bot | 4 support |
|---|---|---|---|---|---|
| Allié (x, y) | 87, −47 | −32, 60 | −76, 214 | −32, 368 | 87, 475 |
| Adverse (x, y) | 341, −47 | 460, 60 | 504, 214 | 460, 368 | 341, 475 |

- Légendes à l'extérieur du cercle, alignées vers lui. Leur texte garde un fond translucide : la bande de runes passe derrière
  aux places 0 et 4.
- Sceau central en (370, 392), 260 px : arc conique à `--p`, bleu puis rouge, pourcentage au milieu.
- Panneau de décision `.d-row` en `left: 1000px; width: 460px; top: 112px; bottom: 22px`, pour les recommandations, les bans et
  les skins. Loadout inchangé à x = 1480.
- Bandeaux : alerte en haut du cercle (`left: 500px; top: 92px`), conseil de place dessous (`left: 360px; top: 158px`),
  demandes d'échange **sous** le cercle (`left: 230px; bottom: 12px`), là où le prototype les faisait passer sur le conseil.

En Alchimie, la draft est inchangée : `data-slot` et `--p` n'y ont aucun style.

### 4.7 Animations et clôture (tâche 387)

- **Animations en mode Complet**, dans un navigateur headless, par un script jetable hors dépôt : sceau au verrouillage, ban posé,
  bans révélés, transition de page, partie trouvée. Dans Cercle, aucune n'utilise de vert ni de violet d'Alchimie, et le sceau
  tombe sur mon portrait à une place autre que 0. Jamais de fenêtre réelle.
- **Bascule** : `THEME_DEFAULT` et `data-theme` d'`index.html` à `cercle` ; `WINDOW_BACKGROUND` à `(0x09, 0x0b, 0x17)`, la valeur
  de `--bg` de Cercle. Un utilisateur d'Alchimie voit ce fond bleu nuit, au lieu du vert nuit, avant la première image : accepté.
- `CHANGELOG.md` (`### 🎨 Style`), statuts, `docs/PROJECT_STRUCTURE.md` si l'arborescence y est décrite, et une ligne dans
  `.claude/rules/rust.md` : « couleurs de l'interface : jetons seulement, à vérifier dans les deux thèmes ».

## 5. Tâches

| # | Tâche | Pts | Dépend de |
|---|---|---:|---|
| 381 | Jetons : couleurs de `style.css` et de `runes.rs` nommées, camp et valeur séparés, test `theme.rs` ; captures « avant » d'abord | 5 | — |
| 382 | Sélecteur : `theme.js`, `ThemeMode`, choix au pied de la navigation, `localStorage`, tests | 2 | — |
| 383 | Couleurs des graphiques (`themed`) et palette de `motion.js` lue dans `--fx-*`, tests | 3 | 381, 382 |
| 384 | Palette Cercle : bloc de jetons, règles propres au thème, tests de complétude et de contraste | 3 | 381, 382 |
| 385 | `cargo xtask shots` : `--theme`, clic, contrôle des chevauchements ; variantes de scènes, tests | 5 | 382 |
| 386 | Draft en grand cercle : `slot_logic.rs`, `data-slot`, `--p`, CSS, tests | 5 | 384, 385 |
| 387 | Animations vérifiées, Cercle par défaut, CHANGELOG, statuts ; recette à @pj35 | 3 | 383, 386 |

Total : **26 points** (24 dans le design ; 385 passe de 3 à 5 pour le contrôle des chevauchements et les cinq postes). 381, 384 et
386 modifient `style.css` : jamais dans la même vague. 382 et 387 touchent `config/client.rs`.

## 6. Critères d'acceptation

Commandes depuis `rust/`.

1. `cargo test --workspace` vert, avec les tests du §4 ; les cas de parité sont inchangés
   (`git diff --stat 393d737 -- tests/fixtures/parity` vide).
2. `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
   `cargo clippy -p ls-ui --target wasm32-unknown-unknown -- -D warnings` et `cargo xtask layers` verts.
3. Tâche 381 : les captures Alchimie ont la même empreinte qu'avant (`sha256sum` sur `target/shots-avant` et
   `target/shots-apres`), sauf celles des scènes de draft, où seul le chrono peut différer (à comparer à l'œil).
4. `cargo test -p ls-ui --test theme` vert : aucune couleur en dur hors des jetons, palette Cercle complète, contraste d'au moins
   4,5:1 dans les deux thèmes.
5. `cargo xtask shots --theme cercle` sort 0 : aucun chevauchement sur les scènes de draft, aux deux tailles et pour les cinq
   postes.
6. `cargo xtask shots --theme alchimie` sort 0. Après la tâche 386, les trois scènes de draft d'origine sont identiques à celles
   de la tâche 381, chrono excepté.
7. Changer de thème s'applique sans recharger, graphiques compris ; après rechargement, le choix est gardé et le premier affichage
   a déjà les bonnes couleurs (vérifié en headless).
8. À 1280 × 800, la navigation tient sans défiler, avec les deux groupes de boutons (capture `donnees`).
9. Sans choix enregistré, l'application s'ouvre en Cercle (`THEME_DEFAULT` et `index.html`, tenus égaux par un test).
10. `CHANGELOG.md` (`[Unreleased]`), statut de cette spec, `TODO.md` et `docs/specs/README.md` à jour.

**Vérification de bout en bout** : `cargo xtask shots --theme cercle --out target/shots-cercle`, puis lecture de
`target/shots-cercle/index.html`. Recette par @pj35 : une vraie champ select en Cercle, de préférence à un poste autre que top,
bans et verrouillage compris, puis retour à Alchimie et redémarrage.

## 7. Hors périmètre

- ❌ Overlay en jeu : texte blanc sur fond transparent, sans thème.
- ❌ Taille des textes de la draft à 1280 × 800 (réduite à 67 %, 12 px s'affichent à 8) : déjà le cas dans Alchimie.
- ❌ Chevauchements existants de la draft en Alchimie : signalés en `[INFO]`, à traiter à part s'il y en a.
- ❌ Thème clair, thème suivant le système, couleurs réglables : personne ne les a demandés.
- ❌ Thème dans la base ou suivi d'une machine à l'autre : écarté en §2.
- ❌ Captures du README du dépôt (`docs/images/`) : elles montreront encore Alchimie, à refaire à la release si @pj35 le veut.

## 8. Écarts à l'implémentation

- `--page-bg` n'existait pas : le dégradé de page dépend de `--halo-1`, propre à chaque écran. Deux jetons
  de couleur à la place, `--halo-violet` et `--halo-cyan`.
- Les verts et les roses de R7 sont le plus souvent écrits en couleurs relatives aux jetons de camp et de
  valeur, pas un jeton par valeur ; `--glow-mint`, inutilisé, est retiré.
- Le choix du thème n'est enregistré qu'à un changement : sans choix, l'application suit son défaut.
- Espacements du pied de navigation resserrés sous 900 px de haut (la navigation défilait de 6 px).
- Draft : mon nom est aligné comme les légendes des alliés (146 px), sinon il sortait de la scène au mid ;
  espacement des légendes à 0,04em pour « Support · déduit 100 % ».
- La révélation des bans ne se rejoue pas en démonstration (il faut deux états successifs) : ses couleurs
  viennent de la palette `--fx-*`, vérifiée sur le tampon du ban et le sceau.
