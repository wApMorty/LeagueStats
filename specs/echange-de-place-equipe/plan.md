# Plan — Échange de place : conseiller celui qui profite à l'équipe

Spec : ./spec.md (validée le 2026-12-23)

Commande de vérification, depuis `rust/` :

```bash
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo clippy -p ls-ui --target wasm32-unknown-unknown -- -D warnings && cargo xtask layers && cargo test --workspace
```

## Conception

- **Un seul calcul de gain** : `ls-model::pick_order` a déjà la fonction `gain` d'un pick. Une nouvelle fonction du même
  module l'additionne sur une draft complète (mon équipe moins l'adverse, moyenne sur les 120 ordres adverses), puis
  rend le gain de chaque échange. `gain` et la séquence de Méta du poste ne changent pas.
- **Matrices calculées au chargement de la draft** : `Setup::load` appelle `compute_blindability` sur la matrice de
  matchups déjà en mémoire, comme la page Méta du poste. Pas de migration, pas de mise à jour des données à relancer.
  La boucle n'évalue ensuite que cinq ordres (l'actuel et quatre échanges), et seulement quand l'écran change.
- **Postes requis** : les cinq alliés doivent avoir un rang et un poste distinct. Sinon, pas de conseil (CA7).
- **Échange en cours** : un échange déjà demandé ou reçu reste candidat. Sans cela, la ligne dirait « garde ta place »
  juste après le clic sur le bouton conseillé.
- **Parité** : le Python garde l'ancienne règle. Les sondes `snapshot` et `client_draft` sont régénérées sans séquence
  de pick, donc sans conseil de place des deux côtés ; tout le reste de l'écran reste comparé. La sonde `pick_advice`
  (160 cas) disparaît avec la règle qu'elle décrit, remplacée par les tests de T1, T3 et T4.

## Tâches

| # | Tâche | Fichiers | Test écrit d'abord | Critères | Dépend de | Parallélisable |
|---|---|---|---|---|---|---|
| T1 | Gain d'équipe d'un échange et numéro de tour d'un rang, à côté de `pick_order`. | `ls-model/src/pick_order.rs`, `ls-model/tests/pools.rs` | Matrices de l'annexe, à 0,01 près : top n° 1, ADC 4, support 5, jungle 8, mid 9 → +0,26, −0,02, +0,16, +0,02 ; ADC meilleur dans les 24 répartitions ; tours 2-3, 4-5, 6-7, 8-9 ; 1 et 10 seuls | CA1, CA2, CA3 | — | non |
| T2 | **Structure** : sortir le conseil de place de la parité (séquence absente dans la sonde `snapshot`, `client_draft` régénérée). Aucun code Rust de production modifié. | `scripts/parity/dump.py`, `tests/fixtures/parity/cases/{snapshot,client_draft}/`, `ls-draft/tests/parity_advice.rs` | Le diff des cas ne porte que sur le conseil de place, le bouton et la demande annotés ; parité verte | CA8 | — | non |
| T3 | Nouvelle règle en fonction pure, à côté de l'ancienne : même tour écarté, meilleur gain au-dessus du seuil, effet d'une demande reçue. Constante `PICK_SWAP_MIN_GAIN` = 0,10. | `ls-draft/src/pick_advice.rs`, `ls-domain/src/config/draft.rs`, `ls-draft/tests/pick_advice.rs` | CA1 pour les quatre paires, des deux côtés ; CA2 ; CA3 ; CA5 ; les quatre effets de CA6 ; `None` sans matrices, sans mon poste, avec un allié sans poste | CA1, CA2, CA3, CA5, CA6, CA7 | T1 | non |
| T4 | **Le changement visible** : matrices dans `Setup`, nouveau contenu de `SnapshotPickAdvice`, ligne d'aide, bouton et bandeau. Suppression de l'ancienne règle et de la sonde `pick_advice`. | `ls-draft/src/{pick_advice,snapshot}.rs`, `ls-draft/tests/parity_advice.rs`, `ls-live/src/draft.rs`, `ls-live/tests/draft.rs`, `ls-app/src/views/draft.rs`, `ls-ui/demo/draft-{bans,pick}.json`, `scripts/parity/dump.py`, `tests/fixtures/parity/cases/pick_advice/` | Vue : textes exacts de CA4, CA5 et CA6, un seul bouton « conseillé ». Boucle : l'instantané publié porte le conseil, puis plus rien après mon pick ou sans échange d'ordre listé | CA4, CA5, CA6, CA7 | T2, T3 | non |
| T5 | Documentation : `CHANGELOG.md`, note dans SPEC-53, `docs/PROJECT_STRUCTURE.md` si un fichier y manque (rien : il ne décrit que le Python). | `CHANGELOG.md`, `docs/` | — (relecture) | contraintes | T4 | non |
| T6 | Vérification complète, puis `cargo xtask dist` et recette en draft réelle par @pj35. | `LeagueStatsCoach_Release/` (hors git) | Commande de vérification ; suite pytest, car `scripts/` change | CA8 | T5 | non |

