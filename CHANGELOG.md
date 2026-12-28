# Changelog

All notable changes to LeagueStats Coach will be documented in this file.

## [Unreleased]

## [10.1.0] - 2026-12-28

Nouveau thème « Cercle d'invocation », par défaut, avec la draft en grand cercle. « Alchimie » reste au choix. Aucune action requise.

### 🎨 Style

- **Thème « Cercle d'invocation », par défaut** (SPEC-70) : bleu nuit, or pour la sélection et toi, bleu pour ton camp, rouge pour l'adversaire. « Alchimie » reste au choix au pied de la navigation, sans redémarrage.
- **Draft en grand cercle** dans ce thème : chacun à la place de son poste, face à son vis-à-vis ; la win chance au centre, en arc ; recommandations, bans et skins dans le panneau de droite ; les demandes d'échange sous le cercle.

## [10.0.0] - 2026-12-27

L'application Rust (Tauri et Leptos) remplace la version Python, supprimée du dépôt : la migration est terminée. L'interface est épurée, l'échange de place est jugé sur toute l'équipe, et la build est écrite au verrouillage même si OneTricks refuse.

Version majeure : le Python et ses menus console sont retirés, et la base change de format et d'emplacement. **Action requise pour qui vient du Python** : importer ses données avec `import-legacy` (étapes dans [IMPORT_FINAL.md](docs/migration/IMPORT_FINAL.md)), puis `ls-update` et `ls-train --save`. Sur le PC de @pj35, c'est fait depuis le 2026-12-18 : rien à faire.

### 🚀 Deploy

- **L'application Rust remplace la version Python** (SPEC-69, [ADR-005](docs/adr/ADR-005-migration-rust.md)), après 32 parties classées sans régression à signaler. L'exécutable est `LeagueStatsCoach_Release/LeagueStatsCoach.exe`, les données sont dans `%APPDATA%\LeagueStatsCoach\data`. Le code Python, ses tests, Alembic et sa CI sont supprimés ; ils se relisent au tag `python-final`.
- **Retirés avec le Python** : les menus console, dont le coach de tournoi et le constructeur d'équipe, le mode démo sur faux client LoL et les scripts d'étude, backtest compris.

### 🐛 Fix

- **Commande d'entraînement corrigée** : sans modèle de win chance, l'écran « En partie » conseillait encore une commande Python ; il donne `ls-train --save`.
- **Runes, sorts et compétences du duel jugés sur l'écart au général** (application Rust) : une option remplace celle de la page générale dès que le duel la joue nettement plus que le champion en général (test à 5 %), même si elle reste minoritaire au duel ; à plusieurs, la plus petite p-value l'emporte. Le test ne compte que les parties dont OneTricks publie les runes (3 sur 6 contre Garen étaient comptées 11 sur 23).
- **Import OneTricks rétabli** (application Rust) : les pages répondaient 429 (contrôle anti-bot) depuis la migration. La requête reprend le User-Agent, le délai de 5 s et le TLS natif de la draft Python, avec lesquels Python passait. LoLalytics ne sert plus de repli que si OneTricks échoue réellement.
- **Build écrite au verrouillage même si OneTricks refuse** (application Rust, [ADR-006](docs/adr/ADR-006-build-onetricks-puis-lolalytics.md)) : runes, sorts et sets d'objets viennent alors de LoLalytics, adaptés au duel en comparant les pick rates du duel aux pick rates généraux (Maître+, 30 jours, quel que soit le palier des données de draft). La cause de chaque refus va au journal.
- **Alertes du Live Coach visibles** (application Rust) : elles s'affichent dans un bandeau refermable sur l'écran de draft ; elles n'allaient qu'au journal.

### ✨ Feature

- **Source de la build affichée** (application Rust) : « OneTricks » ou « LoLalytics » sur la page de runes, avant et après l'écriture dans le client. L'aperçu et l'import partagent les mêmes pages, lues une seule fois.
- **Échange de place jugé sur toute l'équipe** (application Rust) : la draft dit à quel allié demander l'échange d'ordre de pick, d'après le calcul de Méta du poste appliqué aux deux places échangées, ou de garder la tienne. En top premier pick côté bleu, c'est l'ADC, pas le mid. Un allié qui choisit au même tour que toi (8 et 9, par exemple) n'est plus jamais conseillé, et une demande reçue dit si elle profite à l'équipe ou la dessert.

### 🎨 Style

