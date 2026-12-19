# Plan — Build au verrouillage : OneTricks d'abord, LoLalytics en repli

Spec : ./spec.md (validée le 2026-12-19)

Commande de vérification, depuis `rust/` :

```bash
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo clippy -p ls-ui --target wasm32-unknown-unknown -- -D warnings && cargo xtask layers && cargo test --workspace
```

## Conception

- **Type commun** : `ls-domain::lolalytics::BuildStats`, des comptes de parties par option (runes primaires et
  secondaires, fragments, sorts, compétences, premiers objets, bottes, départs, combinaisons de core). `ls-scrape` le
  décode, `ls-draft` le lit : aucune nouvelle arête entre crates.
- **Calcul à part** : `ls-draft::loadout::lolalytics` rend le même `Build` et les mêmes `Substitution` que
  `loadout::build`, sans toucher à celui-ci. Le calcul OneTricks et ses cas de parité ne bougent pas.
- **Une seule lecture pour deux écrans** : aujourd'hui, la boucle (`ls-live::loadout`) et l'aperçu (`PageCache` de
  `ls-app`) ont chacun leur cache et leurs requêtes. Un chargeur commun dans `ls-live`, tenu par `Shared`, sert les
  deux : même build affichée et écrite (CA12), volume borné (contrainte « deux pages par source et par draft »).
- **Choix de la source par paire** : le chargeur rend une build complète et sa source, jamais une page OneTricks et une
  page LoLalytics ensemble (CA8). Si OneTricks refuse la page générale **ou** celle du duel, la paire entière vient de
  LoLalytics. Si LoLalytics échoue aussi alors que la page générale OneTricks est là, la build générale OneTricks est
  écrite, comme aujourd'hui.
- **Délai** : un refus OneTricks passe aussitôt au repli. Les deux pages LoLalytics se lisent ensemble : 15 s au pire
  (OneTricks général puis duel, puis LoLalytics), moins d'une seconde en pratique.
- **Arbres de runes** : `/lol-perks/v1/styles` du client dans la boucle, Data Dragon dans l'aperçu, convertis en une même
  table rune → (arbre, rangée).
- **Runes recomposées** : sur 57 pages relevées, la page la plus jouée selon LoLalytics est identique à la meilleure rune
  de chaque rangée, sauf une fois pour l'arbre secondaire. Recomposer par rangée ne dégrade donc pas la build générale.
- **Palier** : Maître+ sur 30 jours (@pj35, 2026-12-19, après la recette) ; d'abord celui de l'écran Données, comme pour
  le scrape.

## Tâches

