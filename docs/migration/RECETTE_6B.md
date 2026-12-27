# Recette de la phase 6b (SPEC-68)

**Validée en bloc par @pj35 le 2026-12-27**, après 32 parties classées avec l'application Rust, sans écart à
signaler ; la grille n'a pas été remplie point par point ([BASCULE.md](BASCULE.md)).

À remplir par @pj35 avec l'application Rust, **client et Live Coach Python fermés** (deux boucles écriraient
deux fois dans le client LoL). Une ligne par point : écart constaté, puis décision (corriger, garder,
reporter). Les captures des deux clients, côte à côte : `cargo xtask shots --all` depuis `rust/`, puis
[shots/index.html](shots/index.html).

## Avant de commencer

Comme pour la [recette 6a](RECETTE_6A.md) : `cargo tauri build --no-bundle`, import de la base Python dans
une base de travail (`import-legacy`), puis `leaguestats.exe --db <dossier>/leaguestats.db`. Le menu n'a
plus d'écran grisé.

## Les 69 routes du client Python

41 GET et 28 POST (`src/client/app.py`, plus les 3 de `game_plans.py`). Chaque route a son écran, sa
commande ou son état ; aucune n'est servie par HTTP, l'interface appelle les commandes Tauri.

| Route Python | Rust |
|---|---|
| GET `/` | écran Accueil (`home`) |
| GET `/accueil/axes` | axes rendus par `goal_set` et `goal_drop` |
| POST `/accueil/axe`, `/accueil/axe/{id}/clore` | `goal_set`, `goal_drop` |
| GET `/rang` | écran Rang (`rank_view`) |
| GET `/progression` | écran Progression (`progression_view`) |
| GET `/calibration` | écran Calibration (`calibration_view`) |
| POST `/calibration/appliquer` | `calibration_apply`, puis la draft repart des nouveaux K |
| GET `/parties`, `/parties/{id}`, `/parties/{id}/lp` | `games_view`, `game_page`, `game_lp` |
| GET `/postgame` | écran Post-game (`postgame`) ; bascule sur l'événement `game_captured` |
| GET `/meta` | écran Méta du poste (`meta_view`) |
| GET `/blindabilite`, `/pool/suggestions` | redirection vers `/meta`, qui les porte (SPEC-51) |
| POST `/meta/creer`, `/meta/exclure`, `/meta/generer`, `/meta/passer`, `/meta/prendre` | `meta_create`, `meta_exclude`, `meta_generate`, `meta_pass`, `meta_take` |
| GET `/pool`, `/pool/arbre` | `pool_view`, `pool_tree` |
| POST `/pool/{action}` | `pool_edit` |
| GET `/plans`, POST `/plans`, POST `/plans/supprimer` | `plans_view`, `plan_save`, `plan_delete` |
| GET `/strategies` | écran Stratégies (`strategies_view`) |
| POST `/strategies/active`, `/strategies/{action}` | `strategy_edit` |
| GET `/donnees`, `/donnees/etat` | écran Données (`data_status`, relu sur l'événement de mise à jour) |
| POST `/donnees/actualiser`, `/donnees/elo` | `data_refresh`, `data_elo` ; `data_stop` en plus (arrêt) |
| GET `/profil`, `/historique`, `/historique/{id}` | `profile`, `history`, `history_game` |
| GET `/collection`, `/social` | `collection`, `social` |
| GET `/lobby`, `/lobby/etat` | écran Lobby (`lobby`, relu sur l'événement `lcu` et toutes les 10 s) |
| POST `/lobby/creer`, `/lobby/postes`, `/lobby/quitter` | `lobby_create`, `lobby_positions`, `lobby_leave` |
| GET `/file/state`, POST `/file/lancer`, `/file/annuler` | `queue`, `queue_start`, `queue_cancel` (6a) |
| GET `/found/state`, POST `/found/{name}` | `found`, `found_answer` (6a) |
| GET `/draft`, `/draft/stage`, `/draft/champions` | `draft_view`, `draft_grimoire` (6a) |
| GET `/draft/runes`, `/draft/loadout`, `/draft/loadout/pages`, `/draft/plan` | `draft_runes`, `draft_loadout`, `draft_loadout_pages`, `draft_plan` (6a) |
| POST `/draft/action/{name}`, `/draft/role`, `/draft/skin`, `/draft/swap/{kind}/{action}` | `draft_action`, `set_role`, `draft_skin`, `draft_swap` (6a) |
| POST `/draft/loadout/manual`, `/draft/loadout/send` | `draft_loadout_manual`, `draft_loadout_send` (6a) |
| GET `/en-partie`, `/en-partie/stage` | `ingame` (6a) |
| POST `/prefs/motion` | `set_motion` (6a) |
| GET `/_motion` | banc d'animations `/_motion` |
| GET `/etat/client` | pastilles de la barre de titre (événement `client`, 6a) |
| GET `/events` | événements Tauri, écoutés une fois à la racine (6a) |
| GET `/assets/{kind}/{name}` | images servies par l'application (`image_url`, 6a) |
| GET `/sante` | sans objet : pas de serveur à sonder |

## Écrans (1 906 × 972, puis 1 280 × 800)

| Écran | Point | Écart | Décision |
|---|---|---|---|
| Accueil | Carte de rang liée à `/rang` ; fixer et clore un axe | | |
| Rang | Courbe des deux files, LP par partie, cartes | | |
| Progression | Changer de poste ; grille, schémas, verdicts | | |
| Calibration | Changer de version ; diagramme, tableau jusqu'en bas | | |
| Calibration | « Appliquer » avec de vraies issues ; la draft suivante journalise sous `…+cal1` | | |
| Parties | Liste, page d'une partie, retour ; graphiques | | |
| Post-game | Bascule seule à la capture d'une partie (pas pendant une draft) ; encart LP rechargé à la photo de rang | | |
| Méta du poste | Swipe (prendre, passer), générateur, exclusions, création | | |
| Pool | Pools, ajout et retrait, arbre | | |
| Plans de jeu | Création, édition, suppression | | |
| Stratégies | Curseurs, création, stratégie active ; la draft en cours suit | | |
| Données | « Actualiser » réel jusqu'au bout (critère 5) : `ok` dans `scrape_runs`, recalculs faits | | |
| Données | « Arrêter » pendant un scrape réel (critère 5) : rien d'écrit à moitié | | |
| Profil | Niveau, défis, rangs, lien vers `/rang` | | |
| Historique | Liste, page d'une partie, partie capturée signalée | | |
| Collection | Onglets champions, runes, objets ; filtres de rôle | | |
| Social | Amis, disponibilités, conversations | | |
| Lobby | Ouvrir un lobby, choisir deux postes, quitter ; refus affichés | | |
| Client fermé | Les cinq écrans Client et le Lobby disent « client fermé » sans erreur | | |
| États vides et d'erreur | Base sans parties ni photos de rang : Rang, Progression, Calibration, Parties vides sans erreur (aucune scène de démo ne les montre) | | |
| Banc `/_motion` | Les quatre scènes et « Tout mesurer » en mouvement complet ; p95 sous 16,7 ms | | |

Jamais exercées hors du vrai client (faux client dans les tests seulement) : les écritures du lobby
(ouvrir, postes, quitter) et l'application d'une calibration suivie d'une draft réelle.

## Captures

`cargo xtask shots --all` : 30 scènes, 58 paires (l'overlay n'a pas de pendant Python). Écart sous 0,3 % des
pixels hors trois paires, toutes expliquées :

- **Données en cours** : le bouton « Arrêter », ajout de la 6b (critère 5).
- **Banc `/_motion`** : la phrase sur htmx retirée (voir plus bas).
- **Méta du poste** : la capture Python n'a pas le « Pool généré », que `demo_views` calcule dans son
  propre processus et non dans celui du serveur qu'il lance ; la sonde `client_meta` compare bien ce panneau.

## Écarts assumés

Choisis pendant l'implémentation ; un écart refusé à la recette devient un correctif.

- **Pool (369)** : le pool système n'est ni actif ni désignable.
- **Méta (369)** : exclusions triées par nom ; carte d'un champion inconnu refusée ; champions désignés par
  identifiant ; la version affichée est la fin du dernier run.
- **Stratégies (370)** : triées par nom ; une lecture en échec donne la page d'erreur ; la liste déroulante
  n'est pas rafraîchie après un ajout.
- **Parties (371)** : version du modèle en SHA-256 côté Rust (SHA-1 en Python), donc pas de « Résidu non
  attribué » sur les parties analysées par Python avant un réentraînement (`ls-train --save`) ; une analyse
  brute illisible donne un refus.
- **Post-game (371)** : si la relecture des LP échoue, l'encart reste tel quel.
- **Calibration (372)** : réglage lu en base (artefact `calibration`), plus de `calibration.json` ; un
  réglage d'une autre version de base est ignoré ; le message d'application n'a plus la phrase sur le
  redémarrage du Live Coach, la draft suivante repart d'elle-même des nouveaux K.
- **Client (373)** : « client fermé » décidé par le statut de la boucle, pas par une sonde de 3 s ; une
  réponse mal formée du client donne « indisponible » là où le Python lève (500).
- **Banc `/_motion` (373)** : la scène « Sceau » mesure vraiment le sceau (`data-seal`) ; le gabarit
  Python pose `data-bench-seal`, que `Motion.seal` ne lit pas. La phrase sur l'ouverture sans htmx est
  retirée.

## Critère 6 : une semaine en Rust seul

| Point | Écart | Décision |
|---|---|---|
| Une semaine de parties avec l'application Rust seule, sans revenir au Python | | |
