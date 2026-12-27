# Build au verrouillage : OneTricks d'abord, LoLalytics en repli

- Statut : validée (@pj35, 2026-12-19)
- Risque : risqué (boucle de draft du Live Coach, dépendance externe, ADR-003 à réviser)

## Objectif

Au verrouillage de son champion, @pj35 reçoit toujours une page de runes, des sorts et des sets d'objets
adaptés au duel, même quand OneTricks refuse la requête. Si aucune source ne répond, il le voit à l'écran
pendant la draft, pas une fois en partie.

## Constat (2026-12-18)

- Partie de 22:13, Yorick top : « Build non importée : page OneTricks indisponible pour Yorick top ». Rien n'a
  été écrit dans le client.
- Cause probable : OneTricks répond 429 avec `X-Vercel-Mitigated: challenge` (contrôle anti-bot). Reproduit avec
  `curl` et le User-Agent de l'application Rust ; le code Python a reçu la page (200) juste après. Le code HTTP de la
  partie elle-même n'est pas connu : `ls-scrape::onetricks::fetch_html` jette l'erreur.
- L'alerte est publiée (`ls-app::bridge`, événement `alert`), mais aucun écran de `ls-ui` ne l'écoute.
- LoLalytics répond sans blocage en 0,2 à 0,3 s. Yorick top : 77 893 parties en général, 2 534 contre Aatrox. Les
  deux pages donnent le pick rate de chaque rune, fragment, paire de sorts, départ, bottes, objet par rang d'achat
  et ordre de compétences.
- LoLalytics ne donne **pas** les pages de runes complètes (seulement la plus jouée et la plus gagnante), ni, au
  duel, les combinaisons de core (`builtBootSet3` vide, `itemSets` absent).

## Règle de calcul du repli

Le repli ne prend pas « ce qui est le plus joué » au duel. Il compare, comme aujourd'hui (SPEC-15 §3.2.1, SPEC-60),
le pick rate au duel au pick rate général du champion :

1. la build de départ est la plus jouée du champion à ce poste, en général ;
2. un composant (keystone, runes, sorts, compétences) change si les trois conditions sont réunies :
   - l'option actuelle **recule significativement** au duel (test binomial, `LOADOUT_MATCHUP_ALPHA`) ;
   - la nouvelle **monte significativement** au duel (même test : la règle actuelle) ;
   - la nouvelle est jouée au duel **au moins un tiers** aussi souvent que l'actuelle ;
   entre plusieurs options, la plus jouée au duel ;
3. les sets d'objets, un par premier objet, sont classés par ratio pick rate au duel ÷ pick rate général, parmi les
   premiers objets joués au duel au moins un tiers aussi souvent que le plus joué (@pj35, 2026-12-19 : le minimum de
   3 parties des duels OneTricks mettait en tête un objet à moins de 5 % dans 49 duels sur 54 ; avec le tiers, aucun).

Le test porte sur toutes les parties du duel : ni plafond d'échantillon, ni plancher fixe de pick rate. Le winrate
n'entre pas dans le choix (biais de sélection, ADR-001).

### Pourquoi cette règle (étude du 2026-12-19)

Yorick, Ambessa et Olaf au top, 18 adversaires chacun, 1 594 à 7 384 parties par duel (Émeraude et plus, 14 jours).
Six composants par duel, soit 324 cas : keystone, sorts, compétences et les trois rangées de l'arbre primaire.

| Règle | Changements | Option actuelle en hausse au duel |
|---|---|---|
| Hausse significative seule | 152, dont 44 vers une option jouée à moins de 5 % | 43 |
| Plancher fixe à 20 % | 62 | 11 |
| Recul + un quart de l'actuelle | 54 | 0 |
| **Recul + un tiers de l'actuelle (retenue)** | **53** | **0** |

- Les pages de duel OneTricks des fixtures comptent 40 parties, celles de LoLalytics des milliers : la hausse seule y
  devient significative pour des options marginales (Olaf contre Malphite : Grasp à 0,2 % contre Conqueror à 94 %).
- Un plancher fixe laisse remplacer une option qui monte (Yorick contre Garen : Grasp passe de 48 % à 55 %) et son
  réglage pèse sur le résultat ; entre un quart et un tiers de l'actuelle, il ne bouge presque pas.
- Le winrate ne départage pas les règles : +0,5 point pour les changements retenus, à ± 0,3 près. Le choix repose sur
  la cohérence des changements, pas sur un gain démontré.
- Non mesurés : l'arbre secondaire, les fragments et les objets.

## Hors périmètre

- Contourner le contrôle anti-bot de OneTricks (User-Agent, empreinte TLS, cookies, résolution du défi). Un refus
  fait passer au repli.
- Calculer les objectifs du coach de gameplay et le duel du plan de jeu (or et XP à 15 min) à partir de LoLalytics :
  sans OneTricks, ils restent absents comme aujourd'hui.