| # | Tâche | Fichiers | Test écrit d'abord | Critères | Dépend de | Parallélisable |
|---|---|---|---|---|---|---|
| T1 | Type `BuildStats` et décodage `parse_build_stats` (pages générale et duel ; l'en-tête `cid`, `lane`, `vs` doit être celui demandé). Six pages réelles réduites au bloc `qwik/json`. | `ls-domain/src/{lib,lolalytics}.rs`, `ls-scrape/src/qwik.rs`, `ls-scrape/tests/{decode.rs,fixtures/lolalytics_*}` | Yorick : 77 893 parties, Grasp 48 % ; contre Aatrox : 2 534 parties, Conqueror 33,6 % ; en-tête d'un autre champion refusé | CA3, CA6 | — | non |
| T2 | **Structure** : `fetch_page` et `fetch_page_value` rendent `Result<_, ScrapeError>` au lieu de `Option` ; les appelants gardent leur comportement. | `ls-scrape/src/onetricks.rs`, `ls-scrape/tests/onetricks.rs`, appelants de `ls-live` et `ls-app` | 429 → `Status { status: 429 }` ; balise absente → `Decode` | CA11 | — | non |
| T3 | Lecture LoLalytics en draft : URL générale et `/vs/<adversaire>/`, **un seul essai** (ni délai de débit ni reprise du scrape), méthode de `Source` avec erreur par défaut. | `ls-scrape/src/{source,lib}.rs`, `ls-scrape/tests/lolalytics.rs` | URL exactes avec et sans adversaire ; un échec ne fait qu'un appel | CA2, CA13 | T1 | non |
| T4 | Build générale du repli : keystone, rangées, arbre secondaire (deux rangées différentes, arbre autre que le primaire), fragments, sorts, compétences. | `ls-draft/src/loadout/{mod,lolalytics}.rs`, `ls-draft/tests/lolalytics.rs` | Yorick, Ambessa et Olaf : composants les plus joués ; page valide sur les six fixtures | CA3, CA7, CA9 | T1 | non |
| T5 | Règle du duel : recul significatif, hausse significative, au moins un tiers de l'actuelle. Keystone changée : le reste de la page se recompose dans le nouvel arbre avec les comptes du duel. Constante `LOADOUT_MIN_RATIO_TO_CURRENT`. | `ls-draft/src/loadout/lolalytics.rs`, `ls-domain/src/config/draft.rs`, `ls-draft/tests/lolalytics.rs` | Un test par condition manquante, un où la nouvelle l'emporte sans être la plus jouée ; les trois cas réels de CA6 ; page valide après changement d'arbre | CA4, CA6, CA7 | T4 | non |
| T6 | Sets d'objets du repli : un par premier objet, classés au ratio duel ÷ général parmi ceux joués au moins un tiers aussi souvent que le plus joué au duel ; contenu tiré des comptes généraux. | `ls-draft/src/loadout/lolalytics.rs`, `ls-draft/tests/lolalytics.rs` | Ordre par ratio, trois sets au plus, premier objet sous le tiers écarté du classement au duel, complément par popularité générale | CA5, CA9 | T4 | non |
| T7 | **Structure** : sortir la lecture et le calcul de `Monitor` vers un chargeur `ls-live/src/builds.rs` tenu par `Shared`, OneTricks seul ; `read_tier` descend de `ls-app` vers `ls-db`. Aucun changement visible. | `ls-live/src/{builds,loadout,monitor,shared,lib}.rs`, `ls-db/src/repo/`, `ls-app/src/views/data.rs` | Tests existants de `ls-live` verts sans modification ; deux demandes simultanées de la même page ne font qu'une requête | CA1 | T2 | non |
| T8 | **Le correctif** : repli LoLalytics dans le chargeur, refus gardé pour la cible, causes journalisées, message si les deux sources échouent, noms d'objets lus dans le client pour le titre des sets (titre sans nom s'ils manquent). | `ls-live/src/{builds,loadout}.rs`, `ls-live/tests/{regression,draft}.rs`, `ls-live/tests/common/mod.rs` | `regression.rs` : OneTricks en 429, Yorick verrouillé contre Aatrox → page de runes écrite avec Conqueror (**rouge avant, vert après**) ; OneTricks répond → LoLalytics jamais appelé ; duel LoLalytics absent → build générale ; deux échecs → rien d'écrit, une alerte, la boucle continue ; horloge en pause pour le délai | CA1, CA2, CA8, CA9, CA10, CA11, CA13 | T3, T5, T6, T7 | non |
| T9 | Aperçu de la draft branché sur le chargeur commun, `source` à `onetricks` ou `lolalytics`. « 3 pages » en repli : indisponible, avec la raison (LoLalytics ne publie pas de pages complètes). | `ls-app/src/{commands,views}/loadout.rs`, `ls-app/src/state.rs`, `ls-domain/src/view/loadout.rs`, `ls-ui/src/screens/draft/{loadout,runes}.rs` | Aperçu et build écrite identiques pour la même cible en repli ; textes « LoLalytics · 2 534 parties » et « OneTricks · … » ; `parity_loadout` vert sans modification | CA1, CA12 | T8 | non |
| T10 | Alerte visible : `api::on_alert` écouté une fois depuis la racine, bandeau refermable dans l'écran de draft, vidé à la draft suivante. | `ls-ui/src/{api,app}.rs`, `ls-ui/src/screens/{mod,draft/mod}.rs`, `ls-ui/assets/`, `ls-ui/demo/draft-lock.json` | L'alerte de la scène de démo remplit le bandeau ; une nouvelle draft le vide ; capture sans fenêtre | CA10 | — | oui |
| T11 | Documentation : ADR-006 (remplace ADR-003 : OneTricks puis LoLalytics, règle du duel), incident dans `BASCULE.md`, `CHANGELOG.md`, `TODO.md`. | `docs/adr/`, `docs/migration/BASCULE.md`, `CHANGELOG.md`, `TODO.md` | — (relecture) | contraintes | T9, T10 | non |
| T12 | Vérification complète, puis `cargo xtask dist` et recette en draft réelle par @pj35. | `LeagueStatsCoach_Release/` (hors git) | Commande de vérification ; journal de la draft | CA14, CA15 | T11 | non |

Ordre conseillé : T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12. Dès T8, l'import fonctionne à nouveau en draft.
T7 et T8 touchent la boucle de draft : réservées au modèle principal (CLAUDE.md).

## Suivi

- [x] T1
- [x] T2
- [x] T3
- [x] T4
- [x] T5
- [x] T6
- [x] T7
- [x] T8
- [x] T9
- [x] T10
- [x] T11
- [ ] T12

## Risques et points d'attention

- **Tranché (@pj35, 2026-12-19) : OneTricks donne la page générale mais refuse celle du duel.** Toute la build bascule
  sur LoLalytics, pour qu'elle reste adaptée au matchup.
- **Tests existants à modifier, sans les affaiblir** : `ls-live/tests/draft.rs` attend « page OneTricks indisponible »
  (T8 : le message nomme les deux sources) ; `ls-app` vérifie qu'un échec est relu à chaque demande (T9 : un refus est
  désormais gardé pour la cible).
- **Alertes plus nombreuses à l'écran** : aucune ne s'affichait. Celles de la collecte, de l'éclaireur ou d'un tour lent
  apparaîtront aussi si elles tombent pendant une draft.
- **Attente partagée** : la boucle peut attendre une lecture lancée par l'aperçu. Elle reste bornée par
  `LOADOUT_TIMEOUT_S` ; le verrou est par cible, pas global.
- **Route à confirmer en T8** : les noms d'objets viendraient de `/lol-game-data/assets/v1/items.json`, jamais lue par
  l'application. Sans réponse, seul le titre des sets perd le nom de l'objet.
- **Duel du plan de jeu** : toujours lu sur OneTricks seul, donc absent en cas de refus (hors périmètre). Il doit profiter
  du refus gardé, pour ne pas relancer la requête.
- **Pages de référence** : enregistrées le 2026-12-19 dans un dossier temporaire ; T1 les range dans les fixtures. Si
  elles ont disparu, les relever de nouveau et vérifier les chiffres de CA6.
- **Compilation** : une seule à la fois sur ce poste ; T10 est indépendante, mais elle attend son tour pour compiler.
