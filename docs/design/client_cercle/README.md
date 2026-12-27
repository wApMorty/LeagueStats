# Thème « Cercle d'invocation » : review et plan d'ajout

Review du 2026-12-27 de la direction **1a** de [`Draft Directions.dc.html`](../client_alchimie/Draft%20Directions.dc.html),
confrontée aux écrans du client Rust (`rust/crates/ls-ui`, commit `c8b1b10`).
Revue le même jour après la bascule Rust (`fae8f0f`) : feuille de style et `motion.js` identiques, le plan tient.

- **Voir le résultat** : ouvrir [`index.html`](index.html) dans un navigateur. 30 vues avant/après, aux deux tailles.
- **Prototype** : [`prototype/`](prototype/), jetable. Il transforme le CSS de la build de démo, l'application n'est pas modifiée.
- **Décidé le 2026-12-27** : voir [SPEC-70](../../specs/SPEC-70-theme-cercle-d-invocation.md), qui prime sur ce document (Cercle par défaut à la clôture).
- `captures/` n'est pas commité : `prototype/run.js` les régénère (`AVANT=1` pour Alchimie).

## 1. Verdict

À ajouter, comme **second thème au choix**, Alchimie restant le défaut. La maquette ne dessine qu'un écran (la draft,
phase de picks) sur les 18 entrées de navigation, mais sa palette s'étend à tous les autres sans toucher à leur mise en page.
Seule la draft change de composition.

| Ce que 1a fait mieux | Pourquoi |
|---|---|
| Vis-à-vis lisibles | Chaque allié est à la même hauteur que son adversaire de poste. Avec deux pentacles, il faut chercher la paire |
| Un seul accent | L'or dit « sélection, action, toi ». Alchimie en utilise cinq (cuivre, or, violet, bleu, magenta) |
| Camp et valeur séparés | Bleu = allié, vert = positif. Dans Alchimie, la menthe dit les deux |
| Codes du jeu | Bleu contre rouge se lit sans apprentissage |

## 2. Ce qui ne marche pas tel quel dans la maquette

| # | Problème | Correction retenue dans le prototype |
|---|---|---|
| 1 | **Ne tient pas** : cercle de 1220 px + recommandations de 440 px + colonne loadout de 440 px = 2100 px, pour 1920 disponibles | Cercle de rayon 290 centré en (500, 522), panneau de 460 px à x = 1000, loadout inchangé à x = 1480 |
| 2 | Une seule phase dessinée : ni bans, ni skins, ni stratégies, ni grimoire, ni loadout | Le panneau de droite change de contenu selon la phase, au même endroit |
| 3 | Boutons d'échange, ordre de pick, alertes et conseil de place absents (ajoutés depuis) | Légendes à l'extérieur du cercle : les boutons ne passent plus sous le portrait suivant |
| 4 | Navigation à 11 entrées de 38 px ; il y en a 18 | Hauteurs actuelles gardées (34 px, 29 px sous 900 px de haut) |
| 5 | Titres de navigation à 11 px | 12 px, minimum du client |
| 6 | Suppose que tu joues top : « moi » est toujours en haut | Placer chacun **selon son rôle**, sinon le vis-à-vis est faux dès que tu joues ailleurs (§4, tâche E) |
| 7 | Le rouge dit à la fois « adversaire » et « négatif » | Accepté : le signe (`−4,8`) ou le mot (« Défaite ») accompagne la couleur |

Contrastes calculés sur le fond, les cartes, les popovers et la navigation : 4,6:1 au minimum (le gris 0.62 des titres de
navigation, que le prototype éclaircit à 0.68), 6,3:1 et plus pour les couleurs de sens. Le seuil est 4,5:1.

## 3. Écran par écran

« Palette » : couleurs seulement, aucune règle de mise en page.

| Écran | Travail | À noter |
|---|---|---|
| Coque, navigation | Palette | Runes et entrée active en or, plus de teinte par groupe ; liseré arc-en-ciel remplacé par un filet or |
| Accueil, file en cours | Palette | Axe 1 en or, axe 2 en bleu, au lieu de violet et bleu |
| **Draft** : bans, picks, verrouillé | **Composition** | Grand cercle, sceau central, panneau de décision |
| Grimoire des champions, éditeur de runes | Palette | Les arbres de runes gardent leurs couleurs |
| Partie trouvée | Palette | Pentacle or, pilier bleu et rouge : les deux camps |
| En partie (3 états) | Palette | Noms alliés en bleu, plus en vert |
| Parties, partie, post-game | Palette | Types d'événements (dragon, Nashor…) inchangés |
| Rang, Profil | Palette | La file flexible garde sa teinte violette |
| Progression, Méta, Plans de jeu | Palette | Puces de poste en or : la couleur par rôle créait un orange voisin de l'or |
| Calibration, Données, Pool, Stratégies | Palette | — |
| Historique, Collection, Lobby, Social | Palette | — |
| Overlay en jeu | Aucun | Texte blanc sur fond transparent, hors thème |

