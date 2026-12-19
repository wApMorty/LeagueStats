# Fixtures de `ls-scrape`

Relevées le 2026-12-10 par `spike-lolalytics --champion malphite --lane top --team --fixtures …`
(SPEC-63 tâche 321, détail dans `docs/migration/SPIKE_LOLALYTICS.md`, section « Synergies (phase 2) »).
Tier `master_plus`, fenêtre `patch=14`.

- `malphite_top.html` : bloc `<script type="qwik/json">` de
  `https://lolalytics.com/lol/malphite/build/?lane=top&tier=master_plus&patch=14`, enveloppé d'un
  `<html>` minimal.
- `malphite_top_team.json` : réponse brute de
  `https://a1.lolalytics.com/mega/?ep=build-team&v=1&patch=14&c=malphite&lane=top&tier=master_plus&queue=ranked&region=all`.
- `ddragon_champion.json` : `champion.json` de DDragon 16.24.1, réduit à Jayce, Malphite et MonkeyKing.

Relevées le 2026-12-19 pour le repli du Live Coach (`specs/build-repli-lolalytics`), tier `emerald_plus`,
poste `top`, fenêtre `patch=14` : `lolalytics_<champion>.html` (`/lol/<champion>/build/`) et
`lolalytics_<champion>_vs_<adversaire>.html` (`/lol/<champion>/vs/<adversaire>/build/`). Seules les entrées de
`objs` lues par `parse_build_stats` sont gardées, les autres valent `null` : les références restent justes.
