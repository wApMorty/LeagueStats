# Échange de place : conseiller celui qui profite à l'équipe

- Statut : validée (@pj35, 2026-12-23)
- Risque : standard (affichage et calcul en lecture seule, mais dans la boucle de draft du Live Coach)

## Objectif

Pendant la sélection, l'écran de draft dit à @pj35 à quel allié demander un échange d'ordre de pick, en comptant ce
que l'échange rapporte à toute l'équipe et non à son seul poste. Il ne propose plus d'échange qui ne change rien.

## Constat (2026-12-23)

- La règle actuelle (SPEC-53, `ls-draft::pick_advice`) vise la place de mon poste dans la séquence de Méta du poste,
  puis marque l'allié dont le rang en est le plus proche. Elle ignore le poste de cet allié, donc ce que lui coûte
  ma place.
- Elle peut conseiller un échange entre deux picks du même tour (2-3, 4-5, 6-7, 8-9) : 24 des 240 situations
  possibles au top, 48 sur 240 en jungle, au mid et au support.
- Méta du poste chiffre déjà chaque pick à partir des deux matrices (adversaires et alliés). Appliqué à un échange,
  ce calcul donne le gain de l'équipe : valeur de l'ordre après l'échange moins valeur avant, en moyenne sur les
  120 ordres de postes adverses possibles.

Mesure sur le scrape du 18 décembre, top n° 1 côté bleu :

| Échange avec | place 4 ou 5 | place 8 ou 9 |
|---|---|---|
| ADC | +0,26 | +0,58 |
| Jungle | 0,00 | +0,18 |
| Support | −0,02 | +0,15 |
| Mid | −0,06 | +0,02 |

- L'ADC est le meilleur échange dans les 24 répartitions possibles des quatre autres postes.
- Top en 8 ou 9 côté bleu : aucun échange ne dépasse +0,01 dans les répartitions regardées.
- Hors même tour, l'échange conseillé aujourd'hui fait perdre l'équipe dans 76 cas sur 144 en jungle, 54 sur 144 au
  support et 51 sur 144 au mid ; jamais au top ni à l'ADC.
- Tous les échanges à plus de +0,10 gardent un gain positif sur les scrapes du 7 et du 25 novembre.

Les gains sont en points de dispersion des matchups, l'unité des matrices. Ce ne sont pas des points de winrate.

## Règle

1. Un échange avec un allié du même tour que moi n'est jamais conseillé.
2. Les autres échanges disponibles sont classés par gain d'équipe ; le meilleur est conseillé s'il dépasse +0,10.
3. Sinon, le conseil est de garder sa place.

## Hors périmètre

- La page Méta du poste et sa séquence de pick : inchangées.
- L'échange de rôle et son gain chiffré.
- La demande d'échange automatique : elle reste un clic de @pj35.
- Les champions survolés, les bans, les picks déjà faits, le pool et la maîtrise : le calcul ne connaît que les
  postes, comme Méta du poste.
- L'affichage du gain chiffré (@pj35, 2026-12-23).
- Le client Python, gelé jusqu'à son retrait (SPEC-69).

## Critères d'acceptation

Les critères CA1 à CA6 se vérifient par des tests Rust, avec les matrices du 18 décembre en données de test.

- [ ] CA1 — Pour chaque paire de picks du même tour (2-3, 4-5, 6-7, 8-9), l'allié du même tour n'est jamais
  conseillé, même si c'est le seul échange disponible.
- [ ] CA2 — Top n° 1 côté bleu, ADC n° 4, support n° 5, jungle n° 8, mid n° 9, tous disponibles : l'ADC est conseillé.
  Il l'est aussi dans les 23 autres répartitions.
- [ ] CA3 — Même situation, ADC indisponible : la jungle est conseillée (+0,16), pas le mid (+0,02).
- [ ] CA4 — La ligne d'aide affiche « Top côté bleu, n° 1 : demande l'échange à l'ADC (n° 4) ». Le bouton de cet
  allié, et lui seul, porte « conseillé ». La place visée et les mots « blind » et « counter » n'y figurent plus.
- [ ] CA5 — Top n° 8 côté bleu, ADC n° 1, support n° 4, jungle n° 5, mid n° 9 : la ligne affiche « Top côté bleu,
  n° 8 : garde ta place », et aucun bouton n'est marqué.
- [ ] CA6 — Une demande d'ordre reçue est annotée selon la même règle : « profite à l'équipe » au-dessus de +0,10,
  « dessert l'équipe » sous −0,10, « vous choisissez au même tour » pour un même tour, rien entre les deux.
- [ ] CA7 — Pas de conseil, et le reste de l'écran inchangé : sans matrices, sans mon poste, sans échange d'ordre
  listé, ou une fois mon pick verrouillé. Un allié au poste inconnu ne fait pas échouer le calcul.
- [ ] CA8 — `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` et
  `cargo xtask layers` passent depuis `rust/`.

## Contraintes

- Boucle de draft : tout est best-effort, une erreur retire le conseil sans interrompre le suivi. Aucun calcul
  lourd à chaque tour de boucle.
- Le conseil et Méta du poste utilisent le même calcul de gain, pas deux copies.
- Le seuil de 0,10 vit dans `ls-domain::config`.
- Les cas de parité `pick_advice` décrivent l'ancienne règle, portée du Python : l'écart est voulu et doit être
  documenté comme tel (`.claude/rules/rust.md`).
- Une entrée au `CHANGELOG.md`, et une note dans SPEC-53 qui renvoie ici.

## Questions ouvertes

Aucune. Seuil de +0,10 et textes de CA4 à CA6 validés par @pj35 le 2026-12-23.
