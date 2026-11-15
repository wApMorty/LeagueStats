// Plan de jeu compact sous la page de runes (SPEC-58 §4.6, tâche 294). `/draft/plan` rend le fragment
// (fiche, indices, ou « Pas de plan » avec le lien vers l'écran Plans) ; `runes.js` pose ce nœud dans la colonne.
// Le fragment est rechargé quand le champion montré ou la signature de la colonne loadout change.
(() => {
  const node = document.createElement("section");
  node.className = "lo-plan";
  let key = null;
  let request = 0; // une réponse obsolète (champion changé entre-temps) est ignorée

  async function refresh(state) {
    const champion = state?.locked_id || window.Draft.selected || 0;
    const next = `${champion}|${state?.loadout ?? ""}`;
    if (next === key) return;
    key = next;
    const mine = ++request;
    if (!champion) return void (node.innerHTML = "");
    const text = await fetch(`/draft/plan?champion_id=${champion}`)
      .then((response) => (response.ok ? response.text() : ""))
      .catch(() => "");
    if (mine === request) node.innerHTML = text;
  }

  window.Draft.onSync((state) => void refresh(state));
  window.DraftPlan = { node };
})();