- Corriger le client Python, retiré en fin de bascule (SPEC-69).
- Modifier le calcul quand OneTricks répond.

## Critères d'acceptation

Tests hermétiques : fausses sources et fixtures enregistrées, aucun accès réseau.

- [ ] CA1 — OneTricks répond : la build écrite est identique à celle d'aujourd'hui (tests de parité `parity_loadout`
      verts, sans modification) et LoLalytics n'est pas appelé.
- [ ] CA2 — OneTricks échoue (429, délai dépassé, page illisible) : runes, sorts et sets d'objets de LoLalytics sont
      écrits. Test de régression dans `ls-live`, rouge avant le correctif, vert après.
- [ ] CA3 — Repli, adversaire inconnu : chaque composant est le plus joué du champion à ce poste.
- [ ] CA4 — Repli, adversaire connu : un composant ne change que si les trois conditions sont réunies. Un test par
      condition manquante (l'actuelle ne recule pas, la nouvelle ne monte pas, la nouvelle est sous le tiers), et un
      où la nouvelle est retenue alors que l'actuelle reste la plus jouée au duel.
- [ ] CA5 — Repli, sets d'objets : au plus `LOADOUT_ITEM_SETS` sets, un par premier objet, dans l'ordre du ratio duel ÷
      général. N'est classé qu'un premier objet joué au duel au moins un tiers aussi souvent que le plus joué ; le
      reste est complété par popularité générale.
- [ ] CA6 — Sur des fixtures enregistrées le 2026-12-19 :
      Yorick contre Aatrox prend Conqueror (8010) et Flash + Ignite ;
      Ambessa contre Renekton garde Grasp (8437), qui monte de 52 % à 71 % ;
      Olaf contre Malphite garde Conqueror (8010).
- [ ] CA7 — La page de runes du repli est toujours valide pour le client : une keystone, une rune par rangée primaire,
      deux runes de rangées différentes du même arbre secondaire, trois fragments.
- [ ] CA8 — Les pages général et duel viennent toujours de la même source : jamais un pick rate OneTricks comparé à un
      pick rate LoLalytics.
- [ ] CA9 — Si le duel est indisponible dans le repli, la build générale est écrite.
- [ ] CA10 — Les deux sources échouent : rien n'est écrit, la draft continue, et un message visible dans l'écran de
      draft le dit. Test sur l'événement `alert` affiché par `ls-ui`.
- [ ] CA11 — Chaque échec journalise sa cause (statut HTTP, délai dépassé ou décodage) et la source concernée.
- [ ] CA12 — L'écran de draft indique la source de la build (« OneTricks » ou « LoLalytics »), et l'aperçu
      (`draft_loadout`) montre la même build que celle écrite par le Live Coach.
- [ ] CA13 — Depuis le verrouillage, les deux sources comprises, la lecture est bornée : chaque requête est limitée par
      `LOADOUT_TIMEOUT_S`, et un refus immédiat de OneTricks déclenche le repli sans attendre ce délai.
- [ ] CA14 — `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` et `cargo xtask layers`
      passent.
- [ ] CA15 (non vérifié, accepté par @pj35 à la bascule du 2026-12-27 : OneTricks répond de nouveau) — Recette : une draft réelle avec OneTricks refusé écrit la page de runes avant le début de la partie.
      Vérifiée par @pj35, journal à l'appui.

## Contraintes

- Boucle de draft : best-effort, aucune erreur ne l'interrompt.
- Volume : au plus deux pages par source et par draft, gardées en mémoire pour la session. Pas de nouvel essai
  automatique sur OneTricks après un refus pour la même cible.
- Réglages dans `ls-domain::config`, valeurs nouvelles motivées en commentaire.
- Les pages et sets du joueur (sans le préfixe « LS ») ne sont jamais touchés ; une page choisie à la main prime.
- ADR-003 révisé ou remplacé : le User-Agent de navigateur ne suffit plus, LoLalytics devient le repli.
- Incident consigné dans `docs/migration/BASCULE.md` (gravité à confirmer, proposée : bloquant).

## Risques

- **Public différent** : LoLalytics mesure tous les joueurs Émeraude et plus, pas des one-tricks. La build de repli
  peut différer de celle de OneTricks.
- **Runes recomposées** : les pick rates sont publiés par rune, pas par page. Assembler les meilleures par rangée peut
  donner une page que peu de joueurs prennent telle quelle, surtout quand la keystone change d'arbre.
- **Core au duel** : sans combinaisons publiées, le contenu des sets vient des pick rates généraux ; seul le classement
  par premier objet dépend du duel.
- **Format non documenté** : l'état Qwik de LoLalytics peut changer sans préavis.

## Questions ouvertes

Aucune.