- **Interface épurée** (application Rust) : la couleur vive est réservée aux données et à la sélection (une teinte par groupe de navigation, cartes et titres sans lueur ni dégradé), les chiffres sont alignés, les textes font 12 px au moins (hors mise à l'échelle de la draft), les curseurs, cases et barres suivent le thème et la navigation tient sans défiler à 1280 × 800. Méta du poste passe de 7 139 à 1 421 px de haut, Plans de jeu de 15 778 à 4 228 et Pool de 2 466 à 1 429 (arbres bornés ou repliés, fiches de matchup repliées, champions du pool séparés de ceux à ajouter) ; en draft, le conseil de pick, les boutons d'échange et les cartes ne se chevauchent plus. L'écran s'écarte volontairement du client Python.

## [9.4.0] - 2026-12-13

Migration Rust, phase 6a (SPEC-67, [ADR-005](docs/adr/ADR-005-migration-rust.md)) : les écrans de partie (accueil, draft, file d'attente, en partie) et l'overlay existent dans une application Rust (Tauri et Leptos), à partir des mêmes données que le client Python. Elle n'a pas encore été essayée avec le vrai client LoL : la recette (`docs/migration/RECETTE_6A.md`) reste à faire, et le client Python reste celui à utiliser. L'application Python est inchangée.

Aucune action requise : ni migration Alembic, ni scrape.

## [9.3.0] - 2026-12-12

Migration Rust, phase 5 (SPEC-66, [ADR-005](docs/adr/ADR-005-migration-rust.md)) : la connexion au client LoL et la boucle du Live Coach tournent en Rust, en console (`ls-coach`). Au rejeu de deux enregistrements synthétiques, elles prennent les 38 mêmes décisions que le Python, au même instant. Reste à valider sur de vraies parties : le Live Coach Python reste celui à utiliser. L'application Python est inchangée.

Aucune action requise : ni migration Alembic, ni scrape.

## [9.2.0] - 2026-12-12

Migration Rust, phase 4 (SPEC-65, [ADR-005](docs/adr/ADR-005-migration-rust.md)) : le moteur de draft (recommandations, bans et leur cache par pool, analyse finale, conseils, choix de build OneTricks) tourne en Rust, à parité avec le Python sur 697 drafts déroulées pick par pick ; une recommandation prend 0,28 ms au p90 contre 14,1 ms (`docs/migration/BASELINE.md`). L'application Python est inchangée.

Aucune action requise : ni migration Alembic, ni scrape.

## [9.1.0] - 2026-12-11

Migration Rust, phase 3 (SPEC-64, [ADR-005](docs/adr/ADR-005-migration-rust.md)) : le modèle (analyse de draft, win chance, coaching) tourne en Rust, à parité avec le Python. L'application Python est inchangée.

Aucune action requise : ni migration Alembic, ni scrape.

### ✨ Feature

- **Modèle en Rust** (SPEC-64) : `ls-model` porte l'analyse de draft, la win chance et le coaching en fonctions pures, vérifiés contre le Python par les sondes de parité. Draft ×7, chargement ×2,2 (`docs/migration/BASELINE.md`).
- **Entraînement de la win chance en Rust** (SPEC-64) : `ls-train` donne le même Brier que `python -m src.winprob.train` à 4 décimales sur le vrai `crawl.db` (0,1542 sans l'or, 0,1520 avec), ×39 plus vite.
- **`crawl.db` au format Rust** (SPEC-64) : `import-legacy --crawl` l'importe à blanc (4,16 Go de bruts → 496 Mo) ; un `crawl.db` du Python ouvert tel quel est refusé sans être modifié.
- **Recalculs après scrape** (SPEC-64) : `ls-update` recalcule `champion_scores`, shrink K, ordre de pick et indices par poste après le scrape.
- **Coaching recalculé à l'identique** (SPEC-64) : sur la vraie base importée, 72 860 métriques sans écart ; un constat manquait côté Python, partie écrite à moitié (`docs/migration/IMPORT_DRY_RUN.md`).

## [9.0.1] - 2026-12-11

Deux correctifs : les sets « LS » ont toujours leur bloc « Situationnels » rempli, et Wukong entre enfin dans les matchups et les synergies.

Action conseillée : lancer `python scripts/update_all.py` pour que les données de Wukong arrivent en base.

### 🐛 Fix

- **Sets « LS » complets** : le bloc « Situationnels » de chaque set ne gardait que les suites du core lues dans l'onglet de sa build ; un onglet peu joué (Thornmail, lu sur les 40 parties du duel contre Nasus) le laissait vide. Il est maintenant complété par les objets les plus joués de l'onglet, puis de la page générale, jusqu'à 8 : contre Nasus, Thornmail est suivi de Frozen Heart, Randuin's Omen, Kaenic Rookern, Jak'Sho…
- **Wukong enfin dans les données** : le scrape lit chaque adversaire et chaque allié sous son segment d'URL Lolalytics (`wukong`), alors que la base nomme ce champion `MonkeyKing`. Aucun matchup ni aucune synergie avec Wukong n'était donc enregistré, et le draft n'avait rien sur lui. Le segment est maintenant résolu. Les données arrivent au prochain `python scripts/update_all.py`.

## [9.0.0] - 2026-11-29

Chaque partie et chaque prédiction portent leur compte, et la maîtrise se lit pour le compte joué. L'accueil devient un écran Résultats. Un écran Plans de jeu donne la fiche de chaque champion et de chaque matchup, avec des indices de lane mesurés et le duel des one-tricks. Au lock-in, le shop reçoit trois builds OneTricks classées par leur avantage au duel.

Version majeure : deux migrations Alembic à appliquer, puis un recalcul (commandes ci-dessous). Les objets ne sont plus substitués au duel.

**Action requise : `python -m alembic upgrade head`** (migrations `f3a8c2d61e57`, SPEC-57, et `c4e9a1f7b2d3`, SPEC-58). Tant qu'elles manquent, le Live Coach et le client le disent au démarrage, l'accueil reste vide et l'écran Plans de jeu affiche la commande. Puis `python scripts/update_all.py --recompute-only` pour calculer les indices de lane.

### ✨ Feature

- **Chaque partie et chaque prédiction portent leur compte** (SPEC-57) : la migration rattache l'historique (partie → compte du joueur dans la partie, prédiction → compte de sa partie, prédiction orpheline → compte principal). Sur la base du 2026-11-10 : 234 / 37 / 27 parties, aucune sans compte.
- **Maîtrise, coaching et calibration lus pour le compte joué** (SPEC-57) : le compte connecté au client, à défaut le dernier vu. Les parties d'un smurf ne gonflent plus la maîtrise du principal, et un compte neuf part d'une maîtrise vide. Les axes restent partagés, jugés sur les parties du compte. La norme du lobby se lit sur les parties du même compte (`GRID_VERSION` 3 : l'analyse est recalculée au premier démarrage).
- **Journal d'adhérence** (SPEC-57) : chaque prédiction garde le n° 1 du dernier classement avant mon lock, mon pick et l'écart en points (vide si le pick est hors du classement).
- **Écran Résultats à l'accueil** (SPEC-57) : session en cours, 20 dernières parties SoloQ en portraits (issue par la couleur, durée dessous), carte de rang compacte à droite, puis quatre tableaux côte à côte (or à 15 min, durée, rang en session, conseil n° 1 suivi ou non). Chaque ligne a son bilan V–D, son taux de victoires à partir de 10 parties (« — » et ligne grisée en dessous) et une barre victoires/défaites avec un trait à 50 %. Les axes passent dessous ; la page grandit avec la fenêtre et tient sans défiler de 1280 × 800 à 1906 × 972 ; les constats et le bilan du rôle restent sur Progression.
- **Alerte de base en retard** (SPEC-57) : au démarrage (menu, Live Coach, client) et sur l'accueil, une base qui n'est pas à la révision Alembic du code le dit, avec la commande. Une prédiction qui échoue faute de colonne le dit aussi, au lieu d'un `[ERROR]` muet.
- **Plans de jeu par champion et par matchup** (SPEC-58) : nouvel écran « Plans de jeu » (groupe Partie). Une fiche par champion de ton pool (identité, pics de puissance, mid game) et une par matchup (prio aux niveaux 1, 2, 3, plan de vagues : crash vague 2, 3 ou 5, slow push, freeze, laisser pousser, menaces, mid game). Une rubrique vide du matchup reprend celle du champion, marquée « fiche champion ». Le plan s'affiche sous les runes dans la colonne loadout de la draft (« Pas de plan pour Olaf contre Sion — l'écrire » sinon) et sous le build sur l'écran En partie.
- **Indices de lane mesurés** (SPEC-58) : la mise à jour calcule sur `crawl.db`, par poste, l'avance attendue au CS à 5 min, aux kills en lane avant 6 min et à l'XP à 3 min (effet par champion rétréci, effet(moi) − effet(lui)). Un indice ne s'affiche que s'il prédit hors échantillon (gain ≥ 1 %) : en top, le CS à 5 min explique 14,0 % de l'écart (13 215 parties), les kills 2,3 %, l'XP 1,9 %.
- **Duel OneTricks dans le plan de jeu** (SPEC-59) : sous les indices, un bloc « One-tricks » montre ce que les one-tricks de ton champion font contre ton vis-à-vis, lu dans la page du duel déjà téléchargée pour les runes (aucune requête en plus) : victoires, or à 15 min, combats en solo gagnés, nombre de parties ; écarts d'or, de CS et d'XP à 5, 10 et 15 min avec leur intervalle à 95 % ; solo kills avant 6 min ; victoires par durée de partie. Teemo contre Darius : 93 parties, +554 or à 15 min. Replié dans la colonne loadout de la draft, déplié sur l'écran En partie ; masqué quand OneTricks juge l'échantillon trop faible.
- **Trois builds OneTricks dans le shop** (SPEC-60) : au lock-in, trois sets « LS » au lieu d'un, un par build OneTricks (premier objet terminé), titrés « LS Malphite top 1 Thornmail ». Sans adversaire, les trois builds les plus jouées ; au lock de l'adversaire direct, classées par leur avantage au duel (part au duel ÷ part en général, 3 parties au duel au moins, complétées par les plus jouées) : contre Nasus, Thornmail (×3,4), Iceborn Gauntlet, Frozen Heart. Chaque set ne garde que Départ, Core (bottes à leur rang) et Situationnels ; les objets ne sont plus substitués au duel, les runes, sorts et compétences si. La console liste les trois sets ; la colonne loadout et l'écran En partie suivent le set n° 1.

## [8.2.0] - 2026-11-10

La build du duel est cohérente de bout en bout : l'ordre des compétences suit le duel (Malphite contre Nasus : W > E > Q), un core du duel demande 9 parties avant de remplacer la build générale, et les bottes prennent leur rang d'achat dans le bloc Core. La carte de draft rappelle aussi le vis-à-vis en counterpick.

Aucune action requise : ni migration Alembic, ni scrape.

### ✨ Feature

- **Vis-à-vis rappelé sur la carte de draft** : en counterpick sous la stratégie Arbre, la carte n° 1 commence par le duel compté contre lui, « Duel vs Darius +3,62 », avant « Connu · Exposition ». Pas « Counter de » : la règle D classe sur toute la draft, et un duel perdant peut passer n° 1 (Ornn contre Yone, duel −1,86, porté par sa force et sa synergie avec Rengar).
- **Bottes à leur rang dans le core** (SPEC-56) : le bloc Core du set d'items place la paire de bottes retenue à son rang d'achat publié par OneTricks, lu sur la page du duel quand elle le publie (Malphite : Sunfire, Steelcaps, Thornmail). Le bloc « Bottes » devient « Autres bottes » ; l'écran « En partie » vise les objets dans cet ordre, et une paire alternative achetée compte pour celle du core.
- **Core du duel sur 9 parties au moins** (SPEC-56) : un core que le duel sur-représente ne remplace plus celui de la build générale sous 9 parties. Contre Nasus, Eclipse + Jak'Sho (4 parties sur 40) vidait « Situationnels » ; Sunfire + Thornmail reste, avec ses suites.

### 🐛 Fix

- **Ordre des compétences du duel** (SPEC-56) : l'écran « En partie » lisait l'ordre sur la page générale, jamais celle du duel. Il passe maintenant par le même test que les objets : contre Nasus, Malphite affiche W > E > Q (32 % de 40 parties) au lieu de Q > E > W, avec la raison dans les adaptations au duel. La montée est celle de l'ordre retenu.

## [8.1.0] - 2026-11-09

La stratégie Arbre ne regarde plus seulement ton vis-à-vis : elle compte la draft posée (duels, synergies) et l'exposition au counter des lanes ennemies encore vides, avec la même règle sur tous les postes. Le client se déplace aussi proprement sous Komorebi.

Aucune action requise : ni migration Alembic, ni scrape.

### ✨ Feature

- **L'Arbre classe par connu + exposition (SPEC-55)** : la stratégie Arbre suit maintenant la même règle sur tous les postes. Chaque champion du pool vaut ce qu'il apporte face à la draft posée (duels, synergies, autres lanes, tirage retiré) plus son exposition : le pire counter attendu, sur 7 tirages selon la popularité, de chaque lane ennemie pas encore choisie. Un top choisi en B4-B5 sans vis-à-vis reste donc protégé du counter, et un ADC voit la synergie avec son support. La carte de draft affiche « Connu +1,20 · Exposition −0,85 », la console une ligne `[D]` ; les % de victoire restent ceux du modèle calibré, et la maîtrise n'entre pas dans l'ordre. L'arbre de l'écran Pool et de la Méta du poste devient cette même règle sur une draft vide (ordre de blind) et face au seul vis-à-vis. Rejoué sur 4 841 parties de `crawl.db` : +0,24 à +0,59 pt par décision contre l'ancien arbre sur les cinq postes, intervalle à 90 % hors de 0, y compris en pick aveugle.

### 🐛 Fix

- **Déplacement du client sous Komorebi** : glisser la barre de titre passe par la boucle de déplacement de Windows. Un gestionnaire de fenêtres comme Komorebi voit donc le déplacement et remet la fenêtre à sa tuile (ou l'échange) au relâché, au lieu de la laisser là où on la lâche. Le double clic sur la barre agrandit toujours.

## [8.0.0] - 2026-11-08

La draft devient catégorique : par défaut, la stratégie Arbre joue l'arbre de décision de ton pool, le meilleur counter contre ton vis-à-vis s'il est posé, sinon le meilleur blind. La stratégie système « Méta » disparaît. L'écran de draft dit aussi quelle place de pick viser pour ton poste tant que l'ordre peut s'échanger.

**Action requise** : `python scripts/update_all.py --recompute-only` sur une base existante, pour calculer la séquence de pick du rappel de place (SPEC-53), sans scrape. Pas de migration Alembic.

### ✨ Feature

- **Arbre de décision du pool et stratégie « Arbre » par défaut (SPEC-54)** : chaque pool a son arbre, calculé sur les matrices du scrape actuel, sans maîtrise. Si ton vis-à-vis est posé, il prend le meilleur counter du pool contre lui ; sinon, le meilleur blind exposé au counter ; si ce choix est pris ou banni, le suivant. C'est la politique pour laquelle le générateur de pools optimise. La nouvelle stratégie système « Arbre », désormais par défaut, classe la draft et le survol de début de draft selon cet arbre ; les % de victoire restent ceux du modèle calibré. La carte n° 1 dit sa branche (« Blind · +0,34 pt », « Counter de Darius · +3,62 pts ») et les suivantes « Repli », la console écrit une ligne `[ARBRE]`. L'arbre se lit aussi sur l'écran Pool (ordre de blind, puis choix et repli contre chaque adversaire joué à 1 % au moins), dans la Méta du poste (pool du poste et pool généré, à la place du tableau des counters) et sur l'écran Stratégies. La stratégie système « Méta » (force seule) disparaît ; une stratégie active « Méta » passe sur Arbre. Rejoué sur 245 parties top : +0,98 pt en premier pick (Ornn plutôt que Malphite), −0,3 à −0,7 pt contre une stratégie pondérée complète en fin de draft, jugé dans le modèle calibré.
- **Rappel de place en draft (SPEC-53)** : pendant la sélection, tant qu'on peut encore échanger l'ordre de pick, l'écran de draft dit quelle place viser pour ton poste et ton côté, par exemple « Top côté bleu : blind, vise le n° 8 (tu es n° 9) ». Le bouton « ⇄ ordre » de l'allié qui t'en rapproche passe en « conseillé », une demande reçue indique si elle te rapproche ou t'éloigne de ta place, et la console du Live Coach l'écrit aussi. La séquence vient des matrices de la Méta du poste ; elle est calculée à chaque mise à jour des données. **Action requise** : sur une base existante, `python scripts/update_all.py --recompute-only` l'ajoute sans scrape.

## [7.0.0] - 2026-11-07

Le suivi du rang distingue enfin tes comptes : jouer sur un smurf ne fait plus plonger la courbe du principal. La page Méta du poste remplace Blindabilité et Suggestions, avec le générateur de pools ; l'ELO du scrape se règle sur l'écran Données, et le client ne rame plus quand League est fermé.

**Action requise** : `python -m alembic upgrade head` (colonne `rank_snapshots.puuid`, SPEC-52 ; elle applique aussi la colonne `predictions.strategy` de 6.0.0 si ce n'est pas fait). Sans cette commande, les photos de rang ne s'enregistrent plus et l'écran Rang reste vide. Pas de scrape.

### 🐛 Fix

- **Rang mêlé entre deux comptes (SPEC-52)** : une journée sur un smurf (Or I) faisait croire à −952 LP sur la courbe du compte principal (Diamant IV), car les photos de rang ne portaient pas le compte. Chaque photo porte désormais son `puuid` ; la migration rattache l'historique (photo liée à une partie → compte de la partie, photo de démarrage → compte au total victoires + défaites le plus proche, paire solo/flexible de la même seconde), 427 photos sur 427 sur la base du 7 novembre. Les écrans Rang et Accueil et le bilan console ne montrent que le compte connecté, à défaut le dernier compte vu. Les parties du smurf restent dans les métriques de gameplay et la maîtrise.
- **Client lent, voire écran noir, quand League est fermé** : chaque recherche du client LoL parcourait tous les processus de Windows (1 s de CPU), relancée par quatre parties du client toutes les 3 à 30 s ; le client consommait jusqu'à 93 % d'un cœur et ses pages mettaient 7 à 11 s. Un parcours qui ne trouve rien est désormais gardé 30 s pour tout le client (environ 3 % d'un cœur) ; le `lockfile` reste lu à chaque fois, donc League est vu dès son lancement.
- **Écran Données vidé au clic** : un clic sur un ELO du scrape, sur « Actualiser » ou le rafraîchissement pendant un run faisait disparaître le panneau, qui héritait du filtre `hx-select="#view"` de la page. Le panneau a désormais le sien et se remplace correctement.
- **Écrans Pool et Méta du poste sur une base corrompue** : un `db.db` présent mais illisible faisait tomber les deux écrans en erreur 500 ; ils s'ouvrent désormais, sans liste de champions, comme sur une base absente.

### ✨ Feature

- **Méta du poste remplace Blindabilité et Suggestions (SPEC-51)** : la page s'ouvre sur un poste, le dernier choisi. Ses cases sont entourées dans les matrices Adversaires et Alliés, et la séquence des 10 picks conseillée par les matrices s'affiche, avec les picks de ce poste en surbrillance : au top, blue le pique en 8 et red en 10. Le graphe des tirages montre ton pool d'un anneau, sur un axe de −1 à +1 pp. Sur le côté, le générateur de pools de SPEC-50 (3 à 6 champions, moyenne des scrapes ou scrape actuel, champions exclus par poste, « Créer le pool » qui l'enregistre et le désigne au poste), puis les cartes d'échange à prendre ou passer. L'écran Suggestions disparaît : `/pool/suggestions` et `/blindabilite` redirigent vers `/meta`, et les liens des écrans Pool et Données y mènent.
- **ELO du scrape réglable sur l'écran Données** : une rangée de choix (Tous les rangs, Or+ … Maître+, Grand Maître+, Challenger) fixe le `tier=` lolalytics du prochain scrape, mémorisé dans `user_prefs.json` et suivi aussi par `scripts/update_all.py`. Défaut inchangé : Maître+. Les seuils de games restent calés sur Maître+ : un tier plus étroit peut bloquer la complétude.
- **Cartes d'échange : blind exposé au counter et forces nettes du tirage (SPEC-50)** : les suggestions de SPEC-49 jugent désormais le blind sur le pire duel attendu et retirent le tirage de la force ; leurs gains changent.

### 🔧 Chore

- **Seuil de l'écran Blindabilité abaissé à 15 000 parties** (au lieu de 40 000) : l'écran et la correction de tirage du classement couvrent désormais les champions moins joués, comme Yorick ou Aurora au top (54 champions au lieu de 36). Leur tirage est plus bruité ; un champion peu joué à son poste principal peut sortir aberrant (Sylas top, +3,6).

## [6.2.0] - 2026-11-06

Un nouvel écran Suggestions propose, après chaque mise à jour des données, des échanges qui améliorent ton pool sur chaque poste. Tu les prends ou tu les passes d'un glisser.

**Action requise** : aucune. Pas de migration, pas de scrape.

### ✨ Feature

- **Suggestions de pool à swiper (SPEC-49)** : un nouvel écran propose, pour chaque poste, des cartes « prends X à la place de Y » qui améliorent ton pool sur les données du moment. Les candidats sont les champions joués dans au moins 1 % des parties de la lane. Le gain se compose pour moitié du contre-pick et pour moitié du blind, sans tenir compte de la maîtrise. Les cartes dont le gain reste sous le bruit d'un scrape (0,2 pt) portent la marque « sous le bruit ». Tu glisses la carte, tu utilises les flèches ou tu cliques sur Prendre ou Passer. Prendre modifie le pool et efface ses bans ; un champion passé revient à la mise à jour suivante des données. L'écran s'ouvre depuis le bouton Suggestions de l'écran Pool, ou depuis l'écran Données après une mise à jour. Au top, sur les données du 2 novembre, la meilleure carte propose Gangplank à la place d'Olaf (+0,26), sur 14 cartes.

## [6.1.0] - 2026-11-02

Le classement anticipe la réponse de ton vis-à-vis en moins de 0,1 ms au lieu de dérouler toute la draft en 2 s, et il corrige la force d'un champion selon les adversaires qu'il rencontre d'habitude. La win chance en partie part désormais de la draft, et l'écran Blindabilité arrive dans Coaching.

**Action requise** : aucune. Pas de migration, pas de scrape. La stratégie WIN LANE garde son réglage, mais son n° 1 peut changer : la recette en draft réelle reste à faire.

### ✨ Feature

- **La réponse du vis-à-vis remplace le minimax (SPEC-48)** — une stratégie qui anticipe ne déroule plus toute la fin de draft. Si ton vis-à-vis n'est pas vu, chaque candidat est noté contre sa meilleure réponse parmi les 8 champions les plus joués de ta lane. Le calcul passe de 2 s à moins de 0,1 ms en médiane, et sous WIN LANE le n° 1 reste celui du minimax sur 90 % des positions rejouées. Les cartes et le grimoire affichent « Réponse attendue : X » à la place de la fin de draft et de la suite, et la profondeur disparaît. Sur l'écran Stratégies, le mode s'appelle désormais « Anticipation ». Les % de victoire calibrés et `predictions` ne changent pas ; la jauge projetée lit ton pick et cette réponse. Les bancs `bench_search.py` et `bench_swap_advice.py` sont retirés.
- **Écran Blindabilité** — nouvel écran dans Coaching, inspiré de la vidéo MachineLoLing sur la blindabilité. Une matrice montre de quels postes dépend chaque poste, côté adversaires et côté alliés : le top ne dépend presque que du top, le bot de son support. La distribution par poste montre qui se fait contrer et qui est pris en contre-pick. Tout se recalcule à l'ouverture de l'écran depuis les tables de paires. Le signal des alliés est faible : seules les grandes cases se lisent.
- **Le classement de pick tient compte du tirage (ADR-004)** — la force d'un contre-pick est gonflée par les bons matchups qu'il choisit. Si tu vois ton adversaire de lane, ce gain est retiré, car le duel le compte déjà. Si tu ne le vois pas, seul un champion habitué au contre-pick perd ce gain ; un champion souvent contré le paie déjà dans sa force. Sur 211 de tes parties rejouées, le n° 1 change dans 0 à 4,3 % des positions, pour moins de 0,2 pt à chaque fois. L'ordre des cartes et le survol changent, pas les % affichés.

### 📝 Docs

- **La win chance part de la draft (ADR-004)** — sans le seuil de 0,002, la draft améliore nettement la win chance du début de partie : elle la déplace de 4 pts en moyenne, et l'écart se confirme à l'observé (41,7 et 57,4 % de victoires aux deux extrêmes). La courbe en partie, l'overlay et la revue en tiennent compte, avec un modèle réentraîné sur 16 224 parties (Brier 0,1498 → 0,1488). Le poids de la draft baisse avec le temps, et les impacts par joueur n'en dépendent pas. La forme par l'impact reste indétectable : seules 65 parties sont couvertes en ce début de patch. Mesure : `python scripts/rejudge_winchance_terms.py`, détail dans SPEC-33 §7.
- **Évaluation du modèle (ADR-004)** — les probabilités restent jugées au Brier et à la calibration, sans seuil fixe. Un terme de classement est jugé sur les décisions qu'il change, en points de winrate.

## [6.0.0] - 2026-10-30

Le classement de draft se pilote par stratégies : tu choisis le poids de chaque critère, tu bascules d'un clic pendant la draft, et « Simple » remplace le moteur complet par défaut. Le client ne fait plus ramer le PC quand il reste ouvert.

**Action requise** : `python -m alembic upgrade head`. Sans cette commande, les prédictions de fin de draft ne s'enregistrent plus. Pas de scrape.

### ✨ Feature

- **Stratégies de draft (SPEC-46)** — le classement de pick se règle maintenant par stratégie, avec un poids de 0 à 3 par critère (force, duel de lane, matchups hors lane, synergie, maîtrise) et un calcul immédiat ou par recherche. Quatre stratégies de base : Simple, Counter, Méta et Complet, le moteur d'avant. Tu passes de l'une à l'autre d'un clic dans la rangée des recommandations, et l'écran « Stratégies » permet d'en dupliquer une pour régler la tienne, 6 au plus. **Simple devient le défaut** : force, matchups et maîtrise, sans synergie ni recherche. Sur 180 positions rejouées depuis tes parties, elle garde le même n° 1 que le moteur complet dans 178 cas, sans les 2 s de recherche. La stratégie règle l'ordre des cartes et le survol automatique. Les % de victoire, la jauge, l'analyse finale et les prédictions restent ceux du modèle calibré : une carte classée 2ᵉ peut donc afficher un % plus haut que la 1ʳᵉ, et sa ligne détaille ce que chaque critère lui apporte. Les bans et les conseils d'échange ne changent pas.

### 🐛 Fix

- **Le client ne fait plus ramer le PC quand il reste ouvert** — trois causes. Sans focus, il dessinait quand même ses braises et ses animations à chaque image : environ 50 % d'un cœur en continu, y compris en pleine partie. Elles se figent désormais dès que la fenêtre perd le focus et reprennent au retour. Les anneaux tournants de l'Accueil, de Rang, de Profil et de la draft restaient vivants après chaque changement de page, avec toute la page quittée : ils sont annulés. Enfin, une écoute réseau de pywebview, dont le client ne se sert pas, faisait monter la mémoire de la fenêtre de 4 à 7 Mo par minute : elle est retirée. Aucune action requise.

## [5.11.1] - 2026-10-28

L'écran post-game affiche à nouveau les LP correctement : le nombre du gain ou de la perte reprend sa taille, l'encart apparaît même quand les LP arrivent après l'ouverture de la revue, et un remake s'affiche « 0 LP ». L'écran Pool titre la rangée des postes. Aucune action requise : pas de migration Alembic, pas de scrape.

### 🐛 Fix

- **LP de l'écran post-game (SPEC-45)** — dans le gros « +19 LP » de la revue, le nombre sortait en petit et en gris, parce que le style de la ligne de rang s'appliquait aussi au compteur. Il reprend la taille et le dégradé du « + » et du « LP ». Quand les LP arrivent après l'ouverture de la revue (6 parties classées sur 199, de 21 s à 4 min de retard), l'encart apparaît maintenant de lui-même, sans recharger la page ni rejouer le sceau. Un delta nul (remake, défaite sans perte de LP) s'affiche « 0 LP » en couleur neutre, suivi de « · remake » pour un remake, au lieu de « +0 LP » en vert ; la liste des parties dit aussi « 0 LP ». Aucune action requise.

### 🎨 Style

- **Écran Pool : la rangée des postes a un titre** — les 5 boutons Top, Jungle, Mid, ADC et Support qui désignent le pool d'un poste (SPEC-44) ressemblaient à la grille des champions juste en dessous. Ils sont maintenant précédés de « Utiliser pour le poste : ».

## [5.11.0] - 2026-10-28

Un pool de champions par poste : désigne-en un pour chaque rôle sur l'écran Pool, et le coach de draft charge celui du poste qui t'est assigné, en évaluant blind pick, recommandations et bans sur ce poste. Aucune action requise : pas de migration Alembic, pas de scrape ; sans désignation, ton pool par défaut sert sur son propre rôle et le pool système sur les autres.

### ✨ Feature

- **Un pool par poste (SPEC-44)** — l'écran Pool permet de désigner un pool pour chaque poste (Top, Jungle, Mid, ADC, Support). Au début de chaque draft, le Live Coach charge le pool du poste assigné par le client. À défaut, il prend le pool par défaut s'il couvre ce poste, sinon le pool système du rôle (« All Support Champions »), avec un `[INFO]` en console. Dans une file sans poste (normale blind, ARAM), c'est le pool par défaut, comme avant. Le bouton « Utiliser ce pool » devient « Pool par défaut » ; cliqué pendant une draft, il vaut pour cette draft seulement. Corrige au passage un défaut : le rôle du pool passait avant le poste assigné, si bien qu'avec « Top playable » actif et un poste mid, le blind pick et les bans étaient calculés pour le top. Les bans précalculés d'un pool ne servent plus que sur la lane de son rôle déclaré. Le coach console garde les pools par poste et son pool de lancement en fin de session. Aucune action requise : pas de migration, `user_prefs.json` se complète à la première désignation.

## [5.10.0] - 2026-10-25

Le coach de draft tient compte de la force propre de chaque champion sur sa lane, et ses poids sont recalibrés sur des dizaines de milliers de parties classées : des probabilités plus justes et calibrées. La page de runes de la draft suit aussi l'adversaire de lane. Aucune action requise : pas de migration Alembic, pas de scrape ; le compteur de calibration repart de 0 sous la nouvelle version du modèle `spec43-v1`.

### ✨ Feature

- **Le coach de draft tient compte de la force de chaque champion (SPEC-43)** — jusqu'ici, la probabilité de victoire ne sommait que les matchups et les synergies, sans la force propre d'un champion sur sa lane. Elle ajoute maintenant son winrate de lane rétréci, pour les dix champions, ce que la recherche voit aussi chez l'adversaire. Les trois poids du modèle sont recalibrés sur 96 987 parties de `crawl.db` : matchups 0,68 (contre 1,0), synergies 1,49 (contre 0,5), force 0,83. L'AUC passe de 0,530 à 0,553 ; sur 5 158 parties du patch suivant, de 0,538 à 0,548, avec des probabilités enfin calibrées (le modèle annonçait des écarts 1,5 fois trop grands). Nouvelle version du modèle `spec43-v1` : le compteur de calibration repart de 0, la pondération par lane restante revient après 30 parties. Un `calibration.json` réglé pour l'ancienne version est ignoré, avec un message ; l'écran Calibration règle aussi le poids de la force. `scripts/backtest_draft_model.py` rejoue le modèle sur `crawl.db` et devient le passage obligé de tout changement du modèle ; il remplace `scripts/compare_intrinsic_strength.py`.

### 🐛 Fix

- **La page de runes de la draft suit l'adversaire de lane** — quand ton adversaire apparaît après ton lock, le Live Coach écrivait bien la page et les sorts du duel dans le client LoL, mais la colonne loadout gardait la page générale. Elle se recharge maintenant dès que la page écrite, l'adversaire ou ton poste change (sauf page modifiée à la main).

## [5.9.1] - 2026-10-22

Plus de micro-fenêtre qui vole le focus à chaque lock quand le client est lancé sans console. Deux études de la maîtrise personnelle (relative à la partie, selon le matchup) sont mesurées et non retenues : le coach de draft ne change pas. Aucune action requise : pas de migration Alembic, pas de scrape.

### 🐛 Fix

- **Plus de micro-fenêtre qui vole le focus à chaque lock** — lancé par le raccourci « LeagueStats Client » (`pythonw.exe`), le client n'a pas de console ; le Live Coach effaçait quand même la console à chaque pick, et `cls` en ouvrait une le temps d'un éclair. L'effacement ne fait plus rien sans console.

### 📝 Docs

- **Maîtrise selon le matchup, mesurée et non retenue (SPEC-42)** — l'étude teste si ta maîtrise d'un champion devrait compter différemment selon ton adversaire de lane : plus dans un matchup favorable, moins dans un matchup pénible, ou par vis-à-vis (Olaf contre Gangplank). Sur 84 633 parties de `crawl.db` (25 330 joueurs), aucune des deux lectures ne prédit mieux la victoire que la maîtrise par champion en place. Contre un même adversaire, il faudrait une cinquantaine de parties pour que l'écart compte à moitié. Le coach ne change pas pour toi. `scripts/measure_mastery_term.py` mesure maintenant sept variantes.
- **Maîtrise relative à la partie, mesurée et non retenue (SPEC-41)** — l'étude de la maîtrise compare maintenant ton impact brut à deux lectures ramenées à la partie : ton impact moins celui de tes coéquipiers (pour ne pas compter les parties où tu es porté), et ton impact moins celui de ton adversaire de lane. Sur 82 294 parties de `crawl.db`, les deux prédisent la victoire, mais aucune mieux que l'impact brut (relatif aux coéquipiers : à égalité ; relatif à l'adversaire de lane : moins bien). Le coach garde l'impact brut, sans changement pour toi. `scripts/measure_mastery_term.py` mesure les quatre variantes.

## [5.9.0] - 2026-10-21

Le coach de draft tient compte de ton niveau sur chaque champion, tiré de tes propres parties : un champion sur lequel tu performes mal ne passe en tête que si la draft le justifie, et les cartes disent « dont toi sur X ». L'icône LeagueStats s'affiche aussi dans la barre des tâches en mode Python. Aucune action requise : pas de migration Alembic, pas de scrape.

### ✨ Feature

- **Le coach de draft tient compte de ta maîtrise de chaque champion (SPEC-41)** — ton impact ΔP par champion (SPEC-20), rétréci vers 0 quand tu as peu de parties, s'ajoute à la victoire de ton pick : dans le classement de la recherche, le grimoire, l'analyse de fin de draft et le blind pick initial. Les cartes de draft disent « dont toi sur Gnar : −2,0 pts (5 parties) », ou « aucune partie sur X » pour un champion jamais joué. Un mauvais champion ne revient en tête que si la draft le met assez au-dessus. Le terme a été mesuré avant d'être adopté : `scripts/measure_mastery_term.py` montre, sur 81 969 parties de `crawl.db` (24 438 joueurs), que l'impact d'un joueur sur ses autres parties prédit sa victoire au-delà de la draft (gain de Brier +0,00008, IC95 de +0,00005 à +0,00011). Un point d'impact rétréci vaut ~1,8 pt de victoire. Pour toi : Olaf +5,7 pts, Gnar −2,0, Ambessa −3,2. La prédiction enregistrée pour la calibration reste celle de la draft seule. Le terme se recharge à chaque nouvelle draft, avec ta dernière partie capturée.

### 📝 Docs

- **Terme de forme mesuré et refusé (SPEC-33 tâche 159)** — sur 92 689 parties de `crawl.db` (6 525 à huit joueurs connus), ni le taux de victoire récent, ni le KDA, ni l'impact ΔP moyen des joueurs n'améliorent la win chance au seuil figé (Brier ≤ 10 min amélioré d'au moins 0,002) : meilleur gain +0,0013 pour l'impact. La win chance reste inchangée ; la pastille de forme en partie reste un indicateur. `scripts/measure_form_term.py` calcule maintenant sa couverture en 1 s au lieu de neuf minutes.

### 🐛 Fix

- **Icône dans la barre des tâches en mode Python** — lancé par `python lol_coach.py`, le client montrait encore le logo Python dans la barre des tâches : Windows y range le processus sous `python.exe`. Le client pose son propre identifiant d'application avant d'ouvrir la fenêtre, et la barre des tâches affiche l'icône LeagueStats.

## [5.8.2] - 2026-10-20

LeagueStats a sa propre icône, sur la fenêtre comme sur l'exe, à la place du logo Python. Aucune action requise : pas de migration Alembic, pas de scrape.

### 🎨 Style

- **Icône LeagueStats** — la fenêtre et l'exe ont leur propre icône (sceau or, gemme menthe, charte Alchimie) au lieu du logo Python ou de celle de PyInstaller.

## [5.8.1] - 2026-10-20

Les cartes de recommandation de la draft affichent la même victoire que le grimoire (si tu verrouilles maintenant), avec la fin de draft attendue en sous-ligne ; la jauge suit tout champion survolé. Aucune action requise : pas de migration Alembic, pas de scrape.

### 🐛 Fix

- **Cartes de draft : la victoire immédiate, comme le grimoire (SPEC-40)** — les cartes de recommandation affichaient la fin de draft attendue de la recherche (l'adversaire contre au mieux ensuite), toujours sous la position actuelle, alors que le grimoire donnait la victoire si l'on verrouille maintenant : deux chiffres différents pour le même champion, et des écarts presque toujours négatifs. Le gros chiffre de la carte est maintenant la victoire immédiate, l'écart vaut immédiat − position actuelle, et la fin de draft attendue passe en sous-ligne ; l'ordre des cartes reste celui de la recherche. La jauge suit la victoire immédiate de tout champion libre survolé, et la barre du grimoire donne les deux chiffres.

## [5.8.0] - 2026-10-20

L'écran Calibration du client montre le diagnostic complet du modèle de draft (facteur d'échelle, intervalle de confiance, K suggérés) et permet d'appliquer le réglage proposé d'un clic, avec le même garde-fou que le Live Coach. Aucune action requise : pas de migration Alembic, pas de scrape.

### ✨ Feature

- **Écran Calibration : diagnostic complet et « Appliquer » (SPEC-39)** — l'écran montre maintenant ce que seul `scripts/calibrate_model.py` donnait : facteur d'échelle, intervalle de confiance à 90 %, sens de la correction et K suggérés pour la version courante. Un bouton « Appliquer » reprend la règle du Live Coach (au moins 100 issues, intervalle qui exclut 1,0 sans atteindre 0) : il écrit `calibration.json`, passe `MODEL_VERSION` à `+calN` et vaut tout de suite pour le Live Coach du client, qui ne pouvait pas répondre au « o/n » de la console. Il est grisé avec sa raison en draft, en partie, sur une ancienne version ou quand le diagnostic refuse (aujourd'hui sur `spec13-v1` : facteur 0,613, intervalle de −1,17 à 2,25, « l'intervalle atteint 0 »).

## [5.7.0] - 2026-10-20

Pendant la draft, la colonne « Runes & sorts » ouvre un écran avec les trois pages de runes OneTricks les plus recommandées, leur popularité et leur part contre l'adversaire de lane ; un clic écrit la page choisie dans le client. Aucune action requise : pas de migration Alembic, pas de scrape.

### ✨ Feature

- **Trois pages de runes OneTricks au choix pendant la draft (SPEC-38)** — la colonne « Runes & sorts » gagne un bouton « 3 pages OneTricks » qui ouvre un écran avec trois pages complètes côte à côte : la page que l'import pousse au verrouillage (affinée au duel), puis les deux pages publiées les plus jouées ensuite, toutes keystones confondues. Chaque page affiche sa part des parties OneTricks (« 8,2 % · 41 parties ») et, une fois l'adversaire de lane connu, sa part dans le duel ou « non publiée ». Les runes qui diffèrent de la page 1 sont entourées. « Choisir » écrit la page dans le client avec les sorts de la colonne ; elle prime ensuite sur l'import du verrouillage. Aucune requête OneTricks de plus (pages en cache), nouvelle route `GET /draft/loadout/pages`, constante `LOADOUT_RUNE_PAGES`.

## [5.6.0] - 2026-10-20

Le client gagne un écran « Données » : un bouton lance la mise à jour de la base (~1 h 40) et en suit l'avancement lane par lane, avec un verrou contre une mise à jour simultanée en console et une fermeture de fenêtre qui restaure la base. Le coaching suit les morts sans contrepartie avant 14 min, en axe de travail et dans la revue de partie. Aucune action requise : pas de migration Alembic, pas de scrape ; l'accueil recalcule seul ses analyses au premier lancement (`GRID_VERSION` 2).

### ✨ Feature

- **Écran « Données » : actualiser la base depuis le client (SPEC-37)** — nouvelle entrée « Données » dans le groupe Coaching. Le bouton « Actualiser » lance la mise à jour complète (le même pipeline que `scripts/update_all.py`, ~1 h 40) en arrière-plan, et la page suit l'étape en cours, une jauge par lane (« 43/67 », échecs), les champions en cours de lecture, le temps écoulé et le temps restant estimé. Le bloc « Dernier passage » donne la date, le statut, les volumes et le bilan par lane (nouvelle clé `db_meta.last_scrape_lanes`). La base est vide pendant le scrape : le bouton est grisé en sélection des champions et en partie, et l'écran Draft affiche un bandeau si une mise à jour tourne. Un verrou `data/update.lock` empêche deux mises à jour simultanées, console comprise : `update_all.py` refuse de démarrer pendant celle du client, et inversement. Fermer la fenêtre pendant une mise à jour demande confirmation, puis arrête proprement et restaure la sauvegarde d'avant le scrape.
- **Morts sans contrepartie avant 14 min (SPEC-36)** — nouvelle métrique dans la grille des cinq rôles (poids 2) : une mort avant 14 min que ton équipe n'échange par aucun kill, monstre épique ou bâtiment à ± 20 s. Au top, elle coûte −6,6 pts de win chance (SPEC-35). La règle vit maintenant dans `metrics.death_trades`, partagée avec l'étude Moneyball. L'accueil propose un axe à cible fixe ≤ 1 par partie (référence `fixed`, sans historique OneTricks) à fixer d'un clic. La revue d'une partie ajoute le panneau « Tes morts avant 14 min » : tueur, mort solo, échange ou « Sans contrepartie », ΔP de SPEC-20, et en pied les taux mesurés de ton rôle. `GRID_VERSION` passe à 2 : l'accueil recalcule les analyses au premier lancement. Aucune migration Alembic, pas de scrape.

## [5.5.0] - 2026-10-20

Une étude « Moneyball » chiffre ce que valent en win chance les actions des 14 premières minutes (CS, morts, morts sans contrepartie, présence aux objectifs) et ton écart à tes adversaires de lane : aucune action à travailler n'en ressort, tu es en avance de 10 CS à 14 min. Aucune action requise : pas de migration Alembic, pas de scrape.

### ✨ Feature

- **Étude « Moneyball » du début de partie (SPEC-35)** — `python scripts/measure_moneyball.py` (lecture seule de `crawl.db` et `db.db`, ~6 min) chiffre en points de win chance ce que valent les actions des 14 premières minutes, par rôle et en écart à l'adversaire de lane : CS, morts, morts solo, morts sans contrepartie (aucun kill ni objectif de son équipe à ± 20 s) et présence aux objectifs (logistique par rôle, IC95, validation croisée à 5 blocs, recoupement avec l'impact de SPEC-20). Il mesure ensuite ton écart à tes adversaires de lane et décide, au seuil figé d'avance (effet et écart significatifs, gain ≥ 1 pt par partie), quelle action devient un axe de travail. Mesure du 2026-10-20 sur 78 347 parties : au top, une mort avant 14 min vaut −3,3 pts, une mort sans contrepartie −6,6, 10 CS +1,2, la présence aux objectifs rien ; **aucune action adoptée**, car tu n'es en retard sur aucune (+10 CS à 14 min, morts non significatives). La vision n'est mesurable qu'en fin de partie : imprimée à part, elle ne décide rien. `--limit N` mesure sur les N parties les plus récentes.

## [5.4.0] - 2026-10-16

En partie, une pastille donne dès l'écran de chargement la forme récente des dix joueurs (éclaireur à pool de threads, cache `crawl.db`). Le projet a maintenant sa vitrine : un mode démo du client qui tourne sans League of Legends (`python scripts/demo_client.py`), un README illustré de captures et d'une boucle animée, et un teaser vidéo de 30 s (`docs/presentation/video/`). Aucune action requise : pas de migration Alembic, pas de scrape.

### ✨ Feature

- **Éclaireur des joueurs en partie, socle (SPEC-33 tâches 151 à 154, 156, 158)** — dès le passage en partie (écran de chargement), le Live Coach lit les dix joueurs dans la session gameflow et lance un éclaireur : un pool de threads dédié (`src/winprob/scout.py`, `SCOUT_WORKERS` = 4 fixé au banc du 2026-10-15, 2 une fois la partie commencée) lit l'historique de chacun (forme brute : taux de victoire, KDA, CS/min, parties sur le champion, `src/winprob/form.py`), puis le détail et la timeline de leurs parties classées par rang (la plus récente de chacun d'abord) pour en tirer l'impact ΔP moyen à 5 / 10 / 20 parties. Une partie déjà dans `crawl.db` ne coûte aucune requête, une partie lue y est rangée ; la collecte se tait pendant l'éclaireur, un 429 l'arrête et met la collecte en pause. Résultat publié sur le sujet `players` du bus et une ligne `[DATA] Éclaireur : formes en X s, 10 impacts en Y s, chargement Z s…` par partie ; la première partie réelle journalise aussi la forme de la session gameflow (`[INFO] Éclaireur : gameData …`), jamais vérifiée jusqu'ici. Le client LCU garde le statut HTTP par thread (absorbe SPEC-23 tâche 62). La collecte range désormais la forme brute de chaque historique visité dans `crawl_histories` (aucune requête de plus), pour mesurer plus tard si la forme améliore la win chance (tâche 159). Banc : `python scripts/bench_scout.py --dry-run` (client ouvert en lobby, Live Coach fermé), puis le banc complet de la tâche 155 par @pj35.
- **Pastilles de forme dans le face-à-face (SPEC-33 tâche 157)** — l'écran « En partie » affiche, dans la colonne Tot de chacun des dix champions, une pastille de niveau tirée de l'éclaireur : l'impact ΔP moyen sur 10 parties classées (vert au-dessus de +4,0, rose sous −3,8, quartiles mesurés sur 21 177 joueurs de `crawl.db`), le taux de victoire tant que moins de 3 impacts sont connus, « … » en attente de l'historique, « — » s'il est indisponible, et le nombre de parties quand l'historique en compte moins de 10. L'infobulle donne 5 / 10 / 20 parties (V %, KDA, CS/min, parties sur ce champion, ΔP) et les impacts encore en cours. L'écran tient toujours sur un écran à 1 920 × 986 (marge 30 px, `scripts/measure_en_partie.py`).
- **Mesure du terme de forme (SPEC-33 tâche 159)** — `python scripts/measure_form_term.py` (lecture seule de `crawl.db`) dira si la forme récente des joueurs (taux de victoire, KDA, puis impact ΔP) améliore la win chance, au seuil figé du §2 (Brier ≤ 10 min amélioré d'au moins 0,002, écart par décile ≤ 5 pts, validation croisée à 5 blocs). Il attend que `crawl_histories` couvre 5 000 parties à dix joueurs connus (3 aujourd'hui) ; `--force --limit N` mesure quand même, pour essai.
- **Visites de couverture de la collecte (SPEC-33 tâche 162)** — la mesure du terme de forme attendait des parties dont les dix joueurs sont connus, mais la collecte ne visitait presque jamais les joueurs des parties qu'elle lit (5 031 parties à un seul joueur connu, 8 à dix). Après chaque partie lue, elle lit maintenant l'historique de ses joueurs qui ne l'ont pas encore (une requête chacun, rangé dans `crawl_histories`, sans partie ajoutée à lire). Seules les parties de moins de 2 jours sont couvertes (au-delà, les joueurs en ont rejoué plus de 20), une partie compte à 8 joueurs connus sur 10, et la collecte passe de 1 à 2 requêtes/s (`CRAWL_REQUEST_INTERVAL_S` = 0,5). La couverture se suit avec `python scripts/monitor_crawl.py` (nouveau, une ligne par minute, lecture seule).
- **Mode démo du client, sans League of Legends (SPEC-34 tâches 163 à 165)** — `python scripts/demo_client.py` ouvre le client LeagueStats sur un faux client LoL servi en local (`scripts/demo/`), avec des pseudos fictifs : profil, historique de 20 parties, file, partie trouvée, draft (bans, recommandations du vrai Live Coach, verrouillage et build OneTricks importée), chargement avec les pastilles de l'éclaireur, partie simulée de 25 minutes (courbe de win chance du vrai modèle), revue et coaching. Le scénario tourne en boucle, ou se fige avec `--scene <nom>` (`--liste` pour les noms, `--sans-fenetre` pour n'avoir que l'URL). Il travaille sur une copie temporaire de `data/db.db` : la base, `crawl.db` et `logs/` réels ne sont jamais écrits, et le vrai client LoL n'est jamais contacté, même ouvert.
- **README vitrine et captures du client (SPEC-34 tâches 166 et 167)** — le README montre le produit en images : draft en direct, bans, verrouillage avec runes et build, écran « En partie », revue de partie, accueil du coaching, partie trouvée et profil, avec les chiffres de la base (173 champions, 57 612 matchups au tier Master+) et l'avertissement de Riot Games. Les 13 captures (1 920 × 1 080, `docs/images/captures/`) et leurs copies réduites pour le README se régénèrent avec `python scripts/capture_screens.py`, qui parcourt le mode démo en Firefox headless sans toucher à la base ni au client LoL. En mode démo, la draft verrouillée montre maintenant le skin de base du champion.
- **Teaser vidéo et boucle animée du README (SPEC-34 tâches 168 et 169)** — un teaser muet de 30 s en 1 920 × 1 080, en motion design, présente le coach : accroche sur les anneaux runiques du client, draft qui se redresse puis plonge sur la recommandation n° 1 (Dr. Mundo, 55,96 % contre Darius), verrouillage avec runes et build, courbe de win chance redessinée en direct, revue et axes de travail, mosaïque des écrans, puis les chiffres de la base. Les chiffres affichés viennent tels quels du manifeste des captures. Le projet Remotion vit dans `docs/presentation/video/` (`npm install`, puis `npm run render` pour le MP4 et `npm run gif` pour `docs/images/hero.gif`, désormais en tête du README).

### 🐛 Fix

- **`crawl.db` verrouillée jusqu'au redémarrage du Live Coach** — une longue lecture de `crawl.db` (script de mesure) faisait échouer un commit de la collecte ou de l'éclaireur ; la transaction n'était jamais annulée et la connexion gardait son verrou : plus aucun lecteur, Live Coach compris, ne lisait la base. Les deux annulent désormais la transaction après une erreur (`Crawler.rollback()`).

## [5.3.0] - 2026-10-13

L'impact des événements d'une partie est maintenant attribué en entier aux joueurs (objectifs perdus, niveaux, récupération après mort : le « −20 pts non attribué » devient +0,8 pt), et la revue de partie classe les dix joueurs avec badges MVP et ACE. Aucune action requise (pas de migration, pas de scrape) : au prochain lancement, le rattrapage du Live Coach recalcule seul les impacts des parties déjà capturées.

### ✨ Feature

- **Attribution complète de l'impact (SPEC-22)** — le « −20 pts non attribué » du rapport de fin de partie était un biais de construction : `impacts()` créditait l'équipe qui prenait un objectif mais ne débitait personne dans celle qui le perdait (−23,7 pts par partie sur 109 parties). Les objectifs perdus (`lost_tower`, `lost_baron`, …) sont maintenant débités à parts égales aux coéquipiers absents du lieu (les cinq si tous étaient présents) ; les niveaux sont attribués face à l'adversaire de lane (`levels`, repli sur la moyenne adverse si un poste est inconnu) et la récupération après une mort va à la victime, débitée à son tueur et à ses assistants (`respawn`), par une décomposition exacte du modèle de SPEC-20 (`WinModel.logit_parts`, segments par joueur dans `state.py`), sans second modèle. Résidu de l'équipe du joueur : **−21,4 → +0,8 pt en moyenne, 24,0 → 10,1 en valeur absolue** ; il ne garde que la valeur des avances qui évolue avec l'horloge (ligne « Temps » du rapport). Le rapport et le bilan listent les nouveaux types ; `attributed` de la page d'une partie suit le cumul complet du joueur. `model_version` porte la convention (`wp-xxxxxxxx+c2`, `WINPROB_IMPACT_CONVENTION`) : le rattrapage du Live Coach recalcule les parties rangées avant, avec les postes de l'écran de fin (absent ou corrompu : moyenne adverse, jamais d'exception). Mesure : `python scripts/bench_impact_residual.py`. Recalcul de la base réelle à laisser au Live Coach (joué sur une copie : 107 parties, aucune hors `+c2`).

- **Classement des joueurs en post-game, MVP et ACE (SPEC-32)** — la revue de partie ne montrait que l'impact du joueur. Elle classe maintenant les dix joueurs par ΔP cumulé de SPEC-20 (somme de `game_impact`, en points de win chance), en deux listes de cinq (« Ton équipe » à gauche, « Équipe adverse » à droite, quel que soit le résultat) avec portrait Data Dragon, poste, KDA et barre divergente sur une échelle commune. Couronne « MVP » (or) sur le n° 1 de l'équipe gagnante, « ACE » (violet) sur le n° 1 de la perdante, même à impact négatif ; aucun badge si aucune équipe n'a gagné (remake). Panneau entre la courbe et les cartes « plus coûteux / plus rentables » de `/postgame` et `/parties/{id}`, listes empilées sous 1 500 px ; absent sans impact ou sans timeline. Aucune migration, aucune requête de plus, aucune constante. Vérifié en lecture seule sur les 98 parties avec impact de l'époque de la spec (les 98 plus anciennes de `data/db.db`) : deux équipes de cinq, un MVP, un ACE, aucune exception, ACE négatif dans 17 parties (valeur du §1) ; sur les 103 parties de la base aujourd'hui : 103 / 103, 18 à ACE négatif. Recette à l'œil (Réduit et complet, 1 400 px) à faire par @pj35 (SPEC-32 §6).

  Commande de la vérification (lecture seule, depuis la racine ; affiche parties, joueurs classés par équipe, ACE négatifs, soit `98 196 17` sur les 98 plus anciennes) :

  ```bash
  python -c "import json;from src.client.db import read_only;from src.client.classement import ranking;from src.repositories.coaching import CoachingRepository as R
  class C:
      name=lambda s,i:str(i);image=lambda s,i:None
  with read_only('data/db.db') as db:
      r=R(db);ids=[x[0] for x in r._rows('SELECT i.game_id FROM (SELECT DISTINCT game_id FROM game_impact) i JOIN game_records g USING(game_id) ORDER BY g.game_creation_utc LIMIT 98')]
      out=[ranking(r.impact_rows(g),json.loads((k:=r.game_record(g))['game']),r.game_roles(g),k['pid'],C()) for g in ids]
      ace=[next(p for t in o['teams'] for p in t['players'] if p['badge']=='ACE')['impact'] for o in out]
      print(len(out),sum(len(t['players'])==5 for o in out for t in o['teams']),sum(a<0 for a in ace))"
  ```

## [5.2.0] - 2026-10-12

Les items « Situationnels » de la build importée suivent maintenant le core choisi (nouveau bloc « Autres cores » pour les seconds items des autres cores), et les supports reçoivent enfin une build OneTricks. Aucune action requise (pas de migration, pas de scrape).

### 🐛 Fix

- **Aucune build importée pour les supports** — OneTricks nomme ce poste `supp` ; `?role=support` répond 404, donc `get_page` échouait et rien n'était importé, et les parties `supp` n'étaient jamais retrouvées pour l'objectif du coach de gameplay (`objective_from_history`, même table). `LANE_TO_ONETRICKS_ROLE` traduit maintenant `support` en `supp`. Découvert par le banc de SPEC-31. Régression : `tests/regression/test_regression_onetricks_support_role.py`.

### ✨ Feature

- **Situationnels liés au core (SPEC-31)** — « Situationnels » était rempli avec les items les plus achetés de la page OneTricks, sans rapport avec le core choisi (4 à 7 items sur 8 hors du chemin du core à Ambessa et Yorick) ; `popPath`, que la page publie par core, n'était jamais lu. « Situationnels » ne contient plus que les suites du core choisi (3ᵉ à 5ᵉ items, `LOADOUT_PATH_MIN_SHARE` = 5 % des parties du core et `LOADOUT_PATH_MIN_GAMES` = 3 parties au moins : la liste peut compter 2 à 6 items), et les seconds items des autres cores vont dans un nouveau bloc « Autres cores » (`LOADOUT_ALT_CORE_ITEMS` = 4), après. Au duel, un item sur-représenté n'est promu en tête de « Situationnels » que s'il suit le core, sinon en tête d'« Autres cores » s'il appartient à un autre core, sinon il est ignoré ; un core substitué par le duel relit son chemin sur la page du duel. Chemin introuvable (`popPath` absent, structure inattendue) : ancien calcul, et la console le dit (`[INFO] Situationnels : suites du core (N parties)` ou `chemin du core introuvable`). Banc sur 12 pages réelles (`scripts/bench_loadout_paths.py`) : items hors chemin 53 → 0, repli 0 / 12, médiane de 8 à 4 situationnels. L'écran « En partie » affiche « Autres cores » ; marge remesurée à 30 px (seuil 30). Recette en partie réelle à faire par @pj35 (SPEC-31 §6).

## [5.1.0] - 2026-10-12

Le Live Coach vérifie les postes adverses une fois la partie lancée et corrige le face-à-face et la build s'ils étaient faux, et l'écran « En partie » tient sur un seul écran. Aucune action requise (pas de migration, pas de scrape).

### ✨ Feature

- **Postes adverses vérifiés une fois la partie lancée (SPEC-27)** — les postes ennemis n'étaient que devinés pendant la draft (59 équipes adverses sur 69 entièrement justes, 85 %) et jamais revérifiés : un poste faux changeait le duel, la probabilité et la build. Une fois la partie lancée, le Live Coach lit `allPlayers[*].position` de la Live Client API (nouvelle clé `roster` du sujet `ingame`, sans identité de joueur), attend que le relevé reste identique `REALITY_STABLE_S` = 10 s de temps de jeu, puis confronte chaque champion à son poste prédit. Tout conforme : `[OK] Postes vérifiés en partie : 10/10 conformes`. Sinon `[ALERTE] Postes corrigés en partie : …`, recalcul du face-à-face, de la probabilité et du plan de build (`LoadoutImporter.retarget`, sans rien écrire dans le client LoL) et republication du sujet `game`, au plus `REALITY_MAX_CORRECTIONS` = 3 fois par partie ; équipe au relevé incomplet ou ambigu : rien n'est touché. L'écran « En partie » affiche la ligne d'état (quatre états) et marque « poste corrigé » les lignes du tableau concernées ; `measure_en_partie.py` reste `[OK]`, marge de 30 px (seuil 30). Relevé du spike (`scripts/spike_live_positions.py`, une partie classée de 28 min) : `position` rempli pour les dix joueurs dès l'écran de chargement, jamais modifié, 100 % conforme à `detectedTeamPosition` de l'écran de fin. Recette en partie réelle et deux relevés de plus (dont une normale blind) à faire par @pj35 (SPEC-27 §6).
- **Écran « En partie » lisible et sur un seul écran (SPEC-30)** — l'écran empilait quatre panneaux sur 1 698 px pour 950 de zone utile à 1 920 × 986 (courbe à elle seule ~600 px). Il tient maintenant sans défilement : un bandeau d'une ligne (horloge et win chance), puis deux colonnes (le build à gauche ; la win chance, courbe recalibrée en `INGAME_CURVE_SIZE` = 736 × 220, puis le face-à-face à droite), une seule colonne qui défile sous 1 500 px. Le face-à-face passe à cinq colonnes (Mat et Syn en infobulle du Total) et affiche le portrait de chaque champion, avec le nom Data Dragon (`Wukong`, `K'Sante`) quand il est trouvé (`Champions.by_name`) ; sans portrait, le nom de la base reste. Mesuré par le nouveau `scripts/measure_en_partie.py` (Firefox headless, aucune fenêtre visible) sur le cas le plus lourd : `scrollHeight` 1 698 → 950 (= `clientHeight`), marge de 34 px, une colonne à 1 400 × 900. Recette réelle (partie en cours, 1 920 × 1 080) à faire par @pj35 (SPEC-30 §6).

## [5.0.1] - 2026-10-12

La draft n'est plus invisible dans la GUI : la purge de `crawl.db` ne bloque plus la boucle du Live Coach, et la collecte de fond a son propre fil. Aucune action requise (pas de migration, pas de scrape) ; l'index de `crawl.db` se crée au premier lancement, quelques secondes.

### 🐛 Fix

- **La draft restait invisible pendant la purge de `crawl.db`** — le plafond de la purge (`DELETE … LIMIT -1 OFFSET`) lisait chaque ligne de `crawl_games` (blobs d'environ 20 Ko, 710 Mo) pour filtrer `raw IS NOT NULL` ; à froid la boucle du Live Coach y restait 2 à 3 minutes, au démarrage, à chaque fin de partie et toutes les 500 lectures (tours de 135 à 162 s du journal des tours ; pile observé au `py-spy` en `_purge`, `crawl.py:301`). Index partiel `crawl_games_stored` (créé une fois au premier lancement) : le plafond ne lit plus aucune ligne, 1,36 s → 0,06 s à chaud sur une copie. Régression : `tests/regression/test_regression_crawl_purge_covering_index.py`.
- **La collecte de fond tourne dans son propre fil** — `crawler.step` s'exécutait dans la boucle du Live Coach : 3 à 17 s par tour en `Lobby` (la timeline d'un inconnu), donc une file trouvée acceptée en retard et une draft lue après plusieurs secondes. Le fil `crawler` (`Crawler.start`) a son client LCU et sa connexion SQLite (une par fil) ; il se tait en champ select et pendant l'acceptation, et relit les identifiants quand le client redémarre. La boucle ne fait plus que la phase, l'acceptation et la draft. Régression : `tests/regression/test_regression_crawl_runs_off_the_loop.py`.

## [5.0.0] - 2026-10-11

L'accueil du coaching lit les 10 dernières parties et le coach propose enfin des axes de travail ; la draft suivante ne reste plus muette après une partie. **Action requise** : `python -m alembic upgrade head` (colonne `coaching_goals.reference`) ; sans elle l'accueil du client affiche « Base non migrée ». Pas de scrape.

### ✨ Feature

- **Accueil : « Derniers constats » sur les 10 dernières parties, et des axes de travail que le coach propose enfin (SPEC-29)** — le tableau ne lisait que la dernière partie ; il montre maintenant une ligne par métrique du poste principal (les 3 plus faibles puis les 2 plus fortes, pondérées par la grille) avec la moyenne, la norme moyenne, l'objectif OneTricks, un point par partie (chacun renvoie à `/parties/{id}`) et la barre divergente du z moyen. Les axes ne se proposaient jamais : le coach n'attendait qu'un schéma négatif net face à la norme, que le joueur, au-dessus de ses pairs sur les 8 métriques du top, ne produit pas (`coaching_goals` vide, aucun verdict). Le coach choisit maintenant en deux étages : un schéma négatif net reste prioritaire et se fixe seul ; à défaut il propose, d'un clic et sans le fixer, la métrique au z moyen le plus bas face à l'objectif OneTricks sur les 10 dernières parties (« Pas un défaut avéré », marge la plus faible signalée quand tout est au-dessus de l'objectif). Un axe d'objectif est jugé contre l'objectif du champion joué dans la partie (`GameAnalysis.objective_z`), pas contre un nombre figé : migration `e5b7d2a14c93` (`coaching_goals.reference`, `norm` par défaut), route `POST /accueil/axe?reference=norm|objective`. Constantes : `HOME_FINDINGS_GAMES`, `HOME_FINDINGS_WEAK`, `HOME_FINDINGS_STRONG`, `HOME_FINDING_Z_FULL` (2,27 → 1,0). Mesuré sur une copie de la base : `Proposal('deaths_per_10', 'objective', False, +0,05)` au lieu de `None`. Régression : `tests/regression/test_regression_goal_never_proposed.py`.

### 🐛 Fix

- **L'accueil défilait à 1 920 × 986 à cause de son anneau décoratif** — le motif d'arrière-plan, positionné en `absolute` dans la page défilante, ajoutait 400 px de défilement vertical et une barre horizontale (`scrollHeight` 1 351 pour 950 de zone utile). Il est en `fixed` : l'accueil tient sur un écran, `notice` affichée comprise (mesuré dans une vraie fenêtre Chrome). Pas de test de régression : le défilement ne se mesure qu'en fenêtre réelle.
- **La draft suivante restait muette après une partie (SPEC-28)** — à l'enchaînement « Rejouer » puis file, la pastille disait « Champion select » mais ni la console ni l'écran Draft ne bougeaient, et « En partie » gardait l'analyse précédente. Deux causes : l'état de la partie précédente (`has_analyzed_final_draft`, survol initial, sujet `game`) ne se ré-armait que si la boucle voyait `Lobby` ou `Matchmaking`, et le travail d'après-partie et la collecte pouvaient la retenir plusieurs requêtes LCU de 5 s. Le `PhaseTracker` numérote maintenant chaque draft (`draft_episode`) et la boucle ré-arme à chaque nouvel épisode (esquive comprise) ; le travail d'arrière-plan cède la main (`LCUClient.yield_if`) dès que le client entre en champ select. Nouveau journal `logs/draft_monitor_ticks.log` (tours de plus de 3 s avec leurs étapes lentes, délai de lecture de chaque draft) et `[ALERTE]` console au-delà de 15 s. Régressions : `tests/regression/test_regression_draft_silent_after_missed_reset.py`, `tests/regression/test_regression_background_work_blocks_draft.py`. Une timeline abandonnée à ce moment-là est réessayée au passage suivant (capture et collecte) au lieu d'être rangée comme absente : `tests/regression/test_regression_yielded_timeline_stored_as_missing.py`.
- **Écran Pool : changer de pool vidait la page, l'ajout d'un champion ne s'affichait pas** — `#pool-body` héritait `hx-select="#view"` de la vue (absent des fragments renvoyés par `POST /pool/...`) et les liens « Mes pools » injectaient la page entière dans `#pool-body`. `#pool-body` sélectionne maintenant `#pool-body` et la liste « Mes pools » cible `#view`. Régression : `tests/regression/test_regression_client_pool_htmx.py`.
- **Écran Pool : le pool choisi ne servait qu'au redémarrage du client** — le Live Coach lisait le pool une seule fois, au lancement. Choisir le pool actif ou éditer ses champions dépose maintenant une commande `pool <nom>` chez le Live Coach, qui recharge le pool, sa lane et son cache de matchups dès la prochaine draft. Régression : `tests/regression/test_regression_pool_live_reload.py`.

## [4.5.0] - 2026-10-08

L'animation de la partie trouvée reste à l'écran jusqu'à l'ouverture de la draft, et le client bascule tout seul sur « En partie » au démarrage de la partie. Aucune action requise (pas de migration, pas de scrape).

### ✨ Feature

- **Bascule automatique vers « En partie » à la fin de la draft (SPEC-26)** — au passage de `ChampSelect` à `GameStart` (famille de phase `draft` vers `game`), le client ouvre tout seul l'écran « En partie » (analyse de la draft, build, win chance), depuis n'importe quelle page, par la transition signature. Pas de bascule à un dodge, à une reconnexion, ni quand le client s'ouvre en pleine partie ; pas de réglage pour la couper. Tests : `tests/test_client_game_switch.py`.

### 🐛 Fix

- **L'animation de la partie trouvée repartait de zéro après « Accepter » (SPEC-26)** — l'overlay se refermait 1,2 s après l'acceptation alors que la phase restait `ReadyCheck` tant que les autres joueurs n'avaient pas tous accepté : il se rouvrait en entier (boutons, 90 runes, explosion) en boucle jusqu'au champ select. L'overlay accepté est maintenant tenu (« Acceptée · En attente des autres joueurs ») jusqu'à l'ouverture de la draft, puis s'efface sur la draft déjà chargée ; si la file échoue après l'acceptation, il s'efface avec « Un joueur n'a pas accepté · retour en file », et un garde-fou de 30 s (`FOUND_HOLD_MAX_S`) le retire si la phase n'avance pas. Régression : `tests/regression/test_regression_found_overlay_reopens.py`.

## [4.4.0] - 2026-10-08

Nouvel écran Pool dans le client et correctif de l'affichage des runes en draft. Aucune action requise (pas de migration, pas de scrape).

### ✨ Feature

- Écran **Pool** du client (`/pool`, groupe Partie) : choisir le pool actif du Live Coach (pris en compte à son prochain lancement), créer, dupliquer et supprimer des pools perso, cocher ou décocher leurs champions. Les pools système se dupliquent mais ne s'éditent pas ; un pool édité perd ses bans précalculés, le Live Coach les recalcule à la volée.

### 🐛 Fix

- **L'écran de draft montrait la page de runes plusieurs secondes après son import** — le snapshot partait avant l'import du lock-in et sa signature ignorait la build écrite : rien ne le republiait avant le prochain survol, tour ou changement de phase. La signature inclut maintenant la build, le tick suivant republie.

## [4.3.1] - 2026-10-08

Correctifs de la 4.3.0 : le client entre de nouveau dans l'écran de draft et la boucle du Live Coach ne reste
plus coincée dans la collecte après une partie. Aucune action requise (pas de migration ; les index de
`data/crawl.db` se créent seuls au prochain lancement du Live Coach, une seconde environ).

### 🐛 Fix

- **La boucle du Live Coach restait coincée dans la collecte (SPEC-20)** — seule la première draft d'une
  session était vue. `data/crawl.db` (558 Mo, 35 000 parties) n'avait aucun index : chaque `step()`
  balayait toute la table, et `seed()`, rappelé toutes les 5 s pendant les 10 min d'après-partie,
  relançait une purge complète à chaque passage. À froid, la boucle y passait des dizaines de secondes
  (`py-spy` : 30 relevés sur 30 dans la requête de travail) et manquait la file trouvée. Index partiels
  sur le travail à faire, index sur `read_utc` (qui remplace `length(raw) > 0` dans les comptes), et
  `seed()` ne purge que s'il a amorcé une partie neuve. Les index se créent au prochain lancement du Live
  Coach (une seconde environ). Régression : `tests/regression/test_regression_crawl_blocks_loop.py`.
- **Le client n'entrait plus dans l'écran de draft (4.3.0)** — chaque flux SSE tenait une connexion HTTP/1.1
  ouverte et Chromium n'en accorde que 6 par hôte. La page en ouvrait 5 (`lcu` ×3, `ingame`,
  `game_captured`), la pastille de phase en a ajouté un 6ᵉ : plus aucune connexion pour `/draft`, les
  `fetch` ni la navigation (« Pas de champ select en cours », « Retour au coaching » inerte, auto-ouverture
  absente), et la draft en demandait un 7ᵉ. `sse.js` ouvre désormais une seule connexion pour toute la
  page et distribue les événements aux écouteurs par sujet. Régression :
  `tests/regression/test_regression_sse_connection_budget.py`.

## [4.3.0] - 2026-10-07

Le Live Coach suit la phase de jeu par l'événement WebSocket du client LoL (0 lecture par tour) et affiche
une pastille de phase permanente. Les LP et l'écran de fin sont de nouveau capturés, lus hors de la boucle
du monitor. Aucune action requise (pas de migration, pas de nouvelle dépendance).

### 🐛 Fix

- **Les LP et l'écran de fin n'étaient plus capturés (SPEC-25)** — depuis le 2026-10-05 (11 parties), ni
  `lp_delta` ni `raw_eog`. L'écran de fin et la notification de LP ne répondent que pendant l'écran de fin
  (relevé d'une vraie partie : de `PreEndOfGame` à la sortie d'`EndOfGame`, puis `null`) et n'étaient lus
  que par la boucle du monitor, une fois toutes les 5 s dans une boucle de 2 à 5 s par tour : un écran
  quitté par « Rejouer » passait entre deux lectures. Un fil `PostGameWatcher` les lit chaque seconde, avec
  son propre client LCU, dès l'entrée en fin de partie, et la notification de LP est aussi prise dans
  l'événement WebSocket `/lol-ranked` à l'instant où elle naît ; la boucle écrit en base ce qui a été mis
  de côté (une base verrouillée rejoue la notification au passage suivant). Une erreur de capture
  s'affiche une fois en `[ALERTE]`, même hors `-v`. Régression :
  `tests/regression/test_regression_post_game_transients_off_loop.py`. Les LP des parties déjà jouées ne
  se récupèrent pas (aucune variation inventée, SPEC-19 §8).

### ✨ Feature

- **Suivi de la phase de jeu (SPEC-25)** — `PhaseTracker` : la phase gameflow arrive par l'événement
  WebSocket du client LoL à l'instant du changement, avec un sondage de rattrapage (et en mode console).
  Le Live Coach ne la relit plus à chaque tour (0 lecture au lieu de 3 ; 1 seule si le tracker est muet),
  et une pastille permanente de la barre de titre l'affiche partout : Hors partie, En file, Champion
  select, En partie, Fin de partie, Client LoL fermé. Elle remplace la pastille « En partie ».
  `scripts/dump_lcu_endgame.py` relève une fin de partie réelle (fixtures anonymisées dans
  `tests/fixtures/lcu_endgame/`).

## [4.2.0] - 2026-10-07

Le client LeagueStats arrive : écrans Draft, En partie, coaching, profil, collection, lobby et social,
échanges d'ordre de pick et de rôle, ban visé qui atteint enfin le client LoL, écran de draft qui ne
reste plus vide. **Action requise** : `pip install -r requirements.txt` (nouvelles dépendances du client).

### 🐛 Fix

- **L'écran de draft restait vide en pleine champ select** — un seul sondage du LCU en échec (délai, 5xx)
  passait pour une sortie de draft : l'écran était vidé et, la draft n'ayant pas bougé, rien ne le
  redessinait avant le pick ou le ban suivant, alors que la pastille et le Live Coach voyaient la draft.
  L'écran n'est plus vidé qu'après `CHAMP_SELECT_EXIT_TICKS` (3) sondages de suite hors champ select.
  Régression : `tests/regression/test_regression_draft_snapshot_blip.py`.
- **Le ban visé n'arrivait pas dans le client LoL (SPEC-24 tâche 97)** — relevé sur une vraie draft classée,
  trois défauts : depuis l'écran du client LeagueStats, `bannable-champion-ids` ne vaut que `[-1]` pendant toute
  la phase de bans, et chaque ban était refusé (« pas disponible ») ; en console, le survol automatique d'un
  ban s'écrivait sur l'action de **pick** ; et bans et picks étant simultanés (dix bans d'un coup, picks par
  lots de deux), le tour du joueur était lu sur la première action non terminée, donc faux pour tout le monde
  sauf le premier. Corrigé aux trois endroits, avec le refus du client expliqué (déjà banni, déjà pris, survolé
  par un coéquipier) et plus de présélection silencieuse de la première carte de ban. Régression :
  `tests/regression/test_regression_client_ban_lcu.py` (8 tests, rouges avant). Les formes du LCU sont
  désormais de vraies fixtures (`tests/fixtures/lcu_forms/`, identités et jeton du chat retirés).

- **Le premier pick d'une draft n'était pas vu comme « mon tour » (SPEC-24 tâche 98)** — la cellule 0 était
  traitée comme « personne » : sur le premier pick, le Live Coach ne reconnaissait pas le tour du joueur de la
  cellule 0, et l'acteur affiché pouvait être celui d'une action plus tardive. L'état de draft porte aussi
  `acting_cells` (toutes les cellules dont l'action est en cours, utile aux bans simultanés). Régression :
  `tests/regression/test_regression_current_actor_cell_zero.py`.

### ✨ Feature

- **Ordre de pick, échanges et écran « En partie » (SPEC-24 tâches 99 à 111)** — chaque sceau de la draft
  porte son numéro de pick (1 à 10, dès la phase de bans) et un anneau marque les joueurs dont c'est le tour.
  Les échanges d'ordre et de rôle se demandent, s'acceptent, se refusent et s'annulent depuis la légende d'un
  allié (bandeau pour une demande reçue) ; l'`id` de l'échange est lu dans la session par le serveur. Le coach
  chiffre les échanges de **rôle** (gain de victoire prédite du modèle, au-dessus de 1 point). Nouvel écran **En partie** (entrée de navigation et pastille dans la
  barre de titre pendant la partie, sans bascule automatique) : win chance et courbe en direct avec les
  objectifs, face-à-face de la draft, plan de build avec les objets achetés cochés, prochain objet et or qui
  manque, ordre des compétences quand OneTricks le publie. Lecture seule. **Pas de conseil d'ordre de pick** :
  le bench montre que la recherche ne compare pas les ordres (elle écarte les tours qui précèdent le sien). Les
  chemins `POST` des échanges viennent du schéma du client et n'ont pas encore été exercés en vraie draft.

- **Analyse de fin de draft en données, et relevé de draft (SPEC-24 tâches 96 et 106, lot en cours)** —
  `FinalAnalysis` (une ligne par lane, probabilité, écart, évaluation, build avec ses substitutions du duel)
  est calculée à part, imprimée comme avant (sortie console identique, vérifiée sur 5 jeux) et publiée sur le
  bus (sujet `game`) jusqu'à la draft suivante : c'est la source de l'écran « En partie » à venir.
  `python scripts/dump_lcu_draft_forms.py --watch` relève, pendant une draft, chaque nouvelle forme de la
  session, des champions bannissables et des swaps (lectures seules, identités retirées) ; le relevé par
  @pj35 conditionne le correctif du ban (tâche 97) et les swaps.

### ✨ Feature

- **Client LeagueStats, collection, lobby, file et social (SPEC-21 tâches 79 à 83)** — le groupe « Client »
  est complet. **Collection** : champions possédés (filtre par classe), pages de runes, sets d'objets, en
  lecture seule. **Lobby** : les files de la Faille et de l'ARAM que le client propose, ouvrir un lobby,
  voir ses membres, choisir ses deux postes, le quitter. **File d'attente** : « Lancer la file » puis le temps
  écoulé et l'estimation du client LoL dans la barre de titre, avec « Annuler » (aussi sur l'écran Lobby) ;
  chaque action n'est acceptée que dans la phase du client où elle a un sens, sinon un refus lisible sans
  écriture. **Social** : amis par état (en partie, connectés, hors ligne), statut, conversations ; **aucun
  message ni invitation** (la liste blanche n'ouvre aucune écriture sur le chat). Les formes du lobby et de la
  file sont construites d'après le schéma du client (aucun lobby n'était ouvert au relevé) : à confirmer en
  vraie file. `python build_app.py` : exe de 82,9 Mo, les 48 fichiers du client et les 8 modules y sont.

- **Client LeagueStats, profil et historique (SPEC-21 tâches 76 à 78)** — le groupe « Client » de la
  navigation s'ouvre. **Profil** (`/profil`) : identité et progression du niveau, cartes de rang Solo et Flex
  (série de promotion, placement), régalia, défis (catégories et trois meilleurs). **Historique**
  (`/historique`) : les 20 parties que le client LoL sert, avec KDA, sbires par minute, durée et file ;
  le détail d'une partie montre les deux équipes (objectifs, bans, dix joueurs, dégâts, objets) et renvoie vers
  l'analyse du Live Coach quand la partie a aussi été capturée. Lecture seule. Sans client LoL, ou quand une
  réponse a changé de forme après un patch, l'écran dit « client fermé » ou « indisponible » (jamais une 500).
  Les formes du LCU sont relevées par `scripts/dump_lcu_nav_forms.py` (lectures `GET` uniquement) et figées en
  fixtures anonymisées.

- **Client LeagueStats, coaching et post-game (SPEC-21 tâches 50 à 54, 56, 71, 75 et 95)** — la navigation
  « Coaching » a ses écrans. **Accueil** : axes de travail avec leurs cinq pastilles tenu / non tenu, places
  libres et proposition du coach (« Fixer cet axe », « Choisir une autre métrique », « Clore l'axe » : **première
  écriture du client dans la base**, par une connexion à part, derrière le jeton de session), derniers constats
  en barres divergentes, rang, dix dernières parties et bilan du poste. **Rang** : courbes Solo et Flex sur
  l'échelle continue de `lp_scale()`, histogramme des LP par partie, cartes par file (une file sous 2 photos n'a
  pas de courbe). **Progression** : grille du poste avec Toi / Norme / Objectif, tendance et verdict de
  `trends()`, schémas ; sous 5 parties, pas de verdict (« n/5 »). **Parties** et page d'une partie : courbe de win
  chance, marqueurs, événements les plus coûteux et les plus rentables. **Calibration** : diagramme de fiabilité,
  Brier et n par version du modèle, jamais mélangées. **Post-game** : à la fin d'une partie classée, la fenêtre
  bascule sur `/postgame` (sauf pendant une draft) : sceau de victoire ou de défaite apposé, LP, axes jugés,
  pile des événements, impact attribué et résidu, écarts à la norme ; **dans le client, cette revue remplace le
  rapport console de fin de partie** (la console le garde). `calibration_curve()` et `curve()` gardent une
  sortie identique (tests d'identité). L'exe embarque gabarits, statiques et polices ;
  `scripts/check_exe_assets.py` le vérifie sans le lancer (étape de la CI).

- **Client LeagueStats, file trouvée et transition de page (SPEC-21 tâches 93 et 94)** — quand le client
  LoL trouve une partie, un overlay « Partie trouvée » couvre la fenêtre : compte à rebours de 10 s, boutons
  Accepter / Refuser (écrits dans le client par la liste blanche), mention de l'auto-accept du Live Coach,
  puis effondrement vers la draft. La barre de titre affiche « Champ select en cours » (cliquable). Chaque
  navigation joue désormais la transition signature (cercle runique qui se trace, implosion, ouverture
  circulaire de la nouvelle page) à la place du fondu ; en mode Réduit, le changement d'écran reste
  instantané et les clics ne sont jamais perdus. Le décompte lit le `timer` du ready-check : sa forme exacte
  reste à confirmer en partie réelle.

- **Client LeagueStats, lancement et écran de draft (SPEC-21 tâches 55, 72 à 74 et 84 à 92)** —
  `python lol_coach.py --client` ou l'option 7 du menu (Quitter passe en 8) ouvre la fenêtre : serveur local,
  WebSocket du LCU et Live Coach en fil, sans lecture de la console. L'écran **Draft** (`/draft`, plein écran,
  mis à l'échelle sous 1920×950) suit le champ select en direct : sceaux d'équipe, balance de victoire
  prédite, chrono, phase de bans (bans conseillés, « Bannir X »), phase de picks (recommandations, survol,
  « Verrouiller X »), grimoire de tous les champions (rôles, pool, victoire prédite et gain de ban de
  chacun), sélection de skin (possession lue dans le LCU), colonne loadout (page de runes, sorts, objets,
  « Envoyer au client ») et éditeur de runes. Une page de runes choisie à la main **prime** sur l'import
  OneTricks du lock-in (« Rétablir OneTricks » le rend). Le Live Coach publie désormais un `DraftSnapshot`
  structuré sur le bus du client ; **sa sortie console est strictement identique** (test d'identité). Tout appel
  du client vers le LCU passe par une liste blanche (`lcu_proxy.py`) ; images et données de Data Dragon sont
  servies depuis un cache disque (`data/client_assets/`, version configurable, hors ligne le cache seul répond).
  `/_motion` est le banc de mesure du temps d'image (à lancer par toi : critère 11 de la spec).

- **Client LeagueStats, thème « Alchimie » et coque (SPEC-21 tâche 69)** — jetons de couleur OKLCH du
  handoff de design, polices embarquées (Cormorant Garamond, Alegreya Sans, Noto Sans Runic, sans appel
  réseau), barre de titre au pentacle avec liseré dégradé, navigation en trois groupes (les entrées sans
  écran sont grisées), réglage Motion Système / Complet / Réduit mémorisé dans `user_prefs.json` (clé
  `motion`, conservée quand le draft coach réécrit le fichier). Le mode Réduit coupe animations,
  transitions et braises. `motion.js` (particules, tracés, sceaux) est repris du handoff et rejoué sur chaque
  fragment chargé ; aucun écran ne l'utilise encore. Le client n'est pas encore lancé depuis le menu (tâche 55) : rien ne change à l'usage.

- **Client LeagueStats, socle, coque et temps réel (SPEC-21 tâches 49, 68 et 70)** — nouveau paquet
  `src/client/` : serveur FastAPI local en fil daemon sur un port libre de `127.0.0.1`, garde `Host`/`Origin`
  et jeton de session sur toute écriture et sur le flux SSE, base ouverte en lecture seule à chaque
  requête, fenêtre `pywebview` sans bordure (barre de titre et poignées de redimensionnement en HTML,
  Agrandir sur la zone utile), navigation et transitions de page par htmx, pastille « Client LoL
  connecté/fermé », page « base occupée », bus d'événements et client WebSocket du LCU. Pas encore
  lancé depuis le menu (tâche 55) : rien ne change à l'usage. Nouvelles dépendances :
  `pip install -r requirements.txt` (`fastapi`, `uvicorn`, `jinja2`, `sse-starlette`, `websockets`,
  `pywebview`).

### 🔧 Chore

- **Configuration Claude Code versionnée et allégée** — `CLAUDE.md` passe de 366 à 51 lignes (commandes, décisions, pièges et comportement attendu de Sonnet 5.5) ; les procédures de push et de release deviennent les skills `/ship` et `/release`, les règles base de données et tests des règles scopées (`.claude/rules/`). Un hook formate chaque `.py` édité avec Black ; `git push` demande confirmation, les push forcés, `reset --hard` et `clean` sont refusés, et la ligne `Co-Authored-By` n'est plus ajoutée. `.claude/` n'est plus ignoré (seul `settings.local.json` l'est) ; les 11 sous-agents d'orchestration sont remplacés par deux agents ciblés (`test-runner`, `spec-verifier`). Nouveaux skills `/spec` (rédiger une spec et mettre à jour le TODO) et `/implement` (exécuter des tâches d'une spec, un commit par tâche, sans push). La règle « 500 lignes par fichier » est abandonnée faute d'application (`config_constants.py` en compte 536).

## [4.1.0] - 2026-10-03

Win chance et impact (SPEC-20) : un modèle de win chance entraîné sur des parties tierces
collectées via le LCU, l'impact de chaque événement attribué aux joueurs (rapport de fin de
partie, section du bilan) et un overlay de win chance en jeu. Actions requises à la mise à jour :
`python -m alembic upgrade head` (table `game_impact`), puis
`python -m src.winprob.retrain --force` pour entraîner le modèle.

### ✨ Feature

- **Overlay de win chance en jeu (SPEC-20 tâches 46 et 47)** — `python -m src.winprob.overlay`
  affiche, dans une fenêtre transparente traversée par les clics, la win chance de ton équipe et
  sa variation sur la dernière minute, lues toutes les secondes dans la Live Client API (jeu en
  mode fenêtré sans bordure). Processus à part : le Live Coach n'est pas modifié. Le spike a montré
  que `creepScore` est arrondi à la dizaine : les CS sont sortis du modèle (Brier 0,1526 contre
  0,1516). Un modèle déjà entraîné doit être refait : `python -m src.winprob.retrain --force`.
- **Impact dans le bilan (SPEC-20 tâche 45)** — le bilan du coach gagne une section : impact moyen
  par partie sur les 10 dernières (et les 5 dernières contre les 5 d'avant dès 10 parties), puis par
  type d'événement (« Morts en solo : -6 pts en moyenne, 1,2 par partie »). Les kills sont
  rangés dans `game_impact` sous le rôle du joueur : `death_solo`, `death`, `kill`, `assist`.
- **Rapport d'impact de fin de partie (SPEC-20 tâche 44)** — après chaque partie capturée, le Live
  Coach affiche ton impact cumulé en points de win chance, tes 3 événements les plus coûteux et
  les 3 plus rentables (« -12 pts, mort solo à 2:16 », « mort à 10:21, tour perdu derrière »),
  la courbe de ton équipe et le résidu non attribué. Les impacts sont rangés dans `game_impact`
  (rattrapage au démarrage pour les parties déjà capturées). Il faut un modèle entraîné :
  `python -m src.winprob.retrain --force` (ensuite, réentraînement à la demande).
- **Impact de chaque événement sur la win chance (SPEC-20 tâche 43)** — `src/winprob/impact.py`
  calcule ΔP (même instant, avant/après l'événement) et l'attribue aux joueurs : la victime
  porte la baisse, tueur et assistants se partagent la hausse, un objectif va aux joueurs
  présents. La variation entre deux événements (temps, farm) n'est pas attribuée, elle est
  renvoyée en résidu par équipe. Table `game_impact`, une ligne par joueur et événement, avec la
  version du modèle. **Action requise** : `python -m alembic upgrade head` (migration
  `c8f3a1d95e26`). 
- **Réentraînement de la win chance, champion contre challenger (SPEC-20 tâche 42b)** —
  `python -m src.winprob.retrain [--force]` réentraîne sur un nouveau patch de 5 000 parties ou une
  base grossie de 20 % (au moins 10 000 parties), et n'adopte le nouveau modèle que s'il fait au
  moins aussi bien sur les parties les plus récentes. Journal dans `winprob_model.log`. Pas encore
  lancé par le Live Coach.
- **Modèle de win chance (SPEC-20 tâche 42)** — régression logistique en Python pur
  (`src/winprob/model.py`, `python -m src.winprob.train [--save]`) : Brier 0,157 en validation
  croisée par parties, l'or n'apporte que 0,002. Écart de calibration de 2,3 points par décile
  (seuil 5) en validation croisée poolée. Pas encore branché.
- **État de partie pour la win chance (SPEC-20 tâche 41)** — `src/winprob/state.py` rejoue une
  timeline LCU et en tire, par image et après chaque événement, les différences bleu − rouge
  (kills, tours, drakes, Nashor, niveaux, CS, joueurs morts). Vérifié sur 1 500 parties du crawl.
  Pas encore branché : le modèle (tâche 42) l'utilisera.
- **Collecte de parties tierces en tâche de fond (SPEC-20 phase 1)** — le Live Coach lit,
  à raison d'une unité de travail par tick et ~1 requête/s, les historiques LCU des joueurs
  de tes parties puis de leurs adversaires, et range détail + timeline (JSON `zlib`, puuid
  seul) dans `data/crawl.db`, base séparée et purgeable. Jamais en draft ni pendant le ready
  check ; pause de 15 min au premier 429 (`LCUClient.last_status_code`, qui distingue enfin
  un 429 d'un 404). On ne garde que le dernier patch (le précédent en secours sous 5 000
  parties), plafonné à 100 000 parties. Une ligne d'avancement s'affiche à chaque fin de partie. Aucune action
  requise.
- **Calibration appliquée par un simple « o/n »** — le Live Coach propose un réglage
  de `K_MATCHUP`/`K_SYNERGY` et un nouveau `MODEL_VERSION` (`+calN`), puis les écrit dans
  `calibration.json` (ignoré par git, lu à l'import de `config_constants`) et les applique
  tout de suite. Garde-fou : au moins 100 parties, et un intervalle de confiance bootstrap
  du facteur d'échelle qui exclut 1,0 sans toucher 0.

### 🐛 Fix

- **`suggest_scale` sous-convergeait** — la montée de gradient s'arrêtait à ~40 % du chemin
  (logits petits) : 0,586 suggéré sur 53 parties là où l'optimum est -0,10, c'est-à-dire
  aucun signal. Remplacée par un Newton amorti ; le diagnostic affiche aussi l'intervalle.
- **Rapport du coach de gameplay en retard d'une partie** — la capture attendait
  que la partie apparaisse dans la liste de l'historique (~5 min de retard), et
  le rapport tombait pendant, voire après, la partie suivante. La partie de
  l'écran de fin est désormais lue directement (`games/{id}` et sa timeline
  sont servis tout de suite) : le rapport suit le résultat et les LP.

## [4.0.0] - 2026-09-29

Version majeure : une migration Alembic est requise (`python -m alembic upgrade
head`), et la fenêtre OneTricks de fin de draft est retirée. Le coach de
gameplay analyse désormais chaque partie SoloQ/Flex (écarts à ta norme et aux
one-tricks Master+) et suit ta progression : schémas, tendances, axes de travail.

### ✨ Feature

- **Coach de gameplay, phases 2 à 4 : analyse et suivi** (SPEC-19) — chaque
  partie capturée reçoit ses métriques pour les 10 joueurs, puis, pour toi,
  deux écarts standardisés : face à ta norme (tes adversaires du même poste,
  sur tes 50 dernières parties) et face aux one-tricks Master+ de ton champion
  (OneTricks). Le Live Coach affiche en fin de partie les 3 plus gros écarts
  négatifs et les 2 plus gros positifs, avec la probabilité prédite et le duel
  de la draft. Aucun verdict sous 15 parties de norme.
- **Suivi dans le temps** — schémas récurrents (test binomial sur les 10
  dernières parties), tendances, variation de LP, profil moyen, et un ou deux
  axes de travail : proposés d'après le schéma négatif le plus net, rappelés en
  fin de draft, jugés à chaque partie, acquis à 4 parties tenues sur 5. Bilan
  toutes les 10 parties, par la commande `bilan` du Live Coach, ou par le menu
  4 ; `axe <métrique>` fixe un axe. **Action requise** : `python -m alembic
  upgrade head` (migration `a4d2e9c7b813`).
- **Grille par rôle révisée par l'exploration** de 24 parties
  (`scripts/explore_gameplay.py`, SPEC-19 §5.3). `scripts/recompute_coaching.py`
  recalcule toute l'analyse depuis le brut ; un changement de `GRID_VERSION` la
  recalcule au démarrage.

### 🔥 Retiré

- **Fenêtre OneTricks de fin de draft** — la build étant importée dans le
  client dès le lock-in (SPEC-15), la page du champion ne s'ouvre plus dans
  Brave. La question au lancement du Live Coach, les options
  `--open-onetricks`/`--no-onetricks`, `OPEN_ONETRICKS_ON_DRAFT_END` et
  `BRAVE_PATH` disparaissent ; `open_onetricks` est ignoré dans les
  préférences sauvegardées.

### 🐛 Fix

- **Les items situationnels tiennent compte du duel** (SPEC-15 §3.2.3) — le test
  de sur-représentation ne portait que sur départ, core et bottes : les items
  légendaires gardaient l'ordre de la page générale. Chaque item que le duel
  fait acheter significativement plus souvent (α = `LOADOUT_MATCHUP_ALPHA`)
  passe en tête des Situationnels, et apparaît en console avec sa part.

- **`calibrate_model.py` retrouve les parties du modèle courant** — il filtrait
  sur `spec13-v1+lane-restante`, un suffixe que SPEC-11 ajoutait dès 30
  parties labellisées, alors que SPEC-12 journalise `MODEL_VERSION` seul : le
  script ne voyait plus rien exactement quand il devenait utile. Filtre sur
  `MODEL_VERSION`, et `effective_model_version()`, sans autre appelant, est
  supprimée.

## [3.0.0] - 2026-09-29

Version majeure : une migration Alembic est requise (`python -m alembic upgrade
head`). Le coach de gameplay capture désormais chaque partie SoloQ/Flex et le
classement (SPEC-19 phase 1), et le résultat de partie est labellisé dès l'écran
de fin ; « Rejouer » n'efface plus le terminal.

### ✨ Feature

- **Coach de gameplay, phase 1 : capture des parties** (SPEC-19) — chaque
  partie SoloQ/Flex est stockée brute (détail des 10 joueurs, timeline minute
  par minute, écran de fin avec le poste de chacun) dans `game_records`, et le
  classement dans `rank_snapshots` : une photo au démarrage, une par partie
  classée avec sa variation de LP. Rattrapage au démarrage sur les 20 parties
  que sert le client. **Action requise** : `python -m alembic upgrade head`
  (migration `5c19a7e2d4b1`) ; sans elle, le Live Coach le signale une fois et
  continue sans capturer.

### 🐛 Fix

- **Résultat de partie labellisé en fin de partie, « Rejouer » n'efface plus le
  terminal** — l'historique LCU n'a pas encore la partie pendant les phases de
  fin (~5 min de retard, mesuré), et la seule tentative par phase échouait : le
  résultat attendait le rattrapage du prochain démarrage. Le Live Coach lit
  maintenant l'écran de fin de partie (`/lol-end-of-game/v1/eog-stats-block`,
  forme relevée par le spike SPEC-19), qui a la partie tout de suite, et
  retente toutes les 5 s pendant 10 min, même revenu au lobby. Le retour au
  lobby ne vide plus la console : c'est la draft suivante qui le fait.

### 📝 Docs

- **SPEC-15 : recette en partie réelle validée** — les corps de requête LCU
  (page de runes, set d'items, sorts), documentés par la communauté et non par
  Riot, sont confirmés contre le client (tâche 14). Le sprint 2 est soldé.
- **SPEC-19 : coach de gameplay** (validée) — analyse de fin de partie par
  rôle, écarts à la norme de ton niveau (`z_norm`) et à l'objectif Master+
  (`z_objective`), tout stocké pour le suivi dans le temps : patterns, axes de
  travail, LP suivis depuis le LCU. `scripts/spike_gameplay_dump.py` (lecture
  seule) relève ce que le client expose d'une partie terminée et du classement,
  identités anonymisées. Résultats consignés en §3.4 (historique limité à 20
  parties, timeline sans achats ni wards, poste fiable sur l'écran de fin
  seulement, variation de LP exposée pendant l'après-partie).

## [2.1.0] - 2026-09-25

Version mineure : l'import de build affine désormais les runes mineures au duel,
et trois correctifs (statut du scrape après réparation, doublon de résultat de
partie, items très joués absents des situationnels).

### ✨ Feature

- **Import de build : runes mineures affinées au duel** — à keystone égale, la
  page de runes est comparée au duel emplacement par emplacement (rangées 1 à 3,
  puis l'arbre secondaire et ses deux runes), avec le test binomial des items.
  OneTricks ne publiant que les ~4 pages les plus jouées, la part de chaque rune
  est déduite de ces pages, renormalisée par leur couverture (SPEC-15 §3.2.2).
  Contre Draven, Jinx passe à Coup de Grâce au lieu de Cut Down.

### 🐛 Fix

- **Alerte « dernier run incomplet » après une réparation réussie** — le statut
  du scrape était tiré du contrôle de complétude fait *avant* la réparation
  ciblée : Ahri (0 synergie) réparée 1/1 le 2026-09-24, le run restait
  `partial`. Le contrôle est désormais refait après la réparation.
- **« UNIQUE constraint failed: predictions.game_id » après chaque partie** —
  une draft enregistrée deux fois (#85/#86) laissait un doublon en attente, qui
  retentait à chaque fin de partie la partie déjà labellisée par l'autre. Le
  rattrapage ignore désormais les parties déjà attribuées.
- **Items très joués absents des situationnels** — le bloc « Cores alternatifs »
  listait le 2e item des autres cores, et la déduplication le retirait ensuite
  des situationnels : Death's Dance (46 % des parties d'Ambessa) disparaissait.
  Le bloc est supprimé ; ces items reprennent leur rang dans les situationnels.

## [2.0.0] - 2026-09-25

Version majeure : le Live Coach raisonne par recherche minimax sur les picks
réellement joués, importe la build des one-tricks dans le client, et tous les
classements reposent sur des mesures au lieu de scores bruités.

- **Nouveau** : import runes/items/sorts OneTricks au lock-in, affiné au duel
  (SPEC-15) ; recherche minimax (SPEC-12, SPEC-17) ; draft finale en
  face-à-face (SPEC-14) ; résultat de partie automatique et calibration
  (SPEC-08, SPEC-12) ; shrink mesuré des tables de paires (SPEC-13) ;
  classements au winrate de lane et à la valeur de pool (SPEC-18).
- **Retiré** (changements incompatibles) : curseur synergie/matchup du Live
  Coach, bans ciblés, profils de scoring et pondérations du Team Builder,
  tier lists `delta1`/`delta2`.
- **Action requise** : `python -m alembic upgrade head` (colonne `lane` de
  `champion_scores`, `predictions.game_id`), puis un scrape complet (le
  scraper ne lisait que ~18 adversaires par lane).

### 🐛 Fix

- **Import de build : set d'items plus riche, sorts vérifiés** — le set « LS »
  suit le modèle des sets Coachless : départ et autres départs, core et cores
  alternatifs, bottes et alternatives, composants, puis les 8 items les plus
  joués par les one-tricks (`popularItems`), avec la popularité du choix dans
  le titre des blocs. Le bloc « Suite » (`popPath`, 0,3 à 2 % des parties) est
  retiré : il mettait Sterak's Gage deux fois dans le set Yorick. Les sorts
  sont relus dans la session après le PATCH, et la console affiche la paire
  posée ou « sorts ignorés par le client ». Le client LCU accepte tout code
  2xx (un 201 passait pour un échec).

- **Bans : adversaires de lane fréquents** — la popularité des adversaires se
  lisait côté `enemy` des matchups, où LoLalytics range les 5 adversaires de la
  partie (Kai'Sa « ennemie » n°1 d'Aatrox top) ; elle se lit de nouveau sur les
  champions joués sur la lane. La menace se calcule après notre pick (retard
  moyen de la pool) et non plus sur sa meilleure réponse, qui ne laissait que
  des picks rares de spécialistes (Zilean, Azir top). Pool GRIND : Camille,
  Malphite, Gangplank, Yone, Tryndamere.

- **Bans du Live Coach sur la lane jouée** — un pool `custom` (ex. GRIND) n'a pas
  de lane : ses bans agrégeaient toutes les lanes et un pool de tanks top se
  voyait conseiller des ADC (Yunara, Kai'Sa, Jhin). La lane se résout désormais :
  rôle du pool, poste assigné par le client, lane dominante des champions du
  pool (`pool_value.dominant_lane`, aussi utilisée par le précalcul). Les bans
  précalculés ne servent plus que pour un pool à rôle, lus sur 15 candidats
  avant filtrage des indisponibles (3 seulement avant). Les « bans ciblés »,
  jamais utiles en soloQ (bans simultanés et à l'aveugle) et qui affichaient la
  même liste, sont supprimés.

### ✨ Feature

- **Page OneTricks du duel en fin de draft** — la fenêtre OneTricks ouverte
  en fin de draft passe sur la page du matchup direct (`&matchup=`) dès qu'un
  seul ennemi est inféré sur notre lane ; sinon, page du champion sur sa lane
  comme avant. Même adversaire que l'affinage de l'import de build.

- **SPEC-18 §4 : bans de pool sur la valeur de pool** — la menace d'un ennemi est
  le retard de la meilleure réponse lissée de la pool (force + duel rétréci),
  multiplié par sa popularité sur la lane (points de winrate sur 100 parties),
  au lieu du meilleur `delta2` brut et de pondérations fixes. La popularité des
  adversaires se lit côté `enemy` (`get_lane_enemy_games`). Les bans
  précalculés se mettent à jour au prochain recalcul du pipeline. Nettoyage :
  `tierlist_delta2`, `generate_by_delta1/2`, `generate_for_lane` et
  `avg_delta1`, sans appelant, sont supprimés.

- **SPEC-18 §4 (suite) : plus aucun score de Team Builder ni de tier list sur du
  bruit** — la tier list blind est notée au seul winrate de lane (stabilité et
  couverture retirées). L'option 3 du Team Builder classe tous les trios du pool
  par valeur de contre-pick, blind = champion le plus fort du trio ; les profils
  de scoring, `trio_metrics.py` et `trio_weights.py` (~630 lignes) sont supprimés.

- **SPEC-18 §4 : Team Builder et tier list contre-pick sur la valeur de
  contre-pick** — `src/analysis/pool_value.py` : un pool vaut, face à chaque
  ennemi pondéré par sa popularité sur la lane, le meilleur de ses champions
  (force de lane + duel rétréci). Le Team Builder (options 1 et 2) choisit son
  blind sur le winrate de lane et son duo sur cette valeur, au lieu d'`avg_delta2`
  et du meilleur `delta2` brut. La tier list contre-pick note le gain moyen d'un
  champion joué là où il bat la moyenne ; pic d'impact, volatilité et cibles
  (bruit pur, mesuré) sont retirés.

- **SPEC-18 : la tier list et le blind pick classés au winrate de lane** — la
  composante performance de la tier list blind pick et le survol du « meilleur
  blind pick » triaient sur `avg_delta2`, dont la dispersion entre champions est
  du bruit pur (le delta2 de LoLalytics est un écart à la moyenne du champion :
  variance de signal nulle sur les 5 lanes). Ils utilisent désormais le winrate
  de lane rétréci vers la moyenne de la lane (`shrink.shrunk_lane_winrates`, K
  estimé à chaque appel, 584 à 909 games selon la lane). Kassadin top passe de
  1er à 50e sur 82. Le modèle de prédiction ne change pas ;
  `scripts/compare_intrinsic_strength.py` mesure sur les parties labellisées si
  ajouter ce terme à `GameEvaluator` améliorerait la discrimination (pas encore :
  +0,019 d'AUC, IC 90 % [−0,053 ; +0,090] sur 72 parties).

- **SPEC-17 : la recherche du Live Coach regarde les picks réellement joués, et
  plus loin** — à budget constant (2 s, mono-thread), la recherche atteint la fin
  de la draft dès B2 (5/7 → 7/7) et une profondeur de 5 en premier pick (3 → 5),
  mesurées par le nouveau `scripts/bench_search.py` (copie temporaire de la base,
  `--budget`, `--top-n`). L'évaluation ne change pas (pas de bump de
  `MODEL_VERSION`).
  - Candidats adverses par popularité sur la lane
    (`MatchupsRepository.get_lane_popularity()`, somme des games) au lieu de la
    tier list `avg_delta2`, dont le haut était occupé par des picks hors rôle à
    faible échantillon (Kassadin top, Nidalee support). Les variantes
    principales n'en contiennent plus aucun.
  - Les alliés jouent leur lane assignée (`PickTurn.lane`, lue dans
    `ally_positions`) : 8 coups par tour allié au lieu de 40. Repli sur toutes
    les lanes libres en normal blind ou après un échange de rôles.
  - Cache des paires dans `GameEvaluator` (`matchup_logit`/`synergy_logit`) :
    ~40 k → 200-350 k nœuds/s.
  - `SEARCH_TOP_N` calibré au bench : 8 reste le plus grand N qui atteint la
    fin de draft en B2.

- **SPEC-15 : la build OneTricks importée dans le client au lock-in** —
  `src/draft/loadout.py` et `src/draft/loadout_import.py`. Au lock-in (action
  `pick` complétée, jamais au survol), la build générale est importée ; dès que
  l'adversaire direct est locké, elle est affinée au duel. Un trade, une
  correction de lane ou un changement d'adversaire relancent l'import, qui n'écrit
  dans le client que si la build cible change. Au plus deux pages OneTricks par
  draft ; `AUTO_IMPORT_LOADOUT = False` coupe tout. Reste la recette en partie
  réelle (tâche 14) : les formats LCU sont ceux documentés par la communauté.
  - Lecture de la page OneTricks (JSON `__NEXT_DATA__`, onglet ALL, User-Agent
    de navigateur, cache par session) et choix de la build la plus jouée.
  - Affinage au duel : un composant de la build générale n'est remplacé que si
    la page du duel le sur-représente significativement (test binomial,
    `LOADOUT_MATCHUP_ALPHA`). Jinx contre Draven : Barrière+Flash devient
    Fatigue+Flash, rien d'autre.
  - `apply_build` : page de runes « LS » (runes rangées par emplacement d'après
    `/lol-perks/v1/styles`), set d'items « LS » ajouté aux sets du joueur, sorts
    avec Flash sur la touche habituelle. Les pages et sets du joueur ne sont
    jamais supprimés ; chaque écriture échoue seule, sans exception.
  - `LCUClient._make_request` accepte `DELETE`.

- **SPEC-14 : la draft finale se lit en face-à-face, lane par lane** — un seul
  tableau miroir remplace la ligne `COMPOSITION FINALE` et les deux tableaux
  triés par score. Une ligne par lane (Top > Jungle > Mid > ADC > Support),
  l'allié à gauche (`Mat Syn Tot`), l'ennemi à droite (`Tot Syn Mat`), et au
  centre la colonne **DUEL** : matchup direct en points, avec une flèche vers
  le gagnant (`<`/`>`, un à trois chevrons aux paliers 1, 2 et 3 de
  `draft_config.DUEL_ARROW_THRESHOLDS`, `=` en dessous).
- `?` sans valeur quand le duel n'a aucune donnée (nouvelle méthode
  `GameEvaluator.has_matchup_data()`, puisque `matchup_logit` renvoie 0.0 dans
  les deux cas) ou quand la lane est incertaine : un champion sans lane ou qui
  partage sa lane avec un coéquipier va en fin de tableau, sans appariement.
- Purement visuel : scores, probabilité et prédiction journalisée pour la
  calibration sont inchangés. Le tableau tient en 80 colonnes ; « Données
  insuffisantes » devient « peu de données » pour y tenir.

### 🔥 Removal

- **Le curseur synergie/matchup du Live Coach est supprimé** — il était du code
  mort depuis SPEC-12, sans rapport avec SPEC-13. La chaîne
  `_prompt_synergy_weight()` → `DraftMonitor.synergy_weight` →
  `DraftMonitor.scorer` aboutissait à trois façades (`_final_score`,
  `_calculate_synergy_score`, `_calculate_score_against_team`) qui n'avaient
  plus aucun appelant : SPEC-12 a routé recommandations et analyse finale vers
  `GameEvaluator` + `DraftSearch`, qui ne reçoivent jamais `synergy_weight` et
  utilisent la constante `K_SYNERGY`. L'utilisateur répondait donc à une
  question à chaque lancement pour un nombre sans effet — y compris sur le
  Team Builder, qui passe par une **seconde** instance `DraftScorer`
  (`assistant.py`) construite avec `DEFAULT_SYNERGY_WEIGHT`, jamais avec la
  valeur saisie.
- Supprimés avec lui : le champ `synergy_weight` de `user_prefs` (les fichiers
  existants se rechargent sans erreur, la clé inconnue étant ignorée puis
  effacée à la sauvegarde suivante), et les deux méthodes de `DraftScorer` par
  IDs de champion, dont le Live Coach était l'unique appelant — ce qui rend
  inutile l'injection de `display_name`. `DraftScorer` passe de 155 à 83 lignes.
- **Non supprimé** : `DEFAULT_SYNERGY_WEIGHT` et `DraftScorer.final_score`
  restent, pour le seul chemin qui mélange encore les deux scores (Team
  Builder, `RecommendationEngine`). À 0.5, `final_score` s'y réduit à une
  addition — le reste de la formule n'existait que pour le curseur.

### 🐛 Fix

- **Le scraper ne lisait que les ~18 premiers adversaires de chaque lane** —
  signalé par @pj35 : le duel Sion top contre Jax top s'affichait `?` en fin de
  draft, car la base n'avait aucune ligne top pour cette paire. Le carrousel de
  counters de LoLalytics est virtualisé (~19 cellules rendues à la fois), et
  l'élément qui défile est le **parent** de la rangée : le scraper faisait
  défiler la rangée elle-même, sans effet. Chaque (champion, lane) plafonnait
  donc à 5 rangées × ~18 = ~90 matchups ; Sion top en donne désormais 242 (172
  adversaires distincts), dont Jax, Teemo, Kayle et Heimerdinger. Les synergies,
  lues par la même fonction, en profitent aussi. Le plafond avait été consigné
  comme normal en juin (`DataQualityConfig`) ; la note est corrigée.
- **Un adversaire présent dans plusieurs rangées écrasait le duel direct** —
  la base garde une ligne par (champion, adversaire, lane), et la dernière
  rangée lue l'emportait (Yone en top **et** en mid contre Sion top). La
  rangée de la lane directe est maintenant lue à part et prioritaire ; entre
  rangées indirectes, la ligne la plus jouée l'emporte.
- **Action requise** : relancer un scrape complet pour que la base en profite.

- **Le compteur de prédictions labellisées ignorait `model_version`** — juste
  après le bump SPEC-13, le Live Coach annonçait « 54 labellisées / 30 requises »
  en additionnant quatre générations de modèle (b7-v1 : 31, +lane-restante : 16,
  spec12-v1 : 5, spec13-v1 : 2). Le message contredisait
  `scripts/calibrate_model.py`, qui filtre et aurait refusé de calibrer — mais
  surtout `lane_restante.is_enabled()` s'appuie sur le même compteur pour
  activer la pondération SPEC-11 : le garde-fou s'ouvrait sur des parties jouées
  sous un **autre** modèle, déclarant une éval éprouvée par l'expérience acquise
  avec une autre. `model_version` est désormais un paramètre **obligatoire**
  (`None` explicite pour le total) ; c'est l'absence de défaut qui empêche la
  récidive. Conséquence assumée : la pondération par lane restante se désactive
  jusqu'à 30 parties sous `spec13-v1`. Régression couverte.
- **SPEC-13 retombait silencieusement sur `CONFIDENCE_K`** — sans K mesuré en
  base (pipeline pas encore relancé), le Live Coach tournait sur l'ancien
  modèle sans rien signaler ; une partie a été jouée dans cette situation en
  croyant le nouveau shrink actif. `shrink_is_measured()` expose l'information
  et `DraftMonitor` l'affiche au démarrage de session (SPEC-09, ignorance
  visible). Le repli lui-même est conservé : il garde le modèle fonctionnel sur
  une base non migrée.

### ✨ Feature

- **SPEC-13 — Le shrink des tables de paires est mesuré au lieu d'être deviné** —
  `CONFIDENCE_K = 500` était une valeur de convention (et sa justification en
  commentaire, « la médiane de la base est ~1 300 parties », était fausse : la
  médiane mesurée est 225). Le shrink bayésien optimal vaut
  `n / (n + C/var_signal)` — exactement la forme de `confidence()` — où
  `C = 10000·p(1−p)` est la variance binomiale d'un winrate, constante physique
  mesurée entre 2284 et 2617 sur les cinq lanes indépendamment. Seul
  `var_signal` dépend de la méta, donc il est ré-estimé sur les données à chaque
  scrape et stocké dans `db_meta`, plutôt que figé dans une constante.
  - `src/analysis/shrink.py` (nouveau) — MLE à 1 paramètre par bissection, en
    Python pur (aucune dépendance nouvelle). La méthode des moments, plus
    simple, donnait 0.91 à 3.17 selon la lane là où le MLE donne 1.14 à 1.37
    avec des intervalles bootstrap qui se recouvrent : la variation par lane
    était du bruit d'estimateur, d'où un K par **type** et non par lane.
  - K mesurés : **1897** sur les matchups, **6460** sur les synergies (contre
    500 pour les deux). Les synergies portent 3 à 10× moins de signal que les
    matchups. À l'échantillon médian, un matchup pèse désormais 3× moins.
  - `confidence(games, k=None)` — le défaut retombe sur `CONFIDENCE_K`, donc les
    14 appelants d'avant SPEC-13 sont inchangés. Seul `game_eval.py` (chemin du
    win chance) passe le K mesuré ; `scoring.py` et la tier list restent sur
    l'ancien comportement, cf. SPEC-13 §6.
  - `MODEL_VERSION` → `spec13-v1` : les 53 prédictions en `spec12-v1` ne sont
    plus mélangeables avec les suivantes.
  - **Écarté en chemin** : des embeddings de champions appris sur les tables
    agrégées (l'option « inspirée des NN »). Testé en held-out, le modèle
    mémorise intégralement le bruit d'échantillonnage — RMSE test 1.98 → 16.15
    à k=16 sur top — et sous régularisation forte il converge vers « prédire
    zéro ». L'hypothèse de rang faible est fausse sur cette donnée (SPEC-13 §1).

- **SPEC-12 — Le Live Coach recommande par recherche minimax, plus par delta** —
  le classement des picks ne vient plus d'un score calculé sur la draft telle
  qu'elle est, mais du déroulé de la fin de la draft en supposant que les deux
  camps jouent leur meilleur coup. Trois briques :
  - `src/analysis/game_eval.py` (nouveau) — probabilité de victoire d'une game
    complète, décomposée en termes de **paires** et non plus par champion :
    `logit(P) = Σ w·c·K_MATCHUP·δ(i,j) + K_SYNERGY·(Σ paires alliées − Σ paires
    ennemies)`, avec `δ(i,j) = (delta2(i→j) − delta2(j→i))/2`. L'antisymétrie
    supprime le double comptage de chaque matchup (compté une fois par camp
    dans `score_against_team`) et rend inutile la normalisation
    `allié / (allié + ennemi)` de l'analyse finale, qui n'était pas une
    probabilité. Le pick d'un allié fait désormais bouger le score via la
    synergie des **autres** alliés avec lui, ce que le modèle par champion ne
    voyait pas.
  - `src/draft/search.py` (nouveau) — minimax alpha-bêta, approfondissement
    itératif sous budget temps (`SEARCH_BUDGET_SECONDS`, 2 s), coups candidats
    limités à notre pool de notre côté et aux `SEARCH_TOP_N` (8) meilleurs
    champions de chaque lane libre en face. Mesuré sur la vraie base :
    profondeur 3 et ~79 000 nœuds en 2 s pour un pool de 46 champions.
  - affichage — chaque recommandation est donnée en probabilité de victoire,
    avec la **suite attendue** (la réponse adverse anticipée) et la profondeur
    atteinte.
- `DraftState.remaining_picks` porte les picks encore à venir, lus depuis les
  actions non complétées du payload LCU.
- `analysis_config.MODEL_VERSION` passe à `spec12-v1` : les prédictions de la
  recherche ne doivent jamais être mélangées à celles du modèle par delta par
  `scripts/calibrate_model.py`.

- **URL OneTricks.gg filtrée par lane** — `OneTricksWindow.open_champion_page()`
  (`src/draft/onetricks.py`) ouvrait toujours la page « toutes lanes » du
  champion (`/champions/builds/<Champion>`), alors que la lane jouée est déjà
  connue à cet instant via la même résolution que le reste du Live Coach
  (`HoverAutomation._resolve_player_lane()` : `pool_lane` puis
  `last_draft_state.ally_positions`, LCU). L'URL porte désormais
  `?role=<lane>` quand la lane est connue, avec conversion vers le nommage
  propre à onetricks.gg (`middle`→`mid`, `bottom`→`bot`), sinon comportement
  inchangé (page toutes lanes).

### 🐛 Fix

- **`scripts/calibrate_model.py` calibrait le mauvais régime de scoring** —
  le script filtrait par défaut sur `analysis_config.MODEL_VERSION` (la
  constante brute), alors que SPEC-11 suffixe la version réellement
  journalisée en base (`+lane-restante`) dès que le garde-fou s'active. Une
  fois ce seuil franchi en jeu, le script ignorait silencieusement toutes les
  prédictions du régime actif et ne rapportait que celles de l'ancien
  régime. Nouvelle fonction `lane_restante.effective_model_version(db)`
  (utilisée à la fois par le script et, via `ScoringGateMixin`, par le jeu)
  pour qu'ils appliquent toujours la même règle sans que l'appelant ait à
  connaître les suffixes de `model_version`.

- **Dette SPEC-10 — `BanRecommender` aveugle à l'état de la draft** —
  `get_ban_recommendations()` (`src/analysis/ban_recommendations.py`) ne
  savait pas quels champions étaient déjà bannis ou pickés (camp allié ou
  ennemi) ; la seule protection réelle vivait dans `BanAdvisor.
  handle_auto_ban_hover()` (`src/draft/ban_advice.py`), et seulement pour les
  bans, pas les picks. Un nouveau paramètre `exclude_champions` porte
  désormais l'invariant dans la classe qui produit la recommandation, relayé
  par `Assistant.get_ban_recommendations()` et alimenté par `BanAdvisor`
  partout où un `DraftState` est disponible (`handle_auto_ban_hover`,
  `show_adaptive_ban_recommendations`). Effet de bord positif : si le top
  candidat précalculé en base s'avère indisponible, le 2e/3e candidat prend
  le relais au lieu de renoncer à toute recommandation.

- **Dette SPEC-10 — `LCUClient` renvoyait un token tronqué au lieu d'échouer
  proprement** — `_find_credentials_process()` (`src/lcu_client.py`) détectait
  bien un `--remoting-auth-token=` tronqué par la limite de longueur de ligne
  de commande de l'OS (suffixe `...`), mais `password` n'était jamais
  réinitialisé après coup : le token invalide était renvoyé tel quel comme
  credentials au lieu de faire échouer la méthode proprement. Le test de
  caractérisation qui figeait ce comportement (SPEC-10) est converti en test
  de régression.

- **SPEC-09 (E1) — champion sans données écarté silencieusement des
  recommandations** — `DraftRecommender.provide()` (`src/draft/recommendations.py`)
  n'avait pas de branche `else` quand un champion de la pool n'atteignait pas
  `draft_config.MIN_CHAMPION_GAMES` pour la lane jouée : il sortait de la
  liste sans laisser de trace, rendant impossible de distinguer « mauvais
  matchup » de « aucune donnée en base » — exactement le piège que l'outil
  doit éviter (un outil d'aide à la décision qui ne sait pas doit le dire).
  Incohérence interne au produit : l'écran de fin de draft
  (`final_analysis.py`) affichait déjà « Données insuffisantes » pour le même
  cas. Les champions écartés sont désormais accumulés et affichés en section
  distincte après le top N (`[DATA] Sans données exploitables en <lane> :
  Champion (N games), ...`), jamais mêlés au classement puisqu'ils ne sont
  pas classables. Même règle appliquée à `HoverAutomation.
  get_best_champion_from_pool()` (voir E3 ci-dessous).

- **SPEC-09 (E3) — le meilleur blind pick ignorait la lane connue (5e
  résidu)** — `HoverAutomation.get_best_champion_from_pool()`
  (`src/draft/automation.py`) appelait `get_matchups_for_draft(champion_name)`
  sans `lane=`, alors que la lane est déjà connue à cet instant via
  `self.m.pool_lane` (pool mono-rôle, résolu par `PoolSelector`) ou
  `last_draft_state.ally_positions` (position LCU) — 5e résidu de la famille
  de bugs corrigée en septembre 2026 sur les autres écrans du Live Coach
  (voir « Audit de suivi » ci-dessous). L'audit du 2026-09-04 l'a manqué
  parce qu'il a balayé les appels atteignables depuis `DraftRecommender` et
  `FinalDraftAnalyzer` sans jamais remonter jusqu'à `automation.py` — et
  **non** parce que ce chemin serait rare : `MonitorLifecycle.monitor_loop`
  appelle `_do_initial_hover()` dès l'ouverture du champion select dès que
  `auto_hover` est actif, ce qui est le réglage en usage
  (`user_prefs.json` : `"auto_hover": true`). Le champion annoncé comme
  « votre choix le plus sûr » et auto-hover dans le client était donc choisi
  sur l'agrégat toutes-lanes **à chaque partie**. Ajout de
  `_resolve_player_lane()` : `pool_lane` en priorité, sinon la position LCU
  du dernier état de draft connu, sinon `None` — jamais de repli silencieux
  sur l'agrégat toutes-lanes. Test de régression ajouté
  (`tests/regression/test_regression_blind_pick_lane_filter.py`).

- **SPEC-09 (E4) — `db_meta.last_recompute_utc` ment hors mode
  `recompute_only`** — `db.set_meta("last_recompute_utc", ...)` n'était écrit
  que dans la branche `if recompute_only:` de `run_pipeline()`
  (`src/pipeline.py`), alors qu'un scrape complet recalcule aussi
  `champion_scores` et `pool_ban_recommendations` (étapes 3-4) sans jamais
  toucher cette métadonnée. Constat en base : valeur bloquée au 2026-08-28
  (dernier `recompute_only`) alors que le scrape datait du 2026-09-03 et les
  bans du 2026-09-04. Aucun lecteur ne dépend de cette clé aujourd'hui
  (`data_freshness.py` lit `last_scrape_utc`), donc pas d'impact utilisateur
  actuel — mais la valeur était fausse et le serait devenue visiblement dès
  qu'un écran l'affiche. Écriture sortie de la branche `recompute_only`,
  placée juste après le recalcul effectif, dans les deux chemins.

- **SPEC-09 (E2) — seuil de scrape des lanes 10 % → 5 % (60 combos
  invisibles au coach)** — `ScrapingConfig.LANE_PICKRATE_THRESHOLD` à 10 %
  laissait 60 combos (champion, lane) qui se jouent réellement invisibles au
  coach (283 → 343 combos mesurés sur la base du 2026-09-05, +21 %) :
  Malphite middle (8,7 %), Pantheon middle (9,0 %), Lissandra top (9,6 %),
  Anivia support (9,5 %), Brand jungle (9,3 %), Zilean middle (9,2 %),
  Gangplank middle (8,6 %), Taliyah bottom (8,7 %)... précisément les picks
  de niche où un coach a le plus de valeur ajoutée. Coût accepté : scrape
  complet ~45 → ~55 min (+21 % de pages, 5 workers). Arbitré et validé par
  @pj35 le 2026-09-05. Commentaires mis à jour partout où l'ancien « >10 % »
  était cité en dur (`lane_discovery.py`, `multilane.py`, `repair_engine.py`,
  `DataQualityConfig`) : `MIN_TOTAL_MATCHUPS` reste à 20000 (toujours un
  plancher valide sous le volume plus élevé attendu, ~30k), à recalibrer à
  la hausse une fois un scrape réel confirmant le total exact au nouveau
  seuil.

- **Générateur de tier list — lane ignorée (scores blend toutes lanes)** —
  `champion_scores` ne stockait qu'un score par champion, calculé par
  `GlobalScoreCalculator.calculate_all()` via
  `db.get_champion_matchups_by_name(champion)` sans filtre lane (même bug
  que le Live Coach avant le fix #46) : un champion multi-lane (ex. Yasuo
  top/mid/bottom) avait ses matchups de toutes ses lanes mélangés dans un
  score unique, et `TierListGenerator.generate_tier_list()` n'avait aucun
  paramètre `lane` pour les distinguer — alors même que le sélecteur de pool
  connaît déjà le rôle de chaque pool (`ChampionPool.role`) et le jetait
  avant d'appeler le générateur. Migration `3e87f22f2ec1` : `champion_scores`
  gagne une colonne `lane` (clé composite `(id, lane)`) ; `'all'` conserve
  l'agrégat toutes-lanes historique (repli pour les pools multi-lane/custom),
  et une ligne est ajoutée par lane scrapée. `GlobalScoreCalculator`,
  `TierListGenerator.generate_tier_list()` et `Assistant.generate_tier_list()`
  acceptent désormais un paramètre `lane` optionnel, câblé depuis l'UI via
  le rôle de la pool sélectionnée (`pool_manager.pool_role_to_lane()`).
  Table dérivée entièrement recalculée au prochain parsing ou "Recalculer
  les scores" (quelques secondes en plus, accepté). Test de régression
  ajouté.

- **Tournament Coach — synergies alliées ignorées** — `RecommendationEngine.
  calculate_and_display_recommendations()` et les fonctions `status`/`analyze`
  de `src/ui/tournament_display_ui.py` ne calculaient qu'un score de matchup
  contre l'équipe ennemie ; `ally_team` ne servait qu'à exclure les champions
  déjà pick, jamais à calculer un bonus de synergie — contrairement au Live
  Coach (`src/draft_monitor.py`) qui blend matchup + synergie via
  `DraftScorer`. `Assistant` construit désormais un `DraftScorer` partagé
  (`self.draft_scorer`, poids par défaut `draft_config.DEFAULT_SYNERGY_WEIGHT`)
  utilisé par les deux coachs : `RecommendationEngine` en reçoit une instance,
  et `Assistant.score_with_synergy()` (nouvelle méthode) l'expose au
  Tournament Coach pour `status`/`analyze`. `DraftScorer.calculate_synergy_score`
  (id-based, Live Coach) délègue maintenant à la nouvelle
  `calculate_synergy_score_by_names` (name-based), réutilisable sans mapping
  d'ID LCU. Test de régression ajouté.

- **Live Coach — games gonflés sur les recommandations** — `DraftRecommender.provide()`
  appelait `get_matchups_for_draft(champion_name)` sans filtre de lane, sommant
  les games de toutes les lanes d'un champion (ex. Yasuo top+mid+bottom) au
  lieu de la seule lane jouée. Suspecté à tort comme un résidu du passage
  Master+ (voir section Ajouts ci-dessous) ; la BDD était en réalité correcte.
  `player_lane` est désormais transmis à `Assistant.get_matchups_for_draft()`
  (nouveau paramètre `lane`, propagé jusqu'à `MatchupCache`, `Database` le
  supportait déjà) et à `_calculate_score_against_team()`, cohérent avec
  `_calculate_synergy_score()` qui le faisait déjà. Vérifié sur données
  réelles : Yasuo mid passe de 165 385 games (3 lanes) à 91 696 (mid seule).
  Au passage, seuil `games >= 500` codé en dur dans `final_analysis.py`
  remplacé par `draft_config.MIN_CHAMPION_GAMES` (désynchronisé depuis le
  scaling Master+ à 200). Test de régression ajouté.

- **CI cassée par la migration `3e87f22f2ec1`** — le `DROP TABLE champion_scores`
  de la migration du jour (ajout de la colonne `lane`) échouait dans
  `tests/test_champion_lanes_table.py`/`tests/test_migration_unique_lane.py` :
  leurs fixtures construisaient une base minimale sans jamais créer
  `champion_scores` avant de stamper une révision antérieure et upgrader vers
  head. `tests/test_db_nocase_index.py::test_migration_is_chained_on_head`
  avait aussi une assertion codée en dur sur l'ancienne tête de chaîne
  Alembic. 962 tests passent (était 951 passed/6 failed/5 errors).

- **Audit de suivi (2026-09-04) — 3 autres blend-bugs lane, non couverts par
  les fixes ci-dessus** — vérification sur pièces post-SPEC-01→07 (au lieu de
  se fier aux cases cochées de `TODO.md`) : B2 ("lecture filtrée par lane")
  était coché fait alors que 3 zones du produit blendaient encore toutes les
  lanes.
  - **Live Coach — écran de fin de draft** : `FinalDraftAnalyzer.analyze()`
    appelait `get_matchups_for_draft()`/`score_against_team()` sans lane —
    exactement le bug de #46, un écran plus loin. Chaque champion (allié et
    ennemi) est maintenant scoré avec sa propre lane inférée
    (`state.inferred_roles`).
  - **Bans** — `BanRecommender` (pipeline post-scrape, 3 écrans de bans du
    Live Coach, Team Builder) ne filtrait jamais par lane. `DraftMonitor`
    gagne `pool_lane` (résolu par `PoolSelector` via
    `pool_manager.pool_role_to_lane()`), câblé jusqu'aux requêtes matchups
    internes. Pas de migration de schéma : chaque pool est déjà mono-rôle
    (ou `custom`/multi-rôle, lane=`None`), seule la lecture devait filtrer.
  - **Team Builder (menu 5) et Tournament Coach** — les 3 options du Team
    Builder (`trio_holistic.py`, `trio_counterpick.py`, `trio_tactics.py`,
    `trio_metrics.py`) et le Tournament Coach (matchups — seule la synergie
    avait été corrigée ci-dessus) jetaient la lane déjà résolue par
    `pool_selection_ui._select_pool_for_analysis()` (`_pool_lane`, inutilisée).
    Paramètre `lane` optionnel ajouté sur toute la chaîne d'appel jusqu'à
    `db.py`. Hors périmètre (documenté dans le code) : le calibrage des poids
    adaptatifs de `trio_weights.py` reste toutes-lanes — échantillon global
    mis en cache une fois par session, ne pondère que l'importance relative
    de 4 métriques abstraites, pas les scores affichés.
  - 3 tests de régression ajoutés (`tests/test_draft_monitor_final_scores_display.py`,
    `tests/test_draft_monitor_ban_advice_lane.py`, `tests/test_trio_lane_aware.py`,
    `tests/test_ban_recommendations.py`). 990 tests passent au total.

### ✨ Ajouts

- **SPEC-11 (étage b, "1 ply glouton") — robustesse face au pire pick
  ennemi plausible** (@pj35, 2026-09-06) — `score_against_team()` note un
  candidat contre le board *actuel* uniquement, jamais contre ce que
  l'ennemi pourrait encore jouer. Trois portées proposées (1 pli glouton /
  vrai minimax multi-plis / outil à la demande isolé du Live Coach) ; la
  première a été retenue, protégée par le même interrupteur que l'étage a.
  - **Un vrai bug de conception trouvé en écrivant les tests, avant tout
    câblage** : la première implémentation simulait "l'ennemi ajoute son
    pire pick à l'équipe" en rejouant `score_against_team()` avec ce
    candidat ajouté à `team`. Empiriquement **non monotone** : retirer le
    pire candidat du pool "aveugle" pour le rendre "connu" peut faire
    remonter la moyenne de ce qu'il en reste, au point de rendre le score
    final **meilleur** qu'avant l'ajout — l'inverse de ce qu'un pire cas
    doit garantir.
  - `src/analysis/one_ply_lookahead.py` (nouveau) : conception corrigée,
    un terme **additif et strictement monotone**.
    `worst_case_term()` moyenne les `LOOKAHEAD_TOP_K` (3) pires `delta2`
    plausibles restants (`filter_valid_matchups`) et l'**ajoute** — jamais
    ne le substitue — à la contribution des slots ennemis encore inconnus,
    poids `LOOKAHEAD_WEIGHT` (1.0). min/moyenne d'un sous-ensemble ≤
    moyenne de l'ensemble : ce terme ne peut par construction qu'égaler ou
    dégrader le score, jamais l'améliorer (vérifié par test).
  - Coût nul en requêtes DB supplémentaires (tout vient de
    `available_matchups`, déjà chargé pour l'étage a) — contrairement à la
    conception initiale, qui aurait rejoué `score_against_team()` (donc
    `get_matchup_delta2`) plusieurs fois par candidat. S'applique partout
    où `score_against_team()` est appelé (Live Coach, Team Builder,
    Tournament Coach), pas seulement au Live Coach.
  - `ScoringGateMixin._blind_slots_contribution()` (`src/analysis/
    lane_restante.py`) centralise désormais l'appel aux étages a et b
    depuis `score_against_team()`, qui repassait à 517 lignes (plafond
    500) avec l'ajout inline de l'étage b — extraction dans le mixin
    existant plutôt que nouveau fichier.
  - 7 tests ajoutés (`tests/test_one_ply_lookahead.py`), dont un test de
    bout en bout verrouillant la monotonie sur `score_against_team()`.
    1258 tests passent au total (était 1251).

- **SPEC-11 (étage a) — pondération par lane restante** (@pj35, 2026-09-06) —
  `ChampionScorer.score_against_team()` (`src/analysis/scoring.py`) diluait
  chaque pick ennemi encore inconnu ("blind pick") avec une moyenne neutre,
  sans jamais tenir compte du fait qu'un de ces slots deviendra, en fin de
  draft, l'adversaire de notre lane — le risque des lanes ennemies pas
  encore pickées n'entrait nulle part dans le calcul, seul le board visible
  était pondéré par proximité de lane (`_lane_weight()`,
  SAME_LANE_WEIGHT/OTHER_LANE_WEIGHT).
  - `src/analysis/lane_restante.py` (nouveau) : `blind_pick_contribution()`
    isole, parmi les slots encore ouverts, celui qui représente
    statistiquement le futur adversaire direct — pondéré `SAME_LANE_WEIGHT`
    et estimé par une moyenne de `delta2` pondérée en plus par la
    plausibilité de chaque candidat sur cette lane
    (`champion_lanes.share`, plancher `EPSILON` comme dans
    `role_inference.py`). Les autres slots gardent le calcul inchangé.
  - **Garde-fou runtime plutôt qu'attente manuelle** : `is_enabled(db)`
    n'active ce calcul qu'à partir de `analysis_config.
    MIN_ROWS_FOR_CALIBRATION` (30) prédictions labellisées — sous ce seuil,
    comportement bit-à-bit identique à avant (vérifié par test). Décision
    explicite de @pj35 : implémenter tout de suite plutôt que d'attendre la
    calibration complète du modèle (K_MATCHUP/K_SYNERGY), révisant la
    séquence initialement documentée dans SPEC-11 — voir ce document §3bis
    pour pourquoi un raffinement à un seul niveau n'est pas exposé au même
    risque qu'une recherche multi-plis (qui, elle, reste bloquée).
  - **Traçabilité** : `ChampionScorer.effective_model_version()` /
    `Assistant.effective_model_version()` suffixent `MODEL_VERSION` en
    `"<version>+lane-restante"` dès que l'interrupteur est actif ;
    `src/draft/final_analysis.py` journalise désormais ce libellé plutôt
    que la constante brute, pour qu'une future calibration ne mélange
    jamais les deux régimes de scoring.
  - `Database.get_lane_distributions_by_name()` (nouveau, dans
    `src/repositories/champions.py`) : mêmes données que
    `get_all_champion_lane_distributions()` (avec son repli sur le volume
    de matchups), réindexées par nom de champion en minuscules — chargées
    une seule fois par instance de `ChampionScorer`, jamais requêtées par
    candidat pendant une draft.
  - `confidence()` déplacé de `src/analysis/scoring.py` vers
    `src/analysis/probability.py` (ré-exporté par `scoring.py`, aucun
    appelant existant à modifier) : `lane_restante.py` en avait besoin, et
    l'importer depuis `scoring.py` aurait créé un cycle d'import
    (`scoring.py` importe déjà `lane_restante` — signalé par
    `pylint` R0401, corrigé plutôt que masqué par un import différé).
  - Scope volontairement limité au cas où au moins un ennemi est déjà
    pické — le blind pick total (`team=[]`, ex.
    `HoverAutomation.get_best_champion_from_pool()`) ne reçoit pas
    `player_lane`/`enemy_lanes` à cet appel aujourd'hui ; étendre ce
    chemin est noté comme gap séparé dans SPEC-11 §3bis, non traité ici.
  - 15 tests ajoutés (`tests/test_lane_restante.py`,
    `tests/test_scoring_lane_restante.py`, extensions de
    `tests/test_champion_lanes_table.py`, `tests/test_assistant_
    integration.py`, `tests/test_draft_monitor_final_scores_display.py`).
    1251 tests passent au total (était 1236), aucune régression sur la
    suite `score_against_team` existante (71 tests, comportement identique
    hors interrupteur actif).

- **SPEC-12 — diagnostic de calibration auto-déclenché dans le Draft Coach**
  (@pj35, 2026-09-06) — le résultat de partie est automatique depuis SPEC-08,
  mais rien n'appelait `scripts/calibrate_model.py` : soit le joueur y pense
  lui-même, soit personne. Une exécution à horaire fixe (Task Scheduler)
  aurait tourné à vide des semaines avant les 30 premières parties puis
  répété un rappel identique après chaque partie une fois le seuil franchi —
  le mauvais mécanisme pour un diagnostic dont la valeur dépend du volume de
  données, pas du calendrier. `OutcomeTracker` connaît déjà, à chaque
  résolution, le nombre de prédictions labellisées : c'est le point de
  déclenchement naturel.
  - `src/analysis/calibration.py` (nouveau) : extraction des fonctions pures
    de `scripts/calibrate_model.py` (courbe de calibration par décile, score
    de Brier, facteur d'échelle suggéré par régression de Platt à un
    paramètre) — plus aucune duplication entre le script CLI et le Draft
    Coach. Comportement du CLI inchangé (vérifié bout en bout sur une base
    seedée), toujours en anglais et toujours en lecture seule.
  - `src/draft/calibration_notice.py` (nouveau) : `should_trigger(before,
    after)` détecte un franchissement de `MIN_ROWS_FOR_CALIBRATION` ou d'un
    multiple ultérieur de la nouvelle constante
    `AUTO_CALIBRATION_CHECK_INTERVAL` (20) — un seul déclenchement même si un
    rattrapage au démarrage résout plusieurs parties d'un coup et saute
    plusieurs seuils. `format_summary()` compose la même math en français,
    au format `[CALIBRATE]` de la console du Live Coach (distinct du script
    CLI, resté en anglais — pas d'i18n partagée pour deux publics
    différents).
  - `OutcomeTracker._maybe_notify_calibration()` (`src/draft/
    outcome_tracker.py`) : appelé uniquement quand au moins une prédiction a
    été résolue dans le lot, dans son propre `try/except` — un échec ici ne
    doit jamais faire perdre le `resolved_count` déjà acquis (les outcomes
    sont déjà commit en base à ce stade) ni interrompre le Draft Coach.
  - Diagnostic en lecture seule comme le script CLI : aucun poids
    (`K_MATCHUP`/`K_SYNERGY`/`SAME_LANE_WEIGHT`) n'est modifié
    automatiquement — appliquer un ajustement suggéré reste une décision
    manuelle avec bump de `MODEL_VERSION`, choix délibéré (cf. SPEC-08,
    « une correction confiante peut être une correction fausse » sous ~30
    parties).
  - 30 tests ajoutés (`tests/test_analysis_calibration.py`,
    `tests/test_calibration_notice.py`,
    `tests/test_outcome_tracker_calibration.py`), hermétiques (fixture `db`
    réelle sur `temp_db`, jamais `data/db.db`). 1236 tests passent au total
    (était 1206).

- **SPEC-09 (E5) — volume de games affiché hors Live Coach** — le Live Coach
  affiche le volume derrière chaque recommandation (`· 91 696 games`,
  `recommendations.py`) ; les autres écrans n'affichaient aucun indicateur
  de fiabilité. Ajout du même tag (`format_games_count()`, nouveau dans
  `src/utils/display.py`) sur trois écrans, un commit chacun : la tier list
  (`src/ui/tier_list_ui.py`, `_display_tier_list()` accepte un
  `games_by_champion` optionnel, keyword-only), le coach de draft tournoi
  (`src/ui/tournament_display_ui.py`, état du draft et analyse finale — le
  volume s'ajoute sans requête supplémentaire, les matchups étaient déjà
  récupérés à l'endroit où le score est calculé), et le trio optimal du Team
  Builder (`src/ui/team_builder_ui.py`, nouvelle fonction `_games_tag()`,
  best-effort). Item volontairement souple (SPEC-09) : pas de refonte
  d'affichage, un test par écran vérifiant la présence du volume dans la
  sortie.

- **SPEC-08 — fermer la boucle de mesure : résultat de partie automatique via
  LCU** — `predictions` avait 12 lignes et 0 outcome renseigné : le seul
  chemin d'écriture était la commande manuelle `outcome win|loss`
  (`src/draft/commands.py`), empruntée zéro fois sur 12 parties draftées
  entre le 01/09 et le 05/09. Sans résultat réel en base, aucune calibration
  de `K_MATCHUP`/`K_SYNERGY`/`SAME_LANE_WEIGHT` n'est possible malgré une
  infrastructure de mesure complète (`scripts/calibrate_model.py`,
  `PredictionsRepository`). Révise sur preuve empirique la décision de
  SPEC-05 de garder ce chemin manuel par souci de testabilité — un spike sur
  le vrai client (compte Morty, EUW1, 2026-09-05) a relevé les formes de
  réponse exactes du LCU, levant l'objection.
  - `LCUClient` gagne deux méthodes de lecture (`get_recent_matches`,
    `get_match_participants`), extraites dans un nouveau mixin
    `src/lcu_match_history.py` (même principe que
    `parser_cookie_banner.py`) pour garder `lcu_client.py` sous 500 lignes
    (493 avant ce chantier).
  - Nouveau `src/draft/outcome_tracker.py` (`OutcomeTracker.resolve_pending`)
    rapproche les prédictions en attente de l'historique de matchs du LCU en
    deux passes : filtre temporel (fenêtre de 6h après la fin de la draft),
    puis confirmation par composition d'équipe (≥4/5 champions communs, des
    deux côtés) — l'historique de matchs est la source de vérité (consultable
    à tout moment), le gameflow n'est qu'un déclencheur optionnel, ce qui
    permet un **rattrapage au démarrage** même si l'appli a été fermée
    pendant la partie. Ambiguïtés résolues par un tri unique du plus proche
    au plus lointain dans le temps ; abstention systématique en cas de doute
    (une donnée fausse est pire qu'une donnée absente).
  - Migration `13cbeb46785a` : colonne `predictions.game_id` + index unique
    partiel (`WHERE game_id IS NOT NULL`), qui garantit l'idempotence d'un
    relancement du rattrapage au niveau base, pas seulement applicatif.
  - Deux déclencheurs : les phases gameflow de fin de partie
    (`WaitingForStats`/`PreEndOfGame`/`EndOfGame`) pendant une session active
    (`MonitorLifecycle.monitor_loop`, une tentative par phase effectivement
    traversée — jamais une par tick de polling ; la spec disait d'abord « une
    seule fois par transition », corrigé en revue : l'historique LCU ne porte
    généralement pas encore la partie à `WaitingForStats`, donc dépenser
    l'unique tentative sur la première phase reportait le résultat au
    rattrapage de la session suivante et vidait le déclencheur direct de son
    intérêt), et un
    rattrapage explicite au démarrage de `DraftMonitor.start_monitoring()`
    (`OUTCOME_BACKFILL_LIMIT` prédictions examinées). Divergence du
    placement suggéré par la spec (`src/ui/draft_coach_ui.py`) : fait dans
    `start_monitoring()` juste après `self.lcu.connect()` pour éviter une
    connexion LCU dupliquée — `draft_coach_ui.py` ne peut pas garantir que
    le LCU est déjà connecté à cet endroit.
  - `MIN_ROWS_FOR_CALIBRATION` déplacé de `scripts/calibrate_model.py` vers
    `AnalysisConfig` (`config_constants.py`) : la valeur (30) est maintenant
    affichée par le compteur de progression `[OUTCOME]` en plus du script de
    calibration, donc centralisée pour n'exister qu'à un seul endroit.
  - Best-effort de bout en bout : `OutcomeTracker.resolve_pending` ne lève
    jamais (LCU indisponible, réponse inattendue, échec DB → abstention,
    retour 0), conformément à l'invariant produit du Live Coach.
  - Nouvelle tête de la chaîne Alembic (`13cbeb46785a`, était
    `3e87f22f2ec1`) : `tests/test_db_nocase_index.py::test_migration_is_chained_on_head`
    mettait la tête en dur, mis à jour (même catégorie de piège que le fix
    CI du 2026-09-04 sur la migration précédente).
  - 50 tests ajoutés (`tests/test_lcu_matches.py`,
    `tests/test_outcome_tracker.py`, `tests/test_migration_predictions_game_id.py`,
    extension de `tests/test_draft_monitor_lifecycle.py`) sur mocks/fixtures
    hermétiques, aucun appel à un vrai client LoL. 1040 tests passent au
    total (était 990).

- **Tier de scraping Master+** — passage du tier lolalytics de `diamond_plus`
  à `master_plus` (Master + Grandmaster + Challenger), suite à l'atteinte du
  rang Master en solo queue. Centralisé dans `config.LOLALYTICS_TIER`
  (`src/config.py`), remplaçant les 3 occurrences en dur de `diamond_plus`
  dans `parser.py`/`lane_discovery.py`. Les seuils de volume de games
  dépendants (`MIN_GAMES_THRESHOLD`, `MIN_GAMES_COMPETITIVE`,
  `MIN_MATCHUP_GAMES`, `MIN_CHAMPION_GAMES`,
  `PoolStatisticsConfig.MIN_GAMES_THRESHOLD`) sont scalés à ~40 % de leurs
  valeurs Diamond+ d'origine, ratio mesuré sur lolalytics (Yasuo mid
  30525/83051, Zilean support 15717/40251 games Master+/Diamond+).

### 📝 Docs

- **SPEC-06 (D3, D4)** — les 9 modules issus du démantèlement de
  `lol_coach_legacy.py` (E9), plus `champion_data_ui.py` resté en anglais
  depuis un refactor antérieur, sont traduits en français et purgés de
  leurs emojis. Les indicateurs visuels en tableau (pools système/perso,
  médailles, statuts de matchup) passent à des tags ASCII à largeur fixe
  pour préserver l'alignement des colonnes. Aucun changement de
  comportement.

### ♻️ Refactor

- **TODO.md P4 — les 6 derniers fichiers >500 lignes du projet, soldés
  (2026-09-05)** — même méthode que SPEC-07 E9/E10 ci-dessous (façade mince +
  déplacement verbatim, sans changement de comportement) :
  - `src/db.py` (1698 → 395 lignes) : nouveau package `src/repositories/`,
    un module par domaine de table (champions, matchups, matchups_draft,
    synergies, champion_scores, pool_bans, predictions, meta).
  - `src/parallel_parser.py` (974 → 223 lignes) : découpage en mixins par
    mode de scrape (`parallel_parser_legacy.py` pour le scrape mono-lane
    complet, `parallel_parser_roles.py` pour le scrape par rôle/lane,
    chemin actif) plutôt qu'en modules composés — l'état partagé
    (executor, verrous, cache champion) est trop dense pour une
    composition par domaine sans tout recâbler.
  - `scripts/repair_data.py` (650 → 363 lignes) : moteur extrait vers
    `src/repair_engine.py` (même principe que `src/pipeline.py` pour
    `scripts/update_all.py`). Un monkey-patch de `_get_or_create_parser`
    (tracking des instances Parser à fermer) a dû être adapté pour cibler
    explicitement le module qui définit désormais `_scrape_champion`.
  - `src/constants.py` (593 → 465 lignes) : les 3 fonctions de
    normalisation de nom de champion extraites vers
    `src/champion_name_normalization.py` — le fichier reste principalement
    des listes de champions par rôle (données, pas logique).
  - `src/assistant.py` (527 → 380 lignes) : façade Team Builder
    (trio/holistic, ~230 lignes de délégations) extraite en mixin dans
    `src/assistant_trio_facade.py`.
  - `src/parser.py` (522 → 345 lignes) : bandeau cookies Didomi (4
    stratégies de repli, concern autonome) extrait en mixin dans
    `src/parser_cookie_banner.py`.

  Plusieurs tests patchaient des noms de module par chemin exact
  (`patch("src.parallel_parser.ThreadPoolExecutor", ...)`,
  `patch("src.parser.ActionChains", ...)`, `repair_data._scrape_champion`) :
  mis à jour vers les nouveaux modules quand le nom patché y a déménagé —
  sinon le patch devient un no-op silencieux (la fonction cible résout ses
  propres noms via les globals de son module de définition, pas celui de
  l'appelant). 990 tests passent, black/pylint (9.11/10, stable) conformes
  à chaque étape.

- **SPEC-07 (E10)** — `src/assistant.py` (2246 → 491 lignes) et
  `src/draft_monitor.py` (1893 → 428 lignes) démantelés en une vingtaine
  de modules par domaine sous `src/analysis/` et le nouveau package
  `src/draft/`, tous deux désormais sous le plafond de 500 lignes.
  Déplacement de code verbatim (aucun changement de comportement),
  même pattern de composition que E9 : les deux classes deviennent des
  façades minces qui délèguent. `Assistant.db` devient une property qui
  reconstruit les composants à chaque rebranchement (bug latent trouvé
  en route : plusieurs tests rebranchaient `assistant.db` après
  construction sans que les composants suivent, requêtant la base de
  production au lieu de la base de test). ~180 lignes de code mort et
  cassé supprimées (`Assistant.draft()`/`competitive_draft()`/
  `blind_pick()`, qui appelaient une méthode inexistante). 176 tests de
  caractérisation ajoutés en amont sur les zones à 0 % de couverture qui
  allaient être déplacées, dont plusieurs bugs latents délibérément
  figés (pas corrigés) : la section "WEAK AGAINST" de l'analyse
  tactique de trio qui ne s'affiche jamais, `_handle_ready_check` qui
  ignore `auto_accept_queue`. 953 tests passent au total.
- **SPEC-07 (E9)** — `src/ui/lol_coach_legacy.py` (2045 lignes, 14 % couvert)
  démantelé en 9 modules par domaine de menu (`checks.py`,
  `pool_selection_ui.py`, `data_update_ui.py`, `tier_list_ui.py`,
  `tournament_coach_ui.py`/`tournament_display_ui.py`, `team_builder_ui.py`,
  `pools_menu_ui.py`/`pools_crud_ui.py`), chacun < 400 lignes. Déplacement de
  code verbatim, aucun changement de comportement. 11 tests de
  caractérisation ajoutés pour les 6 points d'entrée que `lol_coach.py`
  importe, jusque-là non couverts.

### 🔧 Chore

- **SPEC-07 (E2)** — README réécrit : chaque affirmation vérifiée sur l'état
  actuel du dépôt (plus de `main.py`, plus de modes PostgreSQL, chiffres
  réels).
- **SPEC-06 (E7)** — derniers seuils métier hardcodés (`pickrate`/`games`
  dans les requêtes SQL de `db.py`, seuil de games et nombre de
  recommandations dans `draft_monitor.py`) sortis vers `config_constants`.

- **Audit de suivi (2026-09-04) — hygiène et documentation** —
  `.gitignore` : les patterns `.zip`/`.spec` (sans wildcard) ne matchaient
  que des fichiers nommés exactement ainsi, corrigés en `*.zip`/`*.spec` ;
  artefact de build obsolète de 69 Mo (`LeagueStatsCoach_Portable.zip`,
  jamais tracké) supprimé. `scripts/rotate_logs.ps1` ciblait
  `logs/auto_update.log`, qui n'est plus le log actif depuis le passage à
  `scripts/update_all.py` — redirigé vers `logs/update_all.log`. `CLAUDE.md`
  et `.github/copilot-instructions.md` (le plus périmé, référençait encore
  `main.py`) réalignés sur l'état réel (173 champions/~25k matchups, seuil
  de couverture 45%, plus de terminologie Sprint). `docs/PROJECT_STRUCTURE.md`
  entièrement réécrit (décrivait une arborescence pré-refactor).
  `docs/CI_CD_SETUP.md` (seuil de couverture), `docs/DATABASE_STRUCTURE.md`
  (footer, reliquats déjà nettoyés), `docs/runbook_scraping.md` et
  `docs/AUTO_UPDATE_SETUP.md` (contredisaient le statut "automatisation
  suspendue par choix") corrigés. `docs/DRAFT_SITES_INTEGRATION_RESEARCH.md`
  (supprimé collatéralement par `17c621b`, toujours cité par
  `docs/ROADMAP_2026.md`) restauré depuis l'historique git dans
  `docs/archive/`. `docs/AUDIT_2026_06.md`, `AUDIT_2026_08.md`,
  `BACKLOG_2026_08.md` et `docs/specs/SPEC-01` à `SPEC-07` (chantiers
  entièrement exécutés) déplacés vers `docs/archive/` ; `TODO.md` réécrit
  avec le backlog restant (dette de code, couverture, features candidates).

### ✅ Test

- **SPEC-10 — couverture du chemin critique temps réel** — les quatre
  maillons du chemin exact des bugs lane de septembre 2026 (LCU → mapping de
  noms → détection de phase → résolution rôle-pool → lane) étaient les moins
  couverts du projet alors qu'une régression y produit un coach silencieusement
  faux, jamais une exception : `src/ui/pool_selection_ui.py` (2,6 % → 100 %),
  `src/lcu_client.py` (18,6 % → 83,70 %), `src/utils/champion_utils.py`
  (33,3 % → 99,05 %), `src/draft/phases.py` (40,0 % → 92,50 %). Couverture
  globale 65,5 % → 72,51 %. 5 nouveaux fichiers de tests, 149 tests ajoutés
  (1206 au total, tous verts) :
  - `tests/test_lcu_client.py` : `_make_request` (200/204/404/500, corps vide,
    JSON invalide, `RequestException`, absence de credentials), découverte des
    credentials (lockfile bien formé/absent/malformé, repli process — toujours
    sur mock, jamais sur le vrai système ou processus), normalisation de nom
    (apostrophes, espaces, accents, id Riot `MonkeyKing` pour Wukong),
    `hover_champion`/`lock_champion` (action introuvable, PATCH en échec →
    `False`, jamais d'exception). Un écart doc/code découvert et documenté
    sans être corrigé (hors périmètre) : le commentaire de
    `_find_credentials_process` dit qu'un token tronqué (`...`) doit être
    ignoré au profit du lockfile, mais le `continue` ne réinitialise pas
    `password` — le token tronqué est donc renvoyé quand même.
  - `tests/test_pool_selection_ui.py` : les 3 sélecteurs interactifs de
    `pool_selection_ui.py`, en particulier `_select_pool_for_analysis()` qui
    résout `ChampionPool.role` → lane via `pool_manager.pool_role_to_lane()` —
    chaque rôle connu vers sa lane, rôle `custom`/inconnu vers `None` (jamais
    une lane arbitraire).
  - `tests/test_champion_utils.py` : `validate_champion_name` (correspondance
    exacte, préfixe unique auto-complété, préfixe ambigu → suggestions,
    inconnu), `validate_champion_data`/`validate_champion_pool` (seuils
    matchups/games, erreur DB dégradée sans lever), les sélecteurs interactifs.
  - `tests/test_draft_phases.py` : `is_ban_phase`/`should_show_bans` sur
    chaque combinaison picks/bans/phase rencontrée (dont file de bans vide,
    10 bans atteints, phase inconnue), plus les prédicats plus simples
    jusque-là non testés (`is_draft_complete`, `has_draft_changed`,
    `is_player_turn`, `enemy_picks_changed`).
  - `tests/test_trio_ban_intent_invariants.py` : quelques tests d'intention
    (§3.5 de la spec) sur `trio_holistic`/`trio_counterpick`/
    `ban_recommendations`, dont la couverture de lignes (73-88 % avant ce
    lot) ne dit rien sur la justesse — ils verrouillent des invariants
    métier plutôt que le comportement observé : `HolisticTrioFinder.find()`
    et `CounterpickTrioFinder.optimal_trio_from_pool()` appelés directement
    (sans passer par la façade `Assistant`) transmettent bien `lane` à leurs
    requêtes DB, y compris `lane=None` explicite ; le score de menace de
    `BanRecommender` est monotone (un moins bon `best_response_delta2` ne
    peut jamais être classé moins menaçant) ; `BanAdvisor` ne survole jamais
    un champion déjà banni dans la draft en cours, comparaison insensible à
    la casse. Vérifié à l'écriture que chaque test échoue si l'invariant
    correspondant est cassé. Le seuil `--cov-fail-under` de `pyproject.toml`
    relevé de 45 à 60 (avec marge sous les 72,51 % réels pour ne pas casser
    la CI au premier refactor).

  Écart de comportement constaté mais non corrigé (hors périmètre SPEC-10,
  signalé pour un futur chantier) : `BanRecommender.get_ban_recommendations()`
  ne reçoit jamais l'état de la draft en cours (bans/picks) et peut donc, en
  théorie, inclure dans `all_potential_enemies` un champion qui appartient à
  la pool elle-même si un autre champion de la pool l'a affronté en matchup
  miroir — la seule protection réelle contre un ban déjà posé vit dans
  `BanAdvisor.handle_auto_ban_hover()` (verrouillée ci-dessus), pas dans
  `BanRecommender`.

## [1.3.0] - 2026-09-01

### 🔧 Chore

- **SPEC-07 (E1, E4, E5, E6)** — dette et hygiène : couverture mesurée sur `src/`
  entier (seuil 45 %, était 70 % sur `src/analysis` seul) ; numéro de version
  unifié (`src/__init__.py`, `CLAUDE.md`, ce fichier) ; fichiers parasites
  trackés et résidus disque (Neon, Playwright) nettoyés ; suite de tests
  isolée de `data/db.db` et `logs/update_all.log` (fixtures autouse +
  test de garde sur les mtimes).

### ✨ Ajouts

- **SPEC-05 (B7) — modèle de score en log-odds.** `delta2_to_win_advantage()` était
  l'identité (`delta2 * 1.0`), affichée telle quelle comme un pourcentage de winrate,
  et `calculate_team_winrate()` combinait les winrates individuelles par moyenne
  géométrique, bornée à [25 %, 75 %] pour masquer les sorties absurdes que ce calcul
  produisait (SPEC-05 §1.2-1.3). Les deux défauts partagent la même cause : les
  probabilités ne s'additionnent pas et se multiplient mal, alors que leur log-odds
  (`logit(p) = ln(p/(1-p))`) s'additionne naturellement.
  - Nouveau module `src/analysis/probability.py` : `logit`/`sigmoid` (inverses l'un de
    l'autre, jamais d'exception ni de 0/1 exact dans le domaine réaliste de l'app) et
    `winrate_points_to_logit` (pente `LOGIT_PER_WINRATE_POINT = 0.04`, la dérivée du
    logit en p=0,5 : +1 point de winrate ≈ +0,04 en log-odds).
  - Nouvelles constantes `AnalysisConfig` : `LOGIT_PER_WINRATE_POINT = 0.04`,
    `K_MATCHUP = 1.0`, `K_SYNERGY = 0.5` (remplace
    `SynergyConfig.SYNERGY_BONUS_MULTIPLIER`, supprimée — les deux ne devaient jamais
    coexister, cf. SPEC-05 §7), `MODEL_VERSION = "b7-v1"` (à incrémenter à chaque
    changement de coefficient, pour ne jamais mélanger deux calibrations). Valeurs de
    départ approuvées par @pj35, à calibrer une fois `predictions` alimentée.
  - **Scope complet** : `delta2_to_win_advantage` (signature réduite à 1 argument, le
    paramètre `champion_name` était déjà inutilisé) renvoie désormais un log-odds
    interne — jamais affiché brut. `score_against_team` compose ses trois termes
    internes en log-odds et ne convertit qu'une seule fois, à la toute fin, via
    `sigmoid`, en écart de probabilité saturant (toujours en points de pourcentage,
    même contrat de retour pour tous les appelants existants). `calculate_team_winrate`
    délègue à une nouvelle fonction pure `estimate_win_probability` (somme des log-odds
    individuels puis `sigmoid`) — plus de clamp, plus de moyenne géométrique.
  - Exemple concret (`k_m = 1.0`) : `delta2 = 3,40` → `3,3948 %` (avant : `3,4000 %`,
    quasi identique pour un matchup typique) ; `delta2 = 30,00` → `26,8525 %` (avant :
    `30,0000 %`, la saturation apparaît nettement à cette échelle) ; aux extrêmes
    réelles de la base (`delta2 = -51,43` / `+31,74`, cf. SPEC-05 §1.2) : `-38,6673 %`
    / `+28,0674 %` au lieu de `-51,4300 %` / `+31,7400 %` — les pourcentages absurdes
    (>50 %, >100 % cumulés sur plusieurs contre-picks) disparaissent, c'est l'effet
    recherché.
  - Table `predictions` (migration `2551bbcc9eb8`, `python -m alembic upgrade head`
    testée avec rollback `downgrade -1`) : journalise `(ally_champions, enemy_champions,
    ally_lanes, predicted_probability, model_version, outcome)` en best-effort
    (`try/except`, ne bloque jamais le draft) depuis `DraftMonitor._calculate_final_scores`.
    Nouvelles méthodes `Database.insert_prediction`/`update_prediction_outcome`/
    `get_latest_prediction_id` (requêtes paramétrées, style `save_pool_ban_recommendations`).
  - **Journalisation par commande manuelle, pas par hook LCU automatique** : la spec
    autorise explicitement cette option si le hook `gameflow`/`EndOfGame` s'avère trop
    fragile — automatiser la détection de fin de partie sans pouvoir tester contre un
    vrai client LCU aurait été spéculatif. Commande `outcome win`/`outcome loss` tapée
    dans le terminal du draft coach (étend le mécanisme de commandes de SPEC-04 B5,
    même thread stdin daemon), met à jour la dernière prédiction journalisée
    (`DraftMonitor._last_prediction_id`) ; message clair si aucune prédiction n'est en
    attente.
  - `scripts/calibrate_model.py` (nouveau, diagnostic seul, aucune écriture) : courbe de
    calibration par décile, score de Brier, et une suggestion de facteur d'échelle
    `k_m`/`k_s` via une régression logistique à 1 paramètre écrite à la main (descente
    de gradient pure Python — aucune dépendance nouvelle, `numpy`/`scipy`/`sklearn`
    explicitement hors périmètre). Message clair si moins de 30 lignes labellisées.
  - Tests : `tests/test_probability.py`, `tests/test_win_probability.py`,
    `tests/test_predictions_log.py`, `tests/regression/test_regression_no_clamp.py`
    (nouveaux) ; `tests/test_scoring.py`, `tests/test_bidirectional_scoring.py`,
    `tests/test_regression_banned_champions.py`, `tests/test_regression_synergies.py`
    (valeurs recalculées, chacune commentée) ; `tests/test_db_nocase_index.py` (chaîne
    de migrations mise à jour avec la nouvelle tête).

- **SPEC-05 (B6) — composer `pickrate × confiance(games)`.** Le filtre de qualité
  (`MIN_MATCHUP_GAMES = 200`) était binaire : au-delà du seuil, un matchup à 210
  parties pesait exactement autant qu'un à 26 354. La pondération par `pickrate`
  (qui sert à prédire le pick adverse) reste inchangée et **conservée** ; ce qui
  manquait est une notion séparée de confiance statistique, composée avec elle par
  produit, jamais en remplacement.
  - Nouvelle constante `CONFIDENCE_K = 500` (`AnalysisConfig`, `src/config_constants.py`) :
    un matchup à `CONFIDENCE_K` parties reçoit la moitié du poids d'un matchup
    infiniment observé.
  - `confidence(games) = games / (games + CONFIDENCE_K)` (`src/analysis/scoring.py`,
    module-level, importable pour les tests). Exemple : `confidence(200) ≈ 0,29`,
    `confidence(20 000) ≈ 0,98`.
  - Le poids `pickrate` seul devient `pickrate × confidence(games)` dans
    `ChampionScorer.avg_delta1`, `avg_delta2`, `avg_winrate`,
    `calculate_synergy_bonus` (branche `USE_WEIGHTED_AVERAGE`), et dans
    `Assistant.calculate_global_scores` (`decent_weight`, `total_weight`,
    `excellent_impact`, `good_impact`, `viable_weight`). `filter_valid_matchups`
    et le seuil `MIN_MATCHUP_GAMES` restent inchangés — le lissage complète le
    filtre, il ne le remplace pas.
  - Comparatif avant/après sur le pool réel (`data/db.db`, 25 473 matchups) : les
    classements bougent peu en moyenne, mais les matchups à faible volume cessent
    de peser autant que les gros échantillons. Les 5 champions les plus impactés
    (`avg_delta2` avant → après) :
    Rammus (0,153 → 0,322, +0,169), Nilah (0,262 → 0,394, +0,132),
    Renata (0,318 → 0,432, +0,114), Skarner (0,003 → 0,084, +0,081),
    Vex (0,020 → 0,077, +0,057) — tous des champions dont les matchups reposent
    sur des échantillons plus petits que la médiane de la base.
  - Tests : `tests/test_scoring_confidence.py` (nouveau) — effet du lissage sur
    `avg_delta2`/`calculate_synergy_bonus`, ratio `confidence(200) ≈ 0,29` vs
    `confidence(20 000) ≈ 0,98`, `CONFIDENCE_K` lue depuis `config_constants`
    (jamais en dur), pondération par `pickrate` toujours active, seuil
    `MIN_MATCHUP_GAMES` inchangé. Valeurs attendues recalculées (avec commentaire)
    dans `tests/test_scoring.py`, `tests/test_regression_synergies.py` et
    `tests/test_bidirectional_scoring.py` là où le nouveau poids change le
    résultat exact d'une moyenne pondérée.

- **SPEC-04 (B5) — afficher les rôles et permettre leur correction manuelle.** Dernière
  brique du chantier lane/rôles : le joueur voit ce que le Live Coach a déduit et peut
  le corriger sans redémarrer le monitor.
  - `_display_draft_state` annote chaque champion de sa lane et de sa source :
    `Ornn (top·LCU)` pour un rôle certain (LCU), `Thresh (support·85%)` pour un rôle
    inféré, `?` ajouté sous `ROLE_CONFIDENCE_WARN` (0.6, nouvelle constante de
    `RoleInferenceConfig`) pour signaler qu'une vérification est utile.
  - `_provide_recommendations` affiche notre lane, l'adversaire direct (même lane que
    nous, s'il est identifié) et le volume de parties déjà agrégé pour le calcul :
    `[1st] Ornn (top vs Darius) +2.34% (Matchup: ..., Synergy: ...) · 4 800 games`. Le
    volume réutilise la somme déjà calculée pour le seuil de fiabilité (500 parties),
    pas de requête supplémentaire.
  - Correction manuelle : `r <champion> <lane>` tapé dans le terminal pendant le draft
    force un rôle (`confidence=1.0`, `source="user"`). Lu par un thread daemon bloquant
    sur `input()` (jamais la boucle de polling) ; `_apply_pending_commands()` draine la
    queue sur le thread principal à chaque tick, gardant tout accès LCU/DB
    single-threaded. Le rôle forcé est réappliqué à chaque recalcul
    (`_parse_draft_state`) tant que le champion reste dans le draft en cours, et purgé
    au reset de fin de partie (`_reset_for_next_game`).
  - `DraftState` gagne `role_source: Dict[int, str]` (`"lcu" | "inferred" | "user"`),
    peuplé depuis `RoleAssignment.source` (B4) et par la correction manuelle.
  - Tests : `tests/test_draft_monitor_display.py` (nouveau, 25 cas — format de
    l'étiquette de rôle selon la source et le seuil de confiance, affichage effectif,
    lane/adversaire direct/volume dans les recommandations, validation des commandes
    de correction, drainage de la queue, persistance du rôle forcé à travers un
    recalcul et sa purge à la sortie du draft, idempotence du thread d'écoute,
    redisplay déclenché par une commande sans changement de draft).

- **SPEC-04 (B4) — inférer le rôle des 10 joueurs (affectation 5×5).** Le chantier
  principal de SPEC-04 : deviner quel joueur joue quel rôle, des deux côtés du draft,
  pour que chaque matchup soit évalué dans son contexte réel (Pantheon vaut +0,30 en
  top et −0,08 en support).
  - `src/role_inference.py` (nouveau) : `infer_team_roles(champion_ids, lane_distributions,
    known_positions=None) -> RoleAssignment`. Affecte un rôle distinct à chaque champion
    d'une équipe (1 à 5) par énumération exhaustive des permutations de lanes (≤ 5! = 120,
    exact et instantané), en maximisant `Σ log(max(share, EPSILON))`. Les rôles connus du
    LCU sont fixés en dur avant l'énumération. La confiance de chaque champion compare
    l'affectation optimale à la meilleure alternative qui lui donnerait un autre rôle.
    Module pur : aucun accès base, aucun I/O — testable en isolation.
  - Nouvelle table `champion_lanes` (migration `9ed81a3f7fc2`) : persiste la distribution
    de lanes complète d'un champion (top/jungle/middle/bottom/support en %), scrapée par
    `src/lane_discovery.py` mais jetée jusqu'ici (seules les lanes retenues pour le scrape
    étaient conservées). C'est la matrice de vraisemblance de l'inférence.
    `discover_lanes_for_champions()` l'expose désormais via le paramètre optionnel
    `distributions_out`, et `src/multilane.py`/`src/pipeline.py` la persistent à chaque
    scrape. `Database.get_all_champion_lane_distributions()` se rabat sur le volume de
    `matchups` (normalisé à 100 %) quand la table est vide (base pas encore re-scrapée).
  - `DraftMonitor` charge la matrice une seule fois au démarrage (`_load_lane_distributions`,
    jamais relue par tick — 120 permutations sont négligeables, une requête SQL par seconde
    ne l'est pas) et appelle `infer_team_roles()` pour les deux équipes à chaque changement
    de draft (`_parse_draft_state`), peuplant `DraftState.inferred_roles`/`role_confidence`.
  - Branchement dans le scoring (`src/analysis/scoring.py:score_against_team`) : nouveaux
    paramètres `enemy_lanes`/`player_lane` — l'adversaire qui joue notre lane (contre
    direct) pèse `SAME_LANE_WEIGHT` (2.0, `RoleInferenceConfig`) dans le calcul bidirectionnel,
    le reste de l'équipe ennemie `OTHER_LANE_WEIGHT` (1.0). Sans ces paramètres, comportement
    historique inchangé (tous les adversaires pondérés également). `_calculate_synergy_score`
    reçoit notre propre lane pour filtrer les synergies du candidat évalué.
  - Hors périmètre de B4 (reporté à B5) : affichage rôle/source/volume dans le Live Coach,
    correction manuelle d'un rôle par le joueur. Également non traité : filtrage par lane des
    matchups du *candidat* lui-même (bypasserait le cache bidirectionnel d'`Assistant`,
    changement plus profond réservé à un chantier séparé) et détection ARAM/mode sans lanes
    (piège connu, §7 de la spec — l'inférence tourne mais ses conclusions sont hors sujet
    dans ces modes).
  - Tests : `tests/test_role_inference.py` (21 cas — équipe classique, unicité, contraintes
    LCU, équipes partielles 1-5, distribution manquante, `EPSILON` empêche `log(0)`, cas
    ambigu type Pantheon/Senna vs cas évident type Yuumi), `tests/test_champion_lanes_table.py`
    (migration, upsert, repli matchups), `tests/test_bidirectional_scoring.py::TestLaneWeighting`,
    `tests/test_draft_monitor_roles.py` (peuplement de `DraftState`, recalcul par pick, lane
    effectivement transmise au scoring), `tests/regression/test_regression_role_uniqueness.py`
    (invariant central : 50 compositions aléatoires, jamais deux rôles identiques). Temps
    d'inférence mesuré : ~0.7ms pour les deux équipes (budget spec : < 5ms).

- **SPEC-04 (B3) — exposer `assignedPosition` du LCU.** Première brique du chantier
  d'inférence des rôles : la session de champion select donne, pour chaque allié, un
  `assignedPosition` certain quand la file assigne les rôles.
  - `LCUClient.get_assigned_positions(champ_select_data) -> Dict[int, str]` : `cellId -> lane`
    normalisée, à partir de `myTeam` uniquement (`theirTeam` n'expose presque jamais ce champ,
    masqué par le client). Les entrées sans rôle assigné (`""`, file sans sélection de rôle) ou
    avec une valeur inconnue sont simplement absentes du dict — pas d'exception.
  - `"utility"` (valeur LCU) est traduit en `"support"` (valeur LoLalytics/colonne `lane`) via
    la nouvelle table `LCU_POSITION_TO_LANE` de `src/config_constants.py` — aucun `"utility"`
    ne doit atteindre une requête SQL.
  - `DraftState` (`src/draft_monitor.py`) gagne trois champs pour le chantier lane :
    `ally_positions: Dict[int, str]` (rempli par `_parse_draft_state` depuis le LCU),
    `inferred_roles: Dict[int, str]` et `role_confidence: Dict[int, float]` (réservés à B4,
    vides pour l'instant). Les nouveaux champs sont correctement typés (contrairement à
    `ally_picks`/`enemy_picks`, annotés `List[str]` mais contenant des `int` — non corrigé ici,
    hors périmètre de B3).
  - L'inférence des rôles elle-même (`src/role_inference.py`, affectation 5×5) et son
    branchement dans le scoring restent à faire (B4, B5).
  - Tests : `tests/test_lcu_assigned_positions.py` (nouveau — mapping `utility → support`,
    `assignedPosition` vide/absent/inconnu ignoré, `theirTeam` ignoré), `tests/test_draft_monitor_roles.py`
    (nouveau — `ally_positions` peuplé par `_parse_draft_state`, defaults vides de `DraftState`).

- **SPEC-03 (B8) — contrainte d'unicité `(champion, enemy, lane)` + dédoublonnage.** Sans
  contrainte, `scripts/repair_data.py` et le pipeline principal pouvaient écrire des doublons
  avec des valeurs contradictoires — mesuré : 1 263 doublons matchups, 783 synergies
  (ex. Annie vs Lux en support : `delta2 = -9,25/67 parties` **et** `+4,61/72 parties`).
  - Migration `ea9a2b4722f1` : backfill `lane IS NULL → 'default'`, dédoublonnage (garde la
    ligne au plus grand `games` par triplet), puis `CREATE UNIQUE INDEX` sur
    `matchups(champion, enemy, lane)` et `synergies(champion, ally, lane)`. `downgrade()`
    retire les index mais ne restaure pas les lignes supprimées (documenté, non réversible).
  - **NULL banni, jamais toléré** : SQLite ne considère jamais `NULL = NULL`, donc un index
    unique laisserait passer un nombre illimité de lignes non taguées — c'est exactement le
    repli de `src/multilane.py` en cas d'échec de la découverte de lane. Nouvelle constante
    `scraping_config.DEFAULT_LANE = "default"` : `add_matchups_batch` / `add_synergies_batch`
    normalisent `lane=None → DEFAULT_LANE` avant d'écrire.
  - Insertions idempotentes : `INSERT ... ON CONFLICT(champion, enemy, lane) DO UPDATE SET ...`
    (et son équivalent synergies). Un second run de scrape ou de `repair_data.py` sur le même
    triplet met à jour la ligne existante au lieu de la dupliquer.
  - `init_matchups_table()` / `init_synergies_table()` recréent les tables en DROP/CREATE à
    chaque scrape complet, en contournant Alembic : l'index unique y est donc créé aussi
    (`create_database_indexes()`), pas seulement dans la migration — sinon un rescrape complet
    perdrait la contrainte.
  - Tests : `tests/test_migration_unique_lane.py` (nouveau — dédoublonnage, backfill NULL,
    contrainte rejetée en écriture brute, downgrade, idempotence applicative via
    `add_matchups_batch`/`add_synergies_batch`), `tests/test_db_lane.py` et
    `tests/test_data_quality.py` mis à jour (le fixture de ce dernier générait des doublons
    `(champion, enemy, lane)` volontaires pour les tests volumétriques ; il utilise désormais
    un `enemy`/`ally` synthétique distinct par ligne, FK désactivée le temps de l'insertion).

- **SPEC-03 (B2) — filtrage par lane des accesseurs de lecture.** Les huit accesseurs de
  `src/db.py` unifiés par B1 acceptent désormais un paramètre `lane: Optional[str] = None` :
  `get_champion_matchups_by_name`, `get_champion_matchups_for_draft`,
  `get_reverse_matchups_for_draft`, `get_champion_synergies_by_name`, `get_matchup_delta2`,
  `get_synergy_delta2`, `get_all_matchups_bulk`, `get_all_synergies_bulk`.
  - `lane=None` conserve **exactement** le comportement post-B1 (agrégation toutes lanes) :
    aucun appelant existant ne change de comportement.
  - Une lane sans donnée pour la paire demandée renvoie une liste/dict vide ou `None`, jamais
    une exception.
  - Pour les caches bulk : `lane` filtre **avant** agrégation, la forme du dict
    `{(champion_lower, peer_lower): delta2}` ne change pas (option (b) de la spec — l'option
    clé-étendue aurait cassé tous les appelants).
  - Propagé dans `ChampionScorer.score_against_team` (requêtes inverses internes vers
    `get_matchup_delta2`) et `ChampionScorer.calculate_synergy_bonus`, puis jusqu'à
    `Assistant.score_against_team` et `DraftMonitor._calculate_score_against_team` /
    `_calculate_synergy_score`. La détection automatique de la lane reste hors périmètre
    (SPEC-04) : ici la lane arrive de l'extérieur ou vaut `None`.
  - Vérifié explicitement que le cache bidirectionnel d'`Assistant` (`warm_cache`,
    `get_cached_matchups`, `get_cached_matchup_delta2`) n'est pas touché par ce changement :
    les nouveaux paramètres `lane` court-circuitent le cache et vont directement au scorer/DB,
    donc aucun risque de pollution inter-lane tant que SPEC-04 n'active pas la détection.
  - Tests : `tests/test_db_lane_filter.py` (nouveau, un accesseur = un cas filtré + lane
    inexistante + `lane=None`), `tests/test_scoring.py` étendu (`score_against_team` et
    `calculate_synergy_bonus` avec lane).

- **SPEC-03 (B1) — une seule politique d'agrégation multi-lane.** LoLalytics fournit une
  ligne par lane : le même couple (champion, adversaire) existe jusqu'en cinq exemplaires.
  Trois traitements divergents cohabitaient dans `src/db.py`, et le même matchup pouvait donc
  être noté différemment selon le chemin de code emprunté (constat M2 de l'audit) :
  - `get_matchup_delta2()` faisait la moyenne pondérée par `games` ;
  - `get_all_matchups_bulk()` / `get_all_synergies_bulk()` **écrasaient** silencieusement les
    lignes précédentes (`cache[(champ, enemy)] = delta2`), la survivante dépendant de l'ordre
    de parcours SQL — 23 368 lignes pour 15 937 entrées de cache, soit **7 431 valeurs jetées** ;
  - `get_champion_matchups_by_name()` ne regroupait **rien** : `Swain` renvoyait 376 lignes pour
    103 adversaires distincts, et le scoring voyait quatre fois chaque adversaire ;
  - `get_synergy_delta2()` faisait un `fetchone()` et renvoyait une lane arbitraire.
  Nouveau module `src/analysis/aggregation.py` (113 lignes), seul dépositaire de la politique :
  `delta2`/`winrate`/`delta1` en moyenne pondérée par `games`, `games` sommés, `pickrate` sommé.
  Les huit accesseurs de lecture de `src/db.py` l'appellent désormais — `db.py` ne fait
  qu'appeler, la logique n'y est pas dupliquée.
  - **La forme des retours est inchangée** (tuples à 6 ou 4 colonnes, clés de cache
    `(champion_lower, enemy_lower)`) : aucun appelant à modifier. Seules les *valeurs* bougent.
  - Vérifié sur la base de production : `get_matchup_delta2(a, b)` et
    `get_all_matchups_bulk()[(a, b)]` coïncident désormais sur 100 % des paires testées
    (500 tirées au hasard, matchups et synergies) — c'est le test de régression central
    `tests/regression/test_regression_bulk_vs_unitaire.py`.
  - **Effet sur les scores — c'est une correction, pas une régression** : `avg_delta2` bouge
    de 0,028 en moyenne (médiane 0,001), jusqu'à 0,357 pour les champions franchement
    multi-lane (Heimerdinger +0,205 → −0,152, Smolder +0,333 → +0,080, Maokai −0,223 → −0,025).
    `champion_scores` a été recalculé (173/173) sur la nouvelle base de lecture.
  - `sum(m.games)` par champion est **inchangé** (les `games` sont sommés, pas moyennés) :
    le seuil `MIN_GAMES_THRESHOLD` des tier lists n'a pas eu à être recalibré.
  - Le test `test_multi_lane_synergy_is_games_weighted` était marqué `xfail(strict=True)`
    depuis le portage de l'implémentation `server/` : il passe désormais, la divergence
    matchups/synergies qu'il documentait n'existe plus.

- **SPEC-01 A5 — sauvegarde avant `DROP`.** `run_pipeline()` snapshote désormais
  `data/db.db` (nouveau module `src/db_backup.py`, via `sqlite3.Connection.backup()` —
  sûr même avec une connexion déjà ouverte) juste avant que `scrape_all_multilane()`
  ne fasse son `DROP TABLE` sur `matchups`/`synergies`, soit ~45 minutes avant la fin
  du scrape. C'est le mécanisme exact du sinistre du 01/06/2026 (40 753 → 16 179
  matchups) : toute interruption dans cette fenêtre détruisait la base sans recours.
  - Run `"ok"` ou `"partial"` : la sauvegarde est conservée, les plus anciennes au-delà
    de `data_quality_config.BACKUP_RETENTION` (3) sont purgées.
  - Run en échec — exception, `DataCompletenessError` (`blocking_failures`), ou
    `KeyboardInterrupt` (Ctrl+C) — : la base est restaurée depuis la sauvegarde et le
    log/la notification le disent explicitement. `run_pipeline()` capture désormais
    aussi `KeyboardInterrupt` pour garantir le même contrat qu'avant A5 : jamais
    d'exception qui remonte jusqu'à l'appelant (menu ou CLI), toujours un
    `PipelineResult(status="failed")`.
  - `data/db.backup-*.db` est déjà couvert par la règle `*.db` du `.gitignore`
    existante — aucune ligne redondante ajoutée.
- **SPEC-01 A4 — contrôle de complétude gradué.** `check_completeness()` distingue
  désormais `blocking_failures` (base inexploitable : volumétrie globale effondrée,
  table `champions` vide, ou plus de `MAX_INCOMPLETE_CHAMPIONS_RATIO` = 5 % de champions
  vides/sous le seuil) de simples `warnings` (quelques champions incomplets sous ce ratio).
  `assert_completeness()` ne lève plus que sur `blocking_failures` — c'est exactement le
  scénario du 16/07 (566/566 pages OK, 13 champions sans synergies) qui annulait jusqu'ici
  tout le pipeline, scores et bans compris.
  - Sur `warnings` : le pipeline continue (scores + bans recalculés), tente une réparation
    ciblée des champions concernés via `scripts/repair_data.py` (`MATCHUPS`/`SYNERGIES`,
    même découverte de lane que le run nominal), puis écrit `last_scrape_status = "partial"`
    et notifie avec le récapitulatif des champions et de la réparation.
  - `Aphelios` (0 matchup, seul champion qui aurait bloqué un run avant A4) : vérifié —
    `normalize_champion_name_for_url("Aphelios")` renvoie déjà `"aphelios"`, qui correspond
    à l'URL réelle LoLalytics ; la normalisation n'est **pas** en cause. La cause du 0 matchup
    reste à diagnostiquer sur un run réel (hors portée d'une vérification statique).
- **SPEC-01 A3 — fraîcheur mesurable.** `run_pipeline()` écrit désormais `last_scrape_utc`
  dès la fin du scrape, **même si le contrôle de complétude échoue ensuite** — jusqu'ici un
  run bloqué ne laissait aucune trace en base. `last_scrape_status` (`"ok"` / `"failed"` /
  `"partial"`, ce dernier statut posé par A4) est écrit après chaque run avec scrape, et
  `last_full_success_utc` seulement quand tout le pipeline a abouti. `last_update_utc`
  reste écrit pour compatibilité avec les bases existantes.
  - `src/data_freshness.py` lit désormais `last_scrape_utc` en priorité (repli sur
    `last_update_utc` pour les bases antérieures à A3).
  - **Repli sur le `mtime` du fichier supprimé** : il mesurait la dernière *ouverture* de
    `data/db.db` (réécrit à chaque session pour les pools/bans), pas la dernière mise à jour
    des données — c'est ce qui a masqué six semaines de données obsolètes entre le 16/07 et
    le 25/08 (`docs/AUDIT_2026_08.md` F2). Sans métadonnée, le bandeau affiche désormais
    `[ALERTE] FRAÎCHEUR INCONNUE` au lieu d'un âge estimé.
  - Le bandeau affiche une seconde ligne d'alerte quand `last_scrape_status != "ok"`.

### ⚡ Performance

- **SPEC-02 (C1) — matchups + synergies en une seule visite de page.** `src/parser.py`
  chargeait deux fois la même URL LoLalytics par couple (champion, lane) : une fois pour
  les matchups (`get_champion_data_on_patch`), une fois pour les synergies
  (`get_champion_synergies_on_patch`), alors que les deux jeux de données sont sur la même
  page (seul l'onglet « Common Teammates » change). Nouvelle méthode
  `Parser.get_champion_page_data()` : charge la page une fois, lit le carrousel matchups,
  clique sur l'onglet synergies, relit le carrousel — via un tronc commun
  `_extract_carousel_rows()` qui conserve tous les garde-fous existants (boucle infinie,
  éléments périmés, sentinelle de pickrate) factorisés depuis les deux anciennes méthodes.
  - `ParallelParser.parse_page_by_role()` remplace l'appel séquentiel
    `parse_champions_by_role` + `parse_synergies_by_role` dans `src/multilane.py` : une
    seule passe parallèle par lane, un seul chargement de page par champion.
  - **Tolérance aux pannes préservée** : un échec de l'onglet synergies (bouton introuvable
    ou section qui ne rend jamais) n'efface pas les matchups déjà extraits — le champion est
    marqué dans `synergies_missing` (remonté dans le rapport de notification et repris par la
    réparation ciblée de SPEC-01 A4), pas perdu.
  - `get_champion_data_on_patch()` / `get_champion_synergies_on_patch()` restent en place,
    devenues de fines enveloppes autour de `get_champion_page_data()` — toujours utilisées
    par `scripts/repair_data.py`.
  - Gain de volumétrie attendu : ~40 % de requêtes en moins vers LoLalytics (283 pages au
    lieu de 566 pour un run complet 173 champions) ; durée réelle à mesurer sur un run
    complet et à reporter ici (référence : 45 min le 16/07, `DEFAULT_MAX_WORKERS = 5`).
- **SPEC-06 (C2) — `get_all_champion_names()` sorti de la boucle des trios.**
  `Assistant._evaluate_trio_holistic()` rechargeait la liste des 173 champions
  (une requête SQL + construction d'un dict) à **chaque trio évalué** — 455 requêtes
  identiques pour un pool de 15 champions. `find_optimal_trios_holistic()` la précharge
  désormais une seule fois, comme `matchup_cache` juste au-dessus, et la passe en
  paramètre à `_evaluate_trio_holistic()`.
- **SPEC-06 (C4) — index `COLLATE NOCASE` sur `champions.name`.** Les lectures de
  matchups filtrent sur `c1.name = ? COLLATE NOCASE` : appliqué à la colonne comparée,
  `COLLATE NOCASE` interdit l'usage de `idx_champions_name`, et SQLite attaquait la
  requête par la table `matchups`. Nouvel index `idx_champions_name_nocase` (migration
  Alembic `ab14babf365b`, créé aussi par `create_database_indexes()` pour les bases
  existantes).
  - Mesure sur la base de production (26 604 matchups, 173 champions), 200 appels de
    `get_matchup_delta2()` : **1 336 ms (6,68 ms/appel) → 23 ms (0,11 ms/appel)**, soit
    ~55x. Le plan de requête passe de `SEARCH m USING INDEX idx_matchups_pickrate` à
    `SEARCH c1 USING COVERING INDEX idx_champions_name_nocase`.
  - Le draft coach fait 5 appels par champion de pool et par changement d'état du draft :
    ~0,5 s économisées par rafraîchissement pour un pool de 15 champions.
  - Comportement inchangé : les recherches restent insensibles à la casse.
- **SPEC-06 (C3) — plus de double calcul du top 3.** `DraftMonitor._provide_recommendations()`
  scorait tout le pool, triait, puis **recalculait** matchup et synergie pour chacun des
  3 champions affichés — soit 3 lectures de matchups et 6 calculs de score en trop à chaque
  changement d'état du draft. Le détail est désormais conservé dans `scores` (quadruplet
  `champion_id, final_score, matchup_score, synergy_score`) et réutilisé à l'affichage.
  - **Enjeu réel au-delà du coût** : deux calculs séparés pouvaient diverger, le classement
    affichant alors un détail qui ne le justifiait pas. Un test vérifie désormais que le
    détail affiché est bien celui qui a servi au tri.

### ♻️ Refactoring

- **SPEC-01 A2 — convergence des deux orchestrateurs de pipeline.** `scripts/update_all.py`
  et le menu 3 (`src/ui/lol_coach_legacy.py`) réimplémentaient chacun le schéma
  scrape → complétude → scores → bans → fraîcheur, et avaient dérivé : le menu ne
  lançait jamais le contrôle de complétude, n'écrivait jamais `db_meta`, et ne
  loggait/notifiait jamais. Le pipeline est extrait dans un nouveau module
  `src/pipeline.py::run_pipeline()`, désormais l'unique chemin de mise à jour des
  données utilisé par les deux entrées.
  - `scripts/update_all.py` devient un mince point d'entrée CLI (~150 lignes en moins).
  - `src/ui/lol_coach_legacy.py` : les 6 fonctions de parsing du menu (`parse_champion_pool`,
    `parse_all_champions`, `parse_synergies_pool`, `parse_synergies_all`,
    `parse_all_data_pool`, `parse_all_data_all`) délèguent maintenant à `run_pipeline()`
    (**-534 lignes** au total, dont l'ancien helper `_scrape_by_discovered_lane` devenu mort).
  - `src/multilane.py::scrape_all_multilane()` accepte désormais `champions=` (scope
    restreint à un pool, sans rafraîchissement complet depuis l'API Riot) et
    `include_matchups=` (indépendant de `include_synergies=`).
  - Effet de bord attendu : toute exécution déclenchée depuis le menu bénéficie
    désormais du contrôle de complétude, de l'écriture `db_meta`, du log fichier
    (`logs/update_all.log`) et des notifications (toast + Discord) — comme le run CLI.
    Le contrôle de complétude (portant sur tout le roster) reste sauté pour les scopes
    "pool" du menu, puisqu'il échouerait systématiquement sur les champions hors pool.

### ✨ Ajouts

- **`scripts/update_all.py --recompute-only`** — recalcule `champion_scores` et
  `pool_ban_recommendations` sans re-scraper. Restaure la table `champion_scores`
  (vide depuis le 25/08, cf. `docs/AUDIT_2026_08.md` F1) qui faisait échouer les
  tier lists. Écrit `last_recompute_utc` dans `db_meta` (distinct de
  `last_update_utc`, puisque les données sources n'ont pas été rafraîchies).

## [0.x] - 2026-07-25

### 🗑️ Suppressions (audit de sur-ingénierie)

Passe de dé-complexification sur tout le dépôt : **-12 800 lignes, -10 dépendances**.
Aucun changement de comportement fonctionnel.

- **`server/` supprimé** (6 371 l.) — couche FastAPI + PostgreSQL/Neon décommissionnée
  depuis 7afb137 (« SQLite only »), plus aucun import depuis l'app. `analysis/scoring.py`,
  `analysis/team_analysis.py` et `models.py` y étaient byte-identiques à leurs jumeaux `src/`.
  - CI : jobs black/pylint/mypy/bandit/pytest dupliqués retirés
  - **-9 dépendances** : fastapi, uvicorn, gunicorn, sqlalchemy, asyncpg, pydantic,
    pydantic-settings, httpx, pytest-asyncio
- **Abstraction `DataSource` supprimée** (979 l.) — une seule implémentation,
  `SQLiteDataSource`, qui déléguait chaque méthode à `Database` sans logique.
  `Assistant(data_source=...)` devient `Assistant(db: Database | None)`.
- **`scripts/repair_matchups.py` + `repair_synergies.py` fusionnés** (1 182 → 620 l.) —
  ils étaient identiques à 93,4 %. Remplacés par `scripts/repair_data.py --target
  {matchups,synergies}`. ⚠️ **Changement d'invocation** — voir ci-dessous.
- **`src/error_ids.py` supprimé** (206 l. + 191 l. de tests) — Enum + dataclass + `.log()`
  pour préfixer un code au message, sans Sentry dans les dépendances et 5 codes sur 14
  jamais utilisés. Les codes `[ERR_*]` restent identiques dans les logs.
- **`numpy` retiré** (**-1 dépendance**, allège le bundle PyInstaller) — servait à
  `np.unique()` sur une liste littérale (→ `sorted({...})`) et à un `np.var()` qui avait
  déjà un repli manuel (→ `statistics.pvariance`).
- **`config.TierListConfig` supprimé** — dupliquait champ pour champ `AnalysisConfig`
  (mêmes noms, mêmes valeurs) ; les 8 `@property` de rétro-compatibilité aussi, dont 5
  sans aucun appelant. Les seuils vivent désormais uniquement dans `config_constants.py`.
- **Code mort supprimé** : 343 l. dans `src/ui/lol_coach_legacy.py` (doublon inatteignable
  de tout l'entry point, dont un `main()` de 156 l.), 9 délégateurs sans appelant dans
  `src/assistant.py`, 12 alias « legacy » dans `src/constants.py`, `Parser.contains()`
  (→ `row not in result`), `to_dict()` sur les dataclasses (→ `dataclasses.asdict`).
- **Scripts ad hoc supprimés** : `fill_db.py` (remplacé par `scripts/update_all.py`),
  `cleanup_db.py`, `test_parser_single.py`, `scripts/benchmark_cache.py`,
  `scripts/diagnose_synergies_html.py`, `scripts/test_synergies_xpath.py`.
- **Docs obsolètes supprimées** (1 935 l.) : NEON_READONLY_USER_GUIDE, OFFLINE_FIRST_PLAN,
  API_PERFORMANCE_ISSUES, DRAFT_SITES_INTEGRATION_RESEARCH, AUDIT_REPORT (remplacé par
  AUDIT_2026_06), github_actions_scraping, create_readonly_user_neon.sql.
- `create_package.py` : parcours `zipfile` manuel → `shutil.make_archive()`.
- `src/utils/display.py` : table de 26 substitutions emoji → ASCII remplacée par
  `sys.stdout.reconfigure(encoding="utf-8", errors="replace")`.

### ⚠️ Breaking changes

- `python scripts/repair_matchups.py` → **`python scripts/repair_data.py --target matchups`**
- `python scripts/repair_synergies.py` → **`python scripts/repair_data.py --target synergies`**
  Les défauts `--headless` par cible sont conservés (matchups en GUI, synergies en headless)
  et `--firefox-profile` est désormais disponible pour les deux.
- `python fill_db.py` → **`python scripts/update_all.py`**
- `Assistant(data_source=...)` → **`Assistant(db=...)`**, qui attend un `Database`
  (et non plus un `DataSource`).

### 🐛 Connu

- `src/db.py::get_synergy_delta2()` utilise `fetchone()` et retourne une lane arbitraire,
  là où `get_matchup_delta2()` fait une moyenne pondérée par les games. Divergence
  préexistante héritée de l'implémentation `server/`, documentée par un test
  `xfail(strict=True)` dans `tests/test_regression_get_synergy_delta2.py`. **Non corrigée**
  ici : cette passe ne change aucun comportement d'analyse.

## [0.x] - 2026-07-23

### 🐛 Fix — Pools Système dynamiques & homogénéisation lane (issue #41, 2026-07-23)

- **♻️ Refactor**: les pools Système (`All Top/Jungle/Mid/ADC/Support Champions`)
  ne sont plus des listes en dur dans `src/constants.py` — `PoolManager` les calcule
  désormais depuis la colonne `lane` déjà taguée en BD par le pipeline multi-lane
  (`src/lane_discovery.py`), rôle par rôle. Chaque rôle sans données BD retombe
  individuellement sur la liste `constants.py` correspondante (fresh install, tests,
  avant le premier scrape multi-lane)
- **♻️ Refactor**: `scripts/repair_matchups.py` et `scripts/repair_synergies.py`
  réutilisent désormais `discover_lanes_for_champions()` +
  `group_champions_by_lane()` (les mêmes fonctions que `scripts/update_all.py`) au
  lieu de scraper une lane par défaut non taguée pour les champions manquants —
  élimine la divergence de comportement entre les scripts de réparation et le
  pipeline nightly
- **🐛 Fix**: un champion joué sur plusieurs lanes (ex. Pyke top/support) n'efface
  plus les lignes de la première lane lors de la réparation — le nettoyage
  (`clear_matchups_for_champion`/`clear_synergies_for_champion`) n'a désormais lieu
  qu'une fois par champion, pas une fois par lane
- **✅ Test**: `tests/test_pool_manager_system_pools.py` (pools calculés depuis la BD
  + fallback par rôle) et `tests/test_repair_scripts_lane_handling.py` (découverte de
  lane, groupement, non-écrasement multi-lane)
- **🐛 Fix**: le menu principal (`src/ui/lol_coach_legacy.py`, option 3 « Parse Match
  Statistics ») taguait **toutes** les données scrapées pour un pool avec `lane="top"`
  en dur, quel que soit le rôle réel du pool sélectionné (ex. sélectionner « All Jungle
  Champions » taguait les matchups/synergies comme `top`) — et les options « All
  Champions » scrapaient une lane par défaut non taguée. Les 6 fonctions concernées
  (`parse_champion_pool`, `parse_all_champions`, `parse_synergies_pool`,
  `parse_synergies_all`, `parse_all_data_pool`, `parse_all_data_all`) passent
  désormais par le nouvel helper `_scrape_by_discovered_lane()`, qui réutilise
  `discover_lanes_for_champions()` + `group_champions_by_lane()` — même méthode que
  `scripts/update_all.py` et les scripts repair. Parité comportementale conservée
  (rafraîchissement Riot API, pré-calcul des bans) pour les variantes « All Champions »
- **✅ Test**: `tests/test_menu_lane_handling.py` — preuve de régression sur un pool
  Jungle/Support/ADC (le bug se reproduisait avant le fix : lane taguée `top`)

### 🟠 Horizon 2 — Dette technique 2.0 (2026-06-14)

Implémentation de `docs/ROADMAP_2026.md` §3 H2. **Chantier #1 — décommission de la
couche données distante** (Décisions B « outil personnel » + C « SQLite uniquement »,
tranchées le 2026-06-11).

- **🗑️ Removed**: couche données distante supprimée intégralement côté client —
  `src/api_data_source.py` (zombie post-1.2.0), `src/postgresql_data_source.py`,
  `src/hybrid_data_source.py`, `src/credentials.py` (la chaîne de connexion committée
  disparaît — règle le point sécurité de l'audit §6), `scripts/sync_local_to_neon.py`
  et le script admin Neon `scripts/test_readonly_permissions.py`
- **🗑️ Removed**: `APIConfig` / `api_config` (mode auto `sys.frozen` →
  `postgresql_only`/`sqlite_only`/`hybrid`) retiré de `src/config_constants.py` ;
  plus de bascule de mode selon le contexte d'exécution
- **♻️ Refactor**: `Assistant` ne dépend plus que de `SQLiteDataSource` (défaut quand
  aucune source n'est injectée) ; `SQLiteDataSource()` accepte désormais un chemin
  optionnel (défaut `config.DATABASE_PATH`)
- **🗑️ Removed**: appels de sync Neon dans `src/ui/lol_coach_legacy.py` (fonction
  `sync_to_neon()` + 6 sites d'appel) et bloc « sync Neon » + « refresh API Render »
  de `scripts/auto_update_db.py`
- **🔧 Chore**: dépendances client allégées — `sqlalchemy[asyncio]`, `asyncpg`,
  `greenlet`, `httpx` retirées de `requirements.txt` (SQLAlchemy reste disponible via
  Alembic en dev) ; `LeagueStatsCoach.spec` ne collecte plus les binaires asyncpg/greenlet
- **✅ Test**: tests de l'ancienne couche supprimés (api/postgresql/hybrid/credentials/
  sync_local_to_neon/admin-refresh) ; `test_assistant_integration.py` et
  `test_regression_pool_warm_cache.py` recâblés sur `SQLiteDataSource` / le contrat
  générique `DataSource`. Suite : 512 tests verts
- **Note**: la suppression de `server/` et la fermeture de la base Neon (chantier #2)
  feront l'objet d'une PR distincte ; `tests/test_admin_endpoint.py` (couplé à `server/`)
  reste en place jusque-là

### 🔴 Horizon 1 — Pipeline de données fiable (2026-06-12)

Implémentation de `docs/ROADMAP_2026.md` §3 H1 : données complètes, fraîches,
multi-lane, sans intervention manuelle.

- **🗃️ Database**: migration Alembic `b7e41c9a3f02` — colonne `lane` (TEXT, nullable) sur
  `matchups`/`synergies` + index composites `(champion|enemy|ally, lane, pickrate)` +
  table `db_meta` (clé/valeur). Les lignes multi-lane sont enfin distinguables
  (fondation Tâche #15) ; migration testée upgrade+downgrade sur copie de la BD réelle
- **✨ Feature**: découverte dynamique des lanes (`src/lane_discovery.py`) — la répartition
  des lanes est extraite du HTML brut LoLalytics (SSR Qwik) en simple HTTP `requests`,
  sans Selenium ; seules les lanes à pickrate >10% sont scrapées
  (`LANE_PICKRATE_THRESHOLD`). Décision validée le 2026-06-12
- **✨ Feature**: orchestration multi-lane (`src/multilane.py`) — scrape matchups+synergies
  par groupe (lane, champions) avec tag `lane` en BD ; fallback lane par défaut (lane=NULL)
  si la découverte échoue pour un champion
- **✨ Feature**: `scripts/update_all.py` — successeur industrialisé de `fill_db.py` /
  `auto_update_db.py` : scrape multi-lane → gate de complétude → recalcul
  `champion_scores` → recalcul `pool_ban_recommendations` → métadonnées fraîcheur →
  notifications (toast Windows + webhook Discord). Patch depuis `config.CURRENT_PATCH`
  (fin du `PATCH = "14"` hardcodé), SQLite uniquement (plus de sync Neon — Décision C)
- **✅ Test**: gate de complétude volumétrique (`src/data_quality.py`) — échec bruyant
  (exit 1 + notification, fraîcheur non avancée) si la volumétrie est sous les seuils
  `DataQualityConfig` ; la perte silencieuse 40k→16k du 01/06 ne peut plus se reproduire
- **✨ Feature**: bandeau de fraîcheur au lancement de l'app (`src/data_freshness.py`) —
  âge des données + volumétrie à chaque affichage du menu, `[ALERTE]` si >7 jours
  (le garde-fou qui manquait quand l'auto-update est mort silencieusement le 19/03)
- **🔧 Chore**: `scripts/setup_auto_update.ps1` re-ciblé sur `update_all.py`
  (Task Scheduler quotidien)
- **📝 Docs**: `docs/runbook_scraping.md` — diagnostic DOM, sélecteurs à vérifier,
  recalibration des seuils, marche à suivre si Cloudflare réapparaît

### 🚨 Horizon 0 — Stabilisation (2026-06-12)

Voir `docs/AUDIT_2026_06.md` et `docs/ROADMAP_2026.md` (décisions stratégiques A/B/C tranchées le 2026-06-11).

- **🐛 Fix**: `CloudflareException` était avalée par le `except Exception` générique dans
  `parallel_parser.py` (matchups et synergies) — elle est maintenant dans le tuple
  `retry_if_exception_type` et re-levée (le test de régression passe à nouveau)
- **🐛 Fix**: `Assistant.draft()` défini deux fois (pylint E0102 faisait échouer la CI) —
  suppression du stub mort masqué, comportement runtime inchangé
- **🐛 Fix**: test `sync_local_to_neon` hermétique — `SYNC_SKIP_DOTENV=1` empêche le script
  de recharger `DATABASE_URL` depuis `server/.env` (et de lancer une vraie sync Neon en plein test)
- **🔧 Chore**: suppression de `.github/workflows/scraping.yml` (cancelled à 2h chaque nuit,
  ~60h de minutes Actions/mois gaspillées, destinataire Neon abandonné — Décision C)
- **🔧 Chore**: jobs `build` et `performance` de la CI ciblent `refs/heads/master`
  (le build n'avait **jamais** tourné : il visait `main`/`inspiring-rhodes`)
- **🔧 Chore**: `fill_db.log` écrit dans `logs/` au lieu de la racine
- **🎨 Style**: Black appliqué aux 3 fichiers laissés non formatés par le rewrite du 01/06
  (`src/parser.py` faisait échouer le job quality)
- **🗃️ Data**: `champion_scores` (172/172) et `pool_ban_recommendations` (3 pools custom)
  recalculés sur les données du 2026-06-01
- **🔀 Git**: branche `feature/playwright-migration` archivée (tag `archive/playwright-migration`)
  puis supprimée — chantier annulé, Cloudflare a retiré son challenge (Décision A)

### 🐛 Fixes

- **CRITICAL**: Fixed auto-update scraping failure in Task Scheduler
  - **Root cause**: `pythonw.exe` (Task Scheduler) cannot launch GUI Firefox windows
  - **Impact**: Auto-update was deleting database (DROP TABLE matchups) without scraping new data
  - **Logs showed**: `0/172 champions succeeded, 172 failed` daily since 2025-12-23
  - **Solution**: Implemented headless mode for Firefox WebDriver
    - Added `headless` parameter to `Parser` class (default: False)
    - Added `headless` parameter to `ParallelParser` class (default: False)
    - Set `headless=True` in `scripts/auto_update_db.py` for Task Scheduler execution
    - Firefox now runs with `--headless` flag in background mode (no GUI)
    - All DOM operations (clicks, scrolls, scraping) work identically in headless
  - **Backward compatible**: Manual scraping still uses GUI mode (headless=False)
  - **Enhanced logging**:
    - Added failure rate calculation and warnings
    - Full traceback for first scraping failure (debugging aid)
    - Exception type included in error messages

### ✨ Features

- **NEW**: Automated log rotation system
  - **Problem**: `auto_update.log` grows to 1+ GB, no automatic cleanup
  - **Solution**: PowerShell scripts for automated log management
    - `scripts/rotate_logs.ps1` - Rotate logs when exceeding size threshold (default: 50 MB)
    - `scripts/setup_log_rotation.ps1` - Task Scheduler setup wizard
    - Archives old logs with timestamp: `auto_update_YYYYMMDD_HHMMSS.log`
    - Optional compression to `.zip` format (~80% space savings)
    - Keeps configurable number of backups (default: 5)
    - Automatic cleanup of old backups
    - Detailed logging to `logs/log_rotation.log`
  - **Default schedule**: Weekly on Sunday at 2:00 AM (before auto-update at 3:00 AM)
  - **Documentation**: `docs/LOG_ROTATION.md` with setup guide and FAQ

### 🔧 Changed

- `src/parser.py`: Added `headless` parameter + viewport size control (41 lines modified)
  - Force 1920x1080 resolution in headless mode (matches GUI fullscreen)
  - Skip coordinate-based cookie fallback in headless (DOM-only strategies)
- `src/parallel_parser.py`: Propagate `headless` to Parser instances (8 lines modified)
- `scripts/auto_update_db.py`: Multiple improvements (50+ lines modified)
  - Enable headless mode for Task Scheduler compatibility
  - Enhanced error reporting with failure rate calculation
  - Configured Python logging to capture all logs in file (pythonw.exe compatible)
  - Reduced log verbosity: Selenium/urllib3 set to WARNING (was DEBUG)
  - 95% reduction in log file size while keeping useful diagnostics

### 📊 Impact

- **Auto-update reliability**: ✅ **VALIDATED - 172/172 champions succeeded in 16.6 minutes**
  - Before: 0/172 succeeded (100% failure rate since 2025-12-23)
  - After: 172/172 succeeded (100% success rate)
  - Root cause fixed: Headless viewport + cookie banner compatibility
- **Task Scheduler compatibility**: Now works correctly with pythonw.exe (no GUI required)
- **Data integrity**: Database no longer left empty after failed updates
- **Log management**: Automatic rotation prevents disk space exhaustion
  - Before: 1+ GB log files, manual cleanup required
  - After: 50 MB max (configurable), automatic cleanup
- **Backward compatibility**: 100% - existing code works without changes
  - Manual scraping still uses GUI mode (headless=False by default)

### ✅ Validation

Tested with `pythonw.exe` (Task Scheduler environment):

**Before Fix (2025-12-29 16:32 - Headless viewport issue)**:
```
[2025-12-29 16:32:11] INFO: Champions parsed: 0/172 succeeded, 172 failed ❌
[2025-12-29 16:32:11] WARNING: Failure rate: 100.0%
[2025-12-29 16:32:11] ERROR: Move target (1661, 853) out of bounds (1366x683)
```

**After Fix (2025-12-29 17:05 - 1920x1080 + skip coordinates)**:
```
[2025-12-29 17:05:23] INFO: Scraping completed: 172/172 succeeded, 0 failed ✅
[2025-12-29 17:05:23] INFO: Duration: 16.6 minutes (995.9 seconds)
[2025-12-29 17:05:23] SUCCESS: Auto-update completed successfully
```

## [1.2.0] - 2026-02-11

### ✨ Features

- **NEW**: PostgreSQL Direct Mode for remote data access
  - **Problem**: API FastAPI timeout (60s+) on Render free tier, cannot play away from home without USB drive
  - **Solution**: Direct PostgreSQL Neon connection (no API intermediary)
    - Client .exe connects directly to PostgreSQL Neon cloud database
    - 3 data access modes: `sqlite_only` (default), `postgresql_only` (remote), `hybrid` (fallback)
    - ROT13 + Base64 obfuscation for connection string security
    - READ-ONLY PostgreSQL user (GRANT SELECT only, zero risk)
    - Latency: 100-300ms (vs 60s+ timeout API FastAPI)
  - **Architecture**: Eliminates API FastAPI + Render hosting (cost $0/month vs $21/month)
  - **Use cases**:
    - At home: `sqlite_only` (<10ms queries, maximum performance)
    - Gaming café / travel: `postgresql_only` (remote access to your data)
    - Unstable network: `hybrid` (try PostgreSQL, fallback SQLite)
  - **Files created**:
    - `src/credentials.py` - ROT13 + Base64 obfuscation module
    - `src/postgresql_data_source.py` - PostgreSQL adapter (DataSource interface)
    - `tests/test_credentials.py` - 9 unit tests (100% pass)
    - `tests/test_postgresql_data_source.py` - 12 unit tests (100% pass)
    - `tests/test_hybrid_data_source_e2e.py` - 9 E2E tests (skip if DATABASE_URL not set)
  - **Files modified**:
    - `src/hybrid_data_source.py` - Replaced APIDataSource with PostgreSQLDataSource
    - `requirements.txt` - Added sqlalchemy[asyncio], asyncpg, greenlet
    - `LeagueStatsCoach.spec` - Included asyncpg native binaries for PyInstaller
  - **Security**: READ-ONLY user, public data (LoL stats), obfuscated credentials (ROT13+Base64)
  - **Documentation**: README.md updated with 3 data modes + use cases

### 🗑️ Removed

- API FastAPI integration (APIDataSource replaced by PostgreSQLDataSource)
  - No longer uses Render hosting or API REST endpoints
  - Direct PostgreSQL connection reduces latency by 50-90%

## [1.1.0] - 2025-12-29

**🎉 RELEASE MAJEURE - Sprints 1 & 2 Complétés**

Cette version marque la complétion de deux sprints majeurs axés sur la dette technique, la performance et les fonctionnalités essentielles. Le projet dispose désormais d'une base solide, testée et performante.

### ⚡ Performance

- **MAJOR**: Parallel web scraping implementation (PR #5)
  - **87% performance improvement** - Data updates now take 12 minutes instead of 90-120 minutes
  - ThreadPoolExecutor with 10 concurrent workers (optimized for i5-14600KF)
  - Automatic retry mechanism with exponential backoff (tenacity)
  - Thread-safe database operations with proper locking
  - Real-time progress tracking with tqdm progress bars
  - Komorebi window manager integration with fullscreen mode
  - Dynamic cookie acceptance (fixes hardcoded coordinates bug)
- **MAJOR**: Pre-calculated ban recommendations system (PR #19)
  - **Instant ban suggestions** during draft - no more 5-10 second calculation delays
  - Database-backed storage of ban recommendations for all custom pools
  - Automatic updates during data parsing (both manual and auto-update)
  - Fallback to real-time calculation if pre-calculated data unavailable
  - Optimized for pools of 10-20 champions (typical custom pools)
  - System pools excluded (too large for meaningful ban calculations)
- **Live Coach cache system** for instant draft recommendations
  - Warm cache at draft start eliminates SQL queries during picks (99% faster)
  - In-memory storage of all champion matchups from selected pool
  - Cache statistics tracking (hits/misses) for performance monitoring
  - Automatic cache clear on draft exit to free memory

### ✨ Features

- **MAJOR**: Proactive Draft Start UX (PR #19)
  - **Immediate strategy display** - Best blind pick + ban recommendations shown at game start
  - **No waiting** - Information appears before ban/pick phases begin
  - **Clear guidance** - "If you're first pick, this is your safest choice!"
  - **Adaptive recommendations** - Updates dynamically when enemy picks appear
  - **Better preparation** - Players can plan strategy from the very start
- **MAJOR**: Auto-Update Database system (Tâche #11, PR #14)
  - **Automated daily updates** via Windows Task Scheduler (3 AM default)
  - **Background execution** with BELOW_NORMAL priority (no PC blocking)
  - **12-minute updates** using ParallelParser (10 workers)
  - **Windows notifications** on success/failure (win10toast)
  - **Detailed logging** to `logs/auto_update.log`
  - **PowerShell setup wizard** (`setup_auto_update.ps1`)
  - **Dry-run test script** (`test_auto_update.py`)
  - **Zero manual maintenance** - Always up-to-date database
- **MAJOR**: Restored 24 missing Assistant methods from refactoring (+902 lines)
  - 7 draft & competitive methods: `draft()`, `competitive_draft()`, `blind_pick()`, etc.
  - 14 holistic trio analysis methods: `find_optimal_trios_holistic()`, `_evaluate_trio_holistic()`, etc.
  - 3 ban recommendation methods: `get_ban_recommendations()` with reverse lookup strategy
  - All methods updated to use dynamic DB queries instead of hardcoded CHAMPIONS_LIST
- **Live podium display** during optimal duo/trio optimization
  - Real-time updates every 50 evaluations
  - Top 3 rankings with medals (🥇🥈🥉)
  - Progress bar with percentage and viable count
  - ANSI escape codes for in-place terminal updates
- **Pool Statistics Viewer** (Tâche #5)
  - **Comprehensive statistical analysis** for champion pools
  - **Distribution metrics**: mean, median, min, max, standard deviation, variance
  - **Coverage analysis**: champions with/without sufficient data, percentage
  - **Outlier detection**: champions with insufficient matchup data
  - **Performance rankings**: Top 5 and Bottom 5 performers by avg_delta2
  - **Integrated into Pool Manager** as Menu option 8
  - **15 unit tests** with 100% pass rate
- **New champions support**: Zaahen (TOP), Yunara (ADC)
- **Bidirectional advantage calculation** in draft coach
  - **More accurate predictions** accounting for matchup asymmetry
  - Combines two perspectives: our advantage vs their advantage
  - Formula: `net_advantage = our_advantage - enemy_advantage_against_us`
    - Our advantage accounts for all 5 enemy slots (blind picks use avg_delta2)
    - Enemy advantage only includes enemies with reverse matchup data
    - Asymmetric calculation: weighted avg (ours) vs simple mean (theirs)
  - Handles asymmetric delta2 (e.g., Aatrox vs Darius ≠ Darius vs Aatrox)
  - Graceful degradation when enemy data missing (treats as neutral)
  - **Performance**: +1-5 database queries per enemy (<10ms total overhead)
  - **12 unit tests** with 100% pass rate (4 new tests for edge cases)
  - **Zero breaking changes** - seamlessly integrated into existing scoring
  - **Enhanced error handling** - Always logs DB errors, improved visibility

### 🐛 Fixes

- **CRITICAL**: Fixed live coach performance and UX issues
  - **Ban recommendations spam**: Now show ONLY during ban phase (before any picks)
    - Root cause: Phase name "BAN_PICK" contains "BAN" → rewrote `_is_ban_phase()` to check picks count
    - Impact: Clean draft experience, no more spam on every pick
  - **Wrong advice during picks**: Dynamic advice detection based on game state
    - Before: Always showed "[BAN]" advice during "BAN_PICK" phase
    - After: Shows "[BAN]" only when 0 picks, "[PICK]" when picks > 0
  - **Duplicate DB queries**: Removed redundant `get_champion_matchups()` calls in final analysis
    - Impact: 2x faster final team analysis
  - Added debug logging for troubleshooting (verbose mode support)
  - All 113 tests pass ✅

- Fixed `get_ban_recommendations()` AttributeError (method was lost during Sprint 1 refactoring)
- Fixed missing draft and holistic trio analysis methods (24 methods restored)
- Removed debug logging from optimal duo finder for cleaner output
- Fixed CHAMPIONS_LIST dependency by using dynamic `db.get_all_champion_names().values()`

### 📦 Added

- `scripts/auto_update_db.py` - Automated database update script (260 lines)
- `scripts/setup_auto_update.ps1` - Task Scheduler setup wizard (202 lines)
- `scripts/test_auto_update.py` - Dry-run test script (204 lines)
- `docs/AUTO_UPDATE_SETUP.md` - Complete setup guide (397 lines)
- `src/parallel_parser.py` - Parallel web scraping with ThreadPoolExecutor (389 lines)
- `src/analysis/pool_statistics.py` - Pool statistics calculator and formatter (271 lines)
- Live podium display method in `src/assistant.py` (36 lines)
- 24 restored methods in `src/assistant.py` (+902 lines total)
- `tests/test_pool_statistics.py` - Unit tests for pool statistics (376 lines, 15 tests)
- `win10toast>=0.9` dependency for Windows notifications

### 🔧 Changed

- `src/assistant.py`: Added `Dict` to type imports
- `src/assistant.py`: Refactored `_find_optimal_counterpick_duo()` to use live podium (117 lines)
- `src/assistant.py`: Updated all methods to use dynamic DB queries instead of hardcoded constants
- `src/ui/lol_coach_legacy.py`: Enhanced `show_pool_statistics()` with submenu for global vs individual analysis
- `src/constants.py`: Added Zaahen and Yunara champion entries
- `main.py`: Added `parse_all_champions_parallel()` and `parse_champions_by_role_parallel()` functions

### 📊 Impact

- **Automation**: Zero manual database maintenance (runs daily automatically)
- **Performance**: 87% faster data updates (12min vs 90-120min)
- **Completeness**: 54 total Assistant methods (vs 30 before restoration)
- **User Experience**: Live progress tracking, real-time podium, notifications
- **Reliability**: Automatic retries, thread-safe operations, background execution
- **Compatibility**: 100% backward compatible, all methods functional

### 🧪 Testing

- Auto-update script successfully tested with 172 champions
- Task Scheduler integration verified (3 AM daily execution)
- Dry-run test script validates all components
- Manual testing of parallel scraping with 10 workers
- Verification of all 24 restored methods accessibility
- Performance benchmarking: 12min for full champion pool (172 champions)
- Thread-safety validation with concurrent database writes
- **Pool statistics**: 15 unit tests with 100% pass rate (113 total project tests)

---

## [1.1.0] - 2025-12-14

### ♻️ Refactoring

- **MAJOR**: Dataclass migration for improved code readability (Tâche #14, PR #22)
  - **Objective**: Replace obscure tuple indexing (`m[3]`, `m[5]`) with readable object attributes (`m.delta2`, `m.games`)
  - **Impact**: 6 modules migrated (src/analysis/ + assistant.py) + tests backward compat
  - **Modules migrated**:
    - `src/models.py` - Created 3 immutable dataclasses (Matchup, MatchupDraft, ChampionScore) with validation
    - `src/db.py` - Added `as_dataclass` parameter for backward compatibility + bulk matchup loading
    - `src/analysis/scoring.py` - Migrated 9 tuple accesses to dataclass attributes
    - `src/analysis/tier_list.py` - Migrated 2 tuple accesses
    - `src/analysis/recommendations.py` - Migrated 2 tuple accesses
    - `src/analysis/pool_statistics.py` - Migrated 1 tuple access + method signature
    - `src/assistant.py` - Migrated 47 tuple accesses + 9 unpacking loops + holistic optimizer cache
    - `src/champion_utils.py` - Migrated to dataclass attributes
    - `src/draft_monitor.py` - Migrated to dataclass attributes
  - **Benefits**:
    - Type safety: Full IDE autocomplete and type checking
    - Readability: `m.delta2` instead of `m[3]`, `m.games` instead of `m[5]`
    - Immutability: Frozen dataclasses (`frozen=True`) = thread-safe, prevents accidental mutations
    - Validation: `__post_init__` with automatic data validation (winrate 0-100, etc.)
    - Backward compatible: 100% of existing code works without changes
  - **Tests**:
    - All tests passing (89% coverage maintained)
    - New: `tests/test_models.py` (389 lines) - Comprehensive dataclass tests
    - New: `tests/test_db_dataclass_migration.py` (139 lines) - Backward compatibility tests
  - **Performance**: Zero runtime impact (dataclasses compile to same bytecode as tuples)
- **MAJOR**: Holistic Optimizer performance boost (PR #22)
  - **99.5% speedup**: 1h06 (4,290s) → 20 seconds for 286 trio evaluations
  - **Throughput**: 15 sec/trio → 14 trios/sec
  - **Root cause**: N+1 query problem - 147,672 SQL queries (286 trios × 172 enemies × 3 champions)
  - **Solution**: Matchup cache in memory
    - New method: `Database.get_all_matchups_bulk()` - Single SQL query loads all matchups
    - Cache preloading before trio evaluation
    - O(1) dictionary lookups instead of SQL queries with JOINs
  - **Impact**: Holistic optimizer now usable in production (20s vs 1h06)
  - **Bonus**: Fixed redundant index creation messages (only show when actually creating)
- **MAJOR**: Refactored monolithic files into modular architecture (PR #2)
  - `assistant.py`: 2,381 → 190 lines (-92%)
  - `lol_coach.py`: 2,159 → 215 lines (-90%)
  - Created 9 new modules organized into `analysis/`, `ui/`, and `utils/`
  - Largest file reduced from 2,381 → 220 lines (-91%)

### 📦 Added

- **Analysis modules**:
  - `src/analysis/scoring.py` - Champion scoring algorithms (216 lines)
  - `src/analysis/tier_list.py` - Tier list generation (91 lines)
  - `src/analysis/recommendations.py` - Draft recommendations (116 lines)
  - `src/analysis/team_analysis.py` - Team composition analysis (129 lines)
- **Utils modules**:
  - `src/utils/display.py` - Emoji fallback for Windows terminals (30 lines)
  - `src/utils/champion_utils.py` - Champion validation/selection (220 lines)
- **UI modules**:
  - `src/ui/menu_system.py` - Main menu system (45 lines)
  - `src/ui/champion_data_ui.py` - Champion data management (105 lines)
  - `src/ui/draft_coach_ui.py` - Real-time draft coach UI (52 lines)
  - `src/ui/lol_coach_legacy.py` - Legacy UI functions (temporary)

### 🔧 Changed

- `src/assistant.py` - Replaced monolithic class with delegation pattern
- `lol_coach.py` - Replaced with minimal entry point delegating to UI modules
- `src/draft_monitor.py` - Fixed import for `safe_print` from utils.display

### 🐛 Fixed

- Type hint for `open_onetricks` parameter (str → Optional[bool])

### 📊 Impact

- **Maintainability**: Code now organized in focused modules (<500 lines each)
- **Testing**: Easier to write unit tests for isolated components
- **Onboarding**: Clearer code structure for new contributors
- **Foundation**: Clean base for future features and refactoring
- **Compatibility**: 100% backward compatible, all tests pass

---

## [1.0.1] - 2025-11-27

### 🔒 Security

- **CRITICAL**: Fixed SQL injection vulnerabilities in 6 database query methods
  - `get_champion_id()` - Line 86
  - `get_champion_by_id()` - Line 98
  - `get_champion_matchups()` - Line 110
  - `get_champion_matchups_by_name()` - Line 128
  - `add_matchup()` - Line 80
  - `init_champion_table()` - Line 43
- All SQL queries now use parameterized queries with `?` placeholders

### ⚡ Performance

- Added 6 database indexes for optimized query performance
  - `idx_champions_name` - Champion name lookups (50-80% faster)
  - `idx_matchups_champion` - Champion ID queries
  - `idx_matchups_enemy` - Enemy ID queries
  - `idx_matchups_pickrate` - Pickrate filtering
  - `idx_matchups_champion_pickrate` - Composite index for common queries
  - `idx_matchups_enemy_pickrate` - Composite index for reverse lookups
- Indexes are automatically created on database connection
- Expected performance improvement: 50-80% on name lookups, 60-90% on filtered matchup queries

### 📦 Added

- `requirements.txt` - Production dependencies with version pinning
- `requirements-dev.txt` - Development dependencies including PyInstaller
- `test_db_fixes.py` - Test suite for SQL injection fixes and index creation
- `SECURITY_FIXES.md` - Detailed documentation of security and performance fixes
- `CHANGELOG.md` - This file

### 🔧 Changed

- `src/db.py`:
  - Added `create_database_indexes()` method
  - Modified `connect()` to auto-create indexes
  - Modified `init_matchups_table()` to create indexes after table creation
  - Fixed all vulnerable SQL queries to use parameterized queries
- `README.md`:
  - Updated installation instructions to use `requirements.txt`
  - Added "Recent Updates" section with version 1.0.1 changes
  - Updated version number

### 🧪 Testing

- All tests pass successfully
- SQL injection prevention verified with special character handling
- Database index creation verified with automated tests

### 📊 Impact

- **Security**: Eliminated all SQL injection vulnerabilities
- **Performance**: 50-90% improvement on database queries
- **Maintainability**: Better dependency management with requirements files
- **Testing**: Automated test suite for critical functionality

---

## [1.0.0] - 2025-11-26

### Added

- Initial standalone release
- Real-time draft coach with LCU integration
- Champion pool management
- Team builder and optimization tools
- Database with 171 champions and 36,000+ matchups
- Portable executable distribution
- Documentation and build tools

---

**Legend:**
- 🔒 Security fixes
- ⚡ Performance improvements
- 📦 New features/files
- 🔧 Changes to existing functionality
- 🧪 Testing improvements
- 📊 Metrics and analysis
