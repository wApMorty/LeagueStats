# ADR-006 — Build au verrouillage : OneTricks d'abord, LoLalytics en repli

**Date** : 2026-12-19
**Statut** : Accepté (@pj35). Remplace [ADR-003](ADR-003-onetricks-temps-reel.md) pour l'application Rust.
**Spec liée** : [build-repli-lolalytics](../../specs/build-repli-lolalytics/spec.md)

## Contexte

ADR-003 faisait de OneTricks la seule source de la build, le User-Agent de navigateur suffisant à passer
son contrôle anti-bot. Ce n'est plus vrai pour l'application Rust : le site lui répond 429
(`X-Vercel-Mitigated: challenge`). Le 2026-12-18, une partie s'est jouée sans runes écrites, et l'alerte
n'était affichée nulle part.

LoLalytics se lit depuis la phase 2 par un simple GET (0,2 à 0,3 s) et publie, en général et par duel, le
pick rate de chaque rune, sort, objet et ordre de compétences.

## Options étudiées

| Option | Pour | Contre |
|---|---|---|
| Régler le client HTTP pour passer le contrôle | Aucun changement de source | Contourner une protection anti-bot : écarté |
| LoLalytics seul | Une seule source, des milliers de parties par duel | Perd les one-tricks et les pages de runes complètes |
| **OneTricks, puis LoLalytics** | Rien ne change quand OneTricks répond ; toujours une build sinon | Deux décodeurs et deux règles de duel |

## Décision

1. OneTricks est demandé d'abord. S'il donne tout ce qui est demandé, duel compris, LoLalytics n'est pas lu.
2. Sinon, toute la build vient de LoLalytics. Les pages générale et du duel sont toujours du même site : un
   pick rate ne se compare jamais d'un site à l'autre.
3. La build générale de OneTricks reste le dernier recours si le duel manque partout.
4. Le repli garde le principe de SPEC-15 et SPEC-60 : comparer le pick rate du duel au pick rate général. Un
   composant change si l'option actuelle recule significativement, si la nouvelle monte significativement, et si
   elle est jouée au moins un tiers aussi souvent que l'actuelle. Le même tiers s'applique aux premiers objets.

Pourquoi « recul et un tiers » : OneTricks compte une quarantaine de parties par duel, LoLalytics des milliers.
La hausse seule y devient significative pour des options marginales. Sur 324 cas (Yorick, Ambessa, Olaf), elle
donne 152 changements, dont 44 vers une option jouée à moins de 5 % ; la règle retenue en donne 53, aucun ne
remplaçant une option en hausse. C'est un choix de cohérence : aucun gain de winrate n'est démontré.

## Conséquences

- **Volume** : au plus deux pages par source et par draft, gardées pour la session. Un refus de OneTricks vaut
  jusqu'à la draft suivante : pas de nouvel essai.
- **Visibilité** : la source est affichée sur la page de runes, la cause de chaque échec va au journal, et si
  les deux sources échouent, un bandeau le dit sur l'écran de draft.
- **Public différent** : LoLalytics mesure tous les joueurs d'un palier, pas des one-tricks. Les deux builds
  peuvent différer.
- **Palier et période** (@pj35, 2026-12-19) : Maître+ sur 30 jours pour les builds, quel que soit le palier des
  données de draft. Étude sur Yorick, Ambessa et Olaf face à 18 adversaires : contre Diamant+ sur 14 jours, 4
  keystones sur 57 changent, et l'écart moyen à sept pages OneTricks enregistrées passe de 0,107 à 0,101
  (keystones) et de 0,192 à 0,170 (premier objet, quatre pages). Le gain est faible. Prix : moins de parties par
  duel (médiane de Yorick : 453 au lieu de 772).
- **Runes recomposées** : LoLalytics publie les runes une à une. La page est valide pour le client, mais peu de
  joueurs la prennent peut-être telle quelle ; les « 3 pages » au choix n'existent pas en repli.
- **Sans OneTricks**, les objectifs du coach de gameplay et le duel du plan de jeu restent absents.
- **Non mesurés** dans l'étude : l'arbre secondaire, les fragments et les objets.
- **Fragilité** : l'état Qwik de LoLalytics peut changer sans préavis, comme la page de OneTricks.
