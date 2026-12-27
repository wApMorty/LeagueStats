# Recette de la phase 6a (SPEC-67)

**Validée en bloc par @pj35 le 2026-12-27**, après 32 parties classées avec l'application Rust, sans écart à
signaler ; la grille n'a pas été remplie point par point ([BASCULE.md](BASCULE.md)).

À remplir par @pj35 avec l'application Rust, **client et Live Coach Python fermés** (deux boucles écriraient
deux fois dans le client LoL). Une ligne par écran et par taille : écart constaté, puis décision (corriger,
garder, reporter en 6b). Les captures des deux clients, côte à côte : `cargo xtask shots --python`, puis
[shots/index.html](shots/index.html).

## Avant de commencer

1. Les 3 parties de SPEC-66 avec `ls-coach` sont faites (la boucle est la même ; l'application ajoute l'écran).
2. Construire, depuis `rust/` : `cargo tauri build --no-bundle`. L'exécutable est `rust/target/release/leaguestats.exe`.
3. Importer la base Python (lue seulement) dans une base de travail, toujours depuis `rust/` :
   `cargo run --release -p import-legacy -- --db ../data/db.db --json-dir .. --model ../data/winprob_model.json --out <dossier>/leaguestats.db`.
4. Lancer `leaguestats.exe --db <dossier>/leaguestats.db`. Images, journal des tours et journal de
   l'application se rangent à côté de cette base.

## Fenêtre (Komorebi, 1 906 × 972, puis 1 280 × 800)

| Point | Écart | Décision |
|---|---|---|
| Ouverture, taille, absence de cadre, coins et bords redimensionnables | | |
| Glisser par la barre de titre, double-clic, réduire, agrandir (barre des tâches visible), fermer | | |
| L'application s'arrête à la fermeture, overlay ouvert compris | | |
| Réglage Motion gardé d'un lancement à l'autre ; animations figées sans focus | | |
| Client LoL fermé, puis ouvert : les deux pastilles suivent | | |
| Menu : écrans de la phase 6b visibles, grisés, sans effet au clic (voulu) | | |

## Écrans

| Écran | Point | Écart | Décision |
|---|---|---|---|
| Accueil | Résultats, rang, axes ; fixer et clore un axe | | |
| File | « Lancer la file », temps et estimation, « Annuler », refus dans l'infobulle | | |
| Partie trouvée | Ouverture, compte à rebours, accepter, refuser ; auto-accept ; effondrement vers la draft | | |
| Draft | Bans, survol, pick, grimoire, rôle et stratégie | | |
| Draft | Échanges reçus et envoyés, skin (possédé ou non), loadout importé, runes éditées, plan de jeu | | |
| En partie | Ouverture seule au passage draft → partie ; horloge, win chance, courbe, build suivie, postes vérifiés | | |
| En partie | Plan de jeu et pastilles de forme des dix joueurs | | |
| Après-partie | Partie capturée, accueil à jour | | |

Jamais exercés hors du vrai client (tests et captures seulement) : les écritures dans le client LoL (file,
réponse, pick, ban, runes, objets, skin, échange) et la séquence « Acceptée ».

## Overlay

Jeu en fenêtré sans bordure ; bouton « Overlay » de l'écran « En partie » (seul ajout visible par rapport au Python).

| Point | Écart | Décision |
|---|---|---|
| Texte lisible au-dessus du jeu, fond transparent, position (20, 120) | | |
| **Les clics et le clavier vont au jeu**, la fenêtre ne prend jamais le focus | | |
| Absent de la barre des tâches ; Komorebi ne le range pas en tuile | | |
| Second appui : fermé. Fin de partie : fermé seul | | |

## Critère 7 : draft vue

Après au moins 20 drafts réelles, reporter le tableau dans [BASELINE.md](BASELINE.md), « Phase 6a » :

```bash
python scripts/parity/baseline.py --logs <dossier de la base>/logs
```

## Vérification de bout en bout

Une soirée de parties classées en Rust seul : draft, build importée, en partie, overlay, après-partie.

| Date | Parties | Bilan |
|---|---|---|
| | | |
