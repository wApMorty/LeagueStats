// Thème choisi, posé avant la feuille de style et le premier affichage (SPEC-70 §4.2). Sans `defer`.
try {
  const theme = localStorage.getItem('theme');
  if (theme === 'alchimie' || theme === 'cercle') document.documentElement.dataset.theme = theme;
} catch { /* stockage refusé : le défaut de la page reste */ }