Les chemins `ls-*` sont sous `rust/crates/`. T4 touche la boucle de draft : réservée au modèle principal (CLAUDE.md).
T1 et T2 sont indépendantes, mais une seule compilation à la fois est raisonnable sur ce poste.

## Textes

| Situation | Texte |
|---|---|
| Échange conseillé | « Top côté bleu, n° 1 : demande l'échange à l'ADC (n° 4) » ; « au Top », « au Jungle », « au Mid », « au Support » |
| Aucun échange utile | « Top côté bleu, n° 8 : garde ta place » |
| Meilleur échange déjà demandé | « Top côté bleu, n° 1 : échange demandé à l'ADC (n° 4) » |
| Meilleur échange proposé par l'allié | « Top côté bleu, n° 1 : accepte l'échange de l'ADC (n° 4) » |
| Bouton conseillé | « ⇄ ordre · conseillé », infobulle « Te donne le n° 4, le meilleur échange pour l'équipe » |
| Demande reçue | « · profite à l'équipe », « · dessert l'équipe », « · vous choisissez au même tour » |

## Suivi

- [x] T1
- [x] T2
- [x] T3
- [x] T4
- [x] T5
- [ ] T6 : vérification complète verte et exécutable livré le 2026-12-23 ; reste la recette en draft réelle (@pj35)

## Risques et points d'attention

- **Textes ajoutés au plan** : les lignes « échange demandé » et « accepte l'échange » ne sont pas dans la spec. Elles
  évitent une ligne qui contredit l'écran pendant un échange en cours. À valider avec ce plan.
- **Durée du chargement** : mesurée le 2026-12-23 en `--release` sur une copie de la base, 16 ms pour les matrices et 0,1 ms
  pour les gains. Sous les 50 ms prévues : recalculées si les réglages sont relus en pleine draft.
- **Couverture de parité réduite** : l'annotation des demandes et le bouton conseillé ne sont plus comparés au Python.
  Les tests de T4 doivent donc couvrir chaque texte du tableau.
- **Séquence stockée devenue inutile** : la clé `pick_order` de la base continue d'être écrite à chaque mise à jour, mais
  la draft ne la lit plus. La retirer demande une migration (liste fermée en base) : laissée hors de ce plan.
- **Démo** : `draft-bans.json` et `draft-pick.json` contiennent l'ancien texte, à remplacer à la main.

## Annexe : matrices du 18 décembre (points de dispersion)

Données de test de T1 et T3, à recopier dans les tests. Lignes : le poste qui choisit. Le prochain scrape changera la
base, pas ces valeurs.

Adversaires :

| | top | jungle | middle | bottom | support |
|---|---|---|---|---|---|
| top | 2.1040 | 1.1078 | 0.9927 | 0.9153 | 0.9477 |
| jungle | 1.0443 | 1.4521 | 1.1969 | 1.0385 | 1.2555 |
| middle | 1.0612 | 1.3010 | 1.8976 | 0.9743 | 1.0598 |
| bottom | 0.9388 | 1.1302 | 0.9664 | 1.3270 | 1.4663 |
| support | 0.8196 | 1.2826 | 1.0301 | 1.3604 | 1.5239 |

Alliés :

| | top | jungle | middle | bottom | support |
|---|---|---|---|---|---|
| top | — | 0.6217 | 0.4814 | 0.2468 | 0.3804 |
| jungle | 0.5620 | — | 0.7652 | 0.5885 | 0.5540 |
| middle | 0.4654 | 0.8316 | — | 0.5498 | 0.5099 |
| bottom | 0.2818 | 0.6166 | 0.5917 | — | 1.2438 |
| support | 0.3627 | 0.5779 | 0.4777 | 1.2389 | — |
