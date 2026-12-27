// Correspondance Alchimie -> Cercle. ctx: 'ally' si la couleur dit un camp, 'good' si elle dit une valeur.
function remap(L, C, H, a, ctx) {
  let l = +L, c = +C, h = +H;
  if (l < 0.3 && c < 0.12 && ((h >= 140 && h <= 200) )) return [l + 0.004, Math.max(c * 1.25, 0.018), 277, a]; // surfaces
  if (l < 0.35 && (h >= 280 || h === 55)) return [l, Math.min(c, 0.035), h === 55 ? 85 : 280, a];   // halos, dégradés de fond
  if (c <= 0.045 && l >= 0.5) return l > 0.9 ? [0.94, 0.015, 85, a] : [l, 0.02, 280, a];              // encres
  if (h >= 45 && h <= 70 && !(l === 0.76)) return [Math.min(l + 0.08, 0.9), 0.11, 85, a];             // cuivre
  if (h >= 160 && h <= 175) return ctx === 'ally' ? [0.76, 0.11, 210, a] : [0.78, 0.13, 155, a];     // menthe
  if (h >= 340 && h <= 358) return [Math.min(l, 0.74), 0.14, 22, a];                                  // rose, magenta
  if (h >= 280 && h <= 295 && c >= 0.15) return [0.82, 0.05, 285, a];                                 // violet vif
  if (h === 220 || h === 260) return [0.76, 0.11, 215, a];
  return null;
}
const RE = /oklch\(([\d.]+) ([\d.]+) ([\d.]+)( \/ [^)]+)?\)/g;
const fix = (s, ctx) => s.replace(RE, (m, L, C, H, a) => { const r = remap(L, C, H, a || '', ctx); return r ? `oklch(${+r[0].toFixed(3)} ${+r[1].toFixed(3)} ${r[2]}${r[3]})` : m; });
if (typeof module !== 'undefined') module.exports = { fix };