## 4. Plan

Mesuré dans le code : 340 couleurs `oklch(L C H…)` écrites en dur dans `style.css` (79 distinctes), 51 dans le Rust, 9 dans `motion.js`.
C'est le vrai travail : un thème ne peut pas remplacer une couleur qui n'a pas de nom.

| Tâche | Contenu | Pts | Dépend de |
|---|---|---:|---|
| A | **Jetons** : couleurs en dur de `style.css` remplacées par des variables, transparences en `oklch(from var(--x) l c h / a)`. Nouveaux jetons `--ally`, `--foe`, `--good`, `--bad`, séparés de `--mint` et `--rose`. Aucun changement visible | 5 | — |
| B | **Sélecteur** : `<html data-theme>`, choix « Alchimie / Cercle » au pied de la navigation, mémorisé dans `localStorage` et posé avant le premier affichage par `motion.js` (la CSP interdit un script en ligne) | 2 | — |
| C | **Couleurs venues du Rust et de `motion.js`** : une fonction dans `ls-ui` remplace les littéraux connus par leur jeton à l'affichage ; `motion.js` lit sa palette dans les variables CSS | 3 | A |
| D | **Palette Cercle** : bloc `:root[data-theme="cercle"]`, plus les quelques règles du §3 | 3 | A, B |
| E | **Draft en grand cercle** : `--p` (part de victoire) sur `.d-balance` et `data-slot` (rang du rôle) sur chaque membre, dont toi ; le reste en CSS sous `[data-theme="cercle"]`. Test de l'attribution des places : rôle inconnu, rôle en double, toi hors top | 5 | D |
| F | **Captures** : `cargo xtask shots --theme`, et scènes manquantes (bans avec cartes, demande d'échange, draft vide, deux calques) | 3 | B |
| G | **Animations et clôture** : sceau, ban, transition et partie trouvée vérifiés en mode Complet, recette, CHANGELOG | 3 | C, E, F |

Total : **24 points**. A, B et D suffisent pour livrer la palette partout (les graphiques gardent alors leurs couleurs Alchimie) ;
E est indépendante de C.

Choix faits, avec leur raison :

- **Même DOM pour les deux thèmes.** Prouvé par le prototype : la draft change de composition avec du CSS et deux attributs. Un second écran de draft serait à maintenir en double.
- **`localStorage` plutôt que la base** : ni migration, ni commande Tauri, ni flash au démarrage. Le réglage ne suit pas une copie de la base ; c'est le compromis.
- **Littéraux du Rust convertis à l'affichage, pas à la source** : 75 cas de parité contiennent ces couleurs, et SPEC-69 les a gardés gelés, sous `rust/tests/fixtures/parity/`.

## 5. Critères d'acceptation

1. Tâche A : captures Alchimie identiques avant et après, aux deux tailles (seul le chrono de draft peut différer).
2. Aucun `oklch(` hors des blocs de jetons dans `style.css` (`grep`).
3. Changer de thème s'applique sans recharger ; redémarrer garde le choix, sans flash.
4. Draft : aucun chevauchement à 1906 × 972 et 1280 × 800, pour les cinq postes et avec les deux boutons d'échange sur chaque allié.
5. Texte à 4,5:1 au moins sur son fond, dans les deux thèmes.
6. `cargo test --workspace`, `clippy` (dont `wasm32`) et cas de parité au vert.

## 6. Arbitrages à valider

| Sujet | Recommandation | Autre option |
|---|---|---|
| **Moment** | Juste après la release 10.0.0 : la migration est close et le gel levé (2026-12-27). La spec devra entrer dans la roadmap, `TODO.md` refusant « toute nouvelle spec d'interface hors roadmap » | Avant la release : le thème partirait dans la 10.0.0, avec la bascule |
| **Portée** | Second thème au choix | Remplacer Alchimie : la tâche B tombe, mais plus de retour arrière |
| **Draft** | Grand cercle | Palette seule : la tâche E tombe (−5 pts), mais aussi l'intérêt principal de 1a |

## 7. Non vérifié

- **Animations** : les captures sont en mode Réduit. La palette de `motion.js` n'est pas convertie dans le prototype.
- **Contenus absents de la démo** : cartes de ban remplies, demande d'échange reçue, bandeaux de refus, liste de nombreux skins.
- **Poste autre que top** : le prototype place toujours « moi » en haut.
- **Vraie champ select** : aucune partie jouée avec ce thème.
- **1280 × 800** : la draft est réduite à 67 %, ses textes de 12 px s'affichent donc à 8 px. C'est déjà le cas dans Alchimie.
