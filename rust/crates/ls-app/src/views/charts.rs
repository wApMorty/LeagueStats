//! Graphiques `SVG` (`src/client/charts.py`) : des chaînes au caractère près comme celles du Python,
//! que l'écran pose telles quelles. `sparkline` (accueil) et `line_chart` (écran « En partie »).

use std::fmt::Write as _;

/// Une ligne de sparkline : valeurs réparties à intervalles égaux (`SparkLine`).
#[derive(Debug, Clone, PartialEq)]
pub struct SparkLine<'a> {
    /// Les valeurs.
    pub values: &'a [f64],
    /// Couleur du trait : `var(--x)`, ou une couleur littérale (la plume de `motion.js` peint un canvas).
    pub color: &'a str,
    /// Trait pointillé, sans tracé animé.
    pub dashed: bool,
    /// Épaisseur du trait.
    pub width: f64,
}

/// Réglages d'une sparkline (arguments de `sparkline`).
#[derive(Debug, Clone, PartialEq)]
pub struct Spark<'a> {
    /// Taille : largeur, hauteur.
    pub size: (f64, f64),
    /// Préfixe des identifiants du `SVG`.
    pub uid: &'a str,
    /// Titre.
    pub title: &'a str,
    /// Description ; le titre à défaut.
    pub desc: &'a str,
    /// Domaine vertical ; de la plus petite à la plus grande valeur à défaut.
    pub y_domain: Option<(f64, f64)>,
    /// Filet pointillé à cette valeur.
    pub baseline: Option<f64>,
    /// Durée du tracé, en ms.
    pub trace_ms: u32,
    /// Délai du tracé, en ms.
    pub delay_ms: u32,
    /// Marge verticale.
    pub pad: f64,
}

/// `html.escape(texte, quote=True)`.
fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            other => out.push(other),
        }
    }
    out
}

/// `f"{value:.1f}"`.
fn n(value: f64) -> String {
    format!("{value:.1}")
}

/// `f"{value:g}"` : six chiffres significatifs, zéros de fin retirés, notation scientifique hors de
/// 1e-4 à 1e6.
fn g(value: f64) -> String {
    if value == 0.0 || !value.is_finite() {
        return if value.is_finite() {
            "0".to_owned()
        } else {
            value.to_string()
        };
    }
    let scientific = format!("{value:.5e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let trim = |text: &str| -> String {
        if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text.to_owned()
        }
    };
    if (-4..6).contains(&exponent) {
        let decimals = usize::try_from(5 - exponent).unwrap_or(0);
        trim(&format!("{value:.decimals$}"))
    } else {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", trim(mantissa), exponent.abs())
    }
}

/// Le chemin `M x,y L x,y …`.
fn path(points: &[(f64, f64)]) -> String {
    points
        .iter()
        .enumerate()
        .map(|(i, (x, y))| format!("{}{},{}", if i == 0 { 'M' } else { 'L' }, n(*x), n(*y)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lignes superposées sur la même échelle (`sparkline`).
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn sparkline(lines: &[SparkLine<'_>], spec: &Spark<'_>) -> String {
    let (width, height) = spec.size;
    let pad = spec.pad;
    let mut all = lines.iter().flat_map(|line| line.values.iter().copied());
    let (low, high) = spec.y_domain.unwrap_or_else(|| match all.next() {
        Some(first) => all.fold((first, first), |(lo, hi), v| (lo.min(v), hi.max(v))),
        None => (0.0, 1.0),
    });
    // `_scale((low, high), height - pad, pad)`.
    let span = if high - low == 0.0 { 1.0 } else { high - low };
    let (start, end) = (height - pad, pad);
    let sy = |value: f64| start + (value - low) / span * (end - start);
    let desc = if spec.desc.is_empty() {
        spec.title
    } else {
        spec.desc
    };
    let uid = spec.uid;
    let mut out = format!(
        "<svg class=\"spark\" viewBox=\"0 0 {} {}\" role=\"img\" aria-labelledby=\"{uid}-t {uid}-d\">\
         <title id=\"{uid}-t\">{}</title><desc id=\"{uid}-d\">{}</desc>",
        g(width),
        g(height),
        esc(spec.title),
        esc(desc),
    );
    if let Some(baseline) = spec.baseline {
        let y = n(sy(baseline));
        let _ = write!(
            out,
            "<line class=\"spark-base\" x1=\"0\" x2=\"{}\" y1=\"{y}\" y2=\"{y}\"/>",
            g(width)
        );
    }
    for line in lines {
        if line.values.len() < 2 {
            continue;
        }
        let last = (line.values.len() - 1) as f64;
        let points: Vec<(f64, f64)> = line
            .values
            .iter()
            .enumerate()
            .map(|(i, v)| (i as f64 * width / last, sy(v.max(low).min(high))))
            .collect();
        let dash = if line.dashed {
            ";stroke-dasharray:4 4"
        } else {
            ""
        };
        let trace = if line.dashed {
            String::new()
        } else {
            format!(
                " data-trace=\"{}\" data-delay=\"{}\"",
                spec.trace_ms, spec.delay_ms
            )
        };
        let fade = if line.dashed {
            format!(" data-fade=\"1\" data-delay=\"{}\"", spec.delay_ms + 600)
        } else {
            String::new()
        };
        let pen = if line.color.starts_with("var(") {
            String::new()
        } else {
            format!(" data-pen=\"{}\"", esc(line.color))
        };
        let _ = write!(
            out,
            "<path class=\"spark-line\"{trace}{fade} d=\"{}\"{pen} style=\"stroke:{};stroke-width:{}{dash}\"/>",
            path(&points),
            esc(line.color),
            g(line.width),
        );
    }
    out.push_str("</svg>");
    out
}

/// Repère d'un axe : filet (`color`, `dash`) et libellé (`Tick`).
#[derive(Debug, Clone, PartialEq)]
pub struct Tick<'a> {
    /// Position, dans l'unité de l'axe.
    pub value: f64,
    /// Libellé ; vide : pas de texte.
    pub label: String,
    /// Couleur du filet.
    pub color: &'a str,
    /// Pointillé du filet ; vide : plein.
    pub dash: &'a str,
}

impl Tick<'_> {
    /// Un repère de texte seul, aux couleurs par défaut (`var(--rule)`).
    #[must_use]
    pub fn new(value: f64, label: impl Into<String>) -> Self {
        Self {
            value,
            label: label.into(),
            color: "var(--rule)",
            dash: "",
        }
    }
}

/// Bande de fond entre deux valeurs de l'axe vertical (`Band`).
#[derive(Debug, Clone, PartialEq)]
pub struct Band<'a> {
    /// Bas de la bande.
    pub lo: f64,
    /// Haut de la bande.
    pub hi: f64,
    /// Couleur de remplissage.
    pub color: &'a str,
}

/// Une courbe (`Series`) : points dans les unités des domaines, dégradé de gauche à droite.
#[derive(Debug, Clone, PartialEq)]
pub struct Series<'a> {
    /// Les points `(x, y)`.
    pub points: &'a [(f64, f64)],
    /// Les couleurs du dégradé.
    pub stops: &'a [&'a str],
    /// Épaisseur du trait.
    pub width: f64,
    /// Aire sous la courbe.
    pub area: bool,
    /// Durée du tracé, en ms.
    pub trace_ms: i64,
    /// Délai du tracé, en ms.
    pub delay_ms: i64,
    /// Dernier point lumineux et son étiquette ; vide : aucun.
    pub end_label: String,
}

/// Repère posé sur la courbe (`Mark`).
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// Position horizontale.
    pub x: f64,
    /// Position verticale.
    pub y: f64,
    /// Couleur.
    pub color: String,
    /// Libellé.
    pub label: String,
    /// Au-dessus de la courbe.
    pub above: bool,
}

/// Réglages d'une courbe (arguments de `line_chart`).
#[derive(Debug, Clone, PartialEq)]
pub struct Chart<'a> {
    /// Taille : largeur, hauteur.
    pub size: (f64, f64),
    /// Marges : gauche, haut, droite, bas.
    pub margin: (f64, f64, f64, f64),
    /// Domaine horizontal.
    pub x_domain: (f64, f64),
    /// Domaine vertical.
    pub y_domain: (f64, f64),
    /// Préfixe des identifiants du `SVG`.
    pub uid: &'a str,
    /// Titre.
    pub title: &'a str,
    /// Description.
    pub desc: &'a str,
    /// Repères de l'axe horizontal.
    pub x_ticks: Vec<Tick<'a>>,
    /// Repères de l'axe vertical.
    pub y_ticks: Vec<Tick<'a>>,
    /// Bandes de fond.
    pub bands: Vec<Band<'a>>,
    /// Repères posés sur la courbe.
    pub marks: Vec<Mark>,
}

/// `_scale(domain, start, end)`.
fn scale(domain: (f64, f64), start: f64, end: f64) -> impl Fn(f64) -> f64 {
    let (low, high) = domain;
    let span = if high - low == 0.0 { 1.0 } else { high - low };
    move |value| start + (value - low) / span * (end - start)
}

/// Dernier point lumineux et son étiquette, rabattue à gauche près du bord droit (`_end_point`).
fn end_point(out: &mut String, (x, y): (f64, f64), label: &str, delay: i64, width: f64) {
    #[allow(clippy::cast_precision_loss)]
    let length = label.chars().count() as f64;
    let boxed = length * 7.6 + 26.0;
    let box_x = (x - boxed + 20.0).min(width - boxed - 4.0).max(4.0);
    let _ = write!(
        out,
        "<circle class=\"ch-end\" data-pop=\"1\" data-delay=\"{delay}\" cx=\"{}\" cy=\"{}\" r=\"9\"/>\
         <g data-fade=\"1\" data-delay=\"{}\"><rect class=\"ch-label-box\" x=\"{}\" y=\"{}\" \
         width=\"{}\" height=\"30\" rx=\"4\"/><text class=\"ch-label\" x=\"{}\" y=\"{}\">{}</text></g>",
        n(x),
        n(y),
        delay + 100,
        n(box_x),
        n(y - 50.0),
        n(boxed),
        n(box_x + 13.0),
        n(y - 30.0),
        esc(label),
    );
}

/// Courbes sur deux axes, avec bandes, filets gradués, repères et dernier point lumineux
/// (`line_chart`). Une série de moins de deux points n'est pas tracée.
#[must_use]
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::too_many_lines,
    reason = "port ligne à ligne de `line_chart` ; les durées tiennent dans f64"
)]
pub fn line_chart(series: &[Series<'_>], chart: &Chart<'_>) -> String {
    let (width, height) = chart.size;
    let (left, top, right, bottom) = chart.margin;
    let uid = chart.uid;
    let sx = scale(chart.x_domain, left, width - right);
    let sy = scale(chart.y_domain, height - bottom, top);
    let plot_bottom = height - bottom;
    let mut out = format!(
        "<svg class=\"chart\" viewBox=\"0 0 {} {}\" role=\"img\" aria-labelledby=\"{uid}-t {uid}-d\">\
         <title id=\"{uid}-t\">{}</title><desc id=\"{uid}-d\">{}</desc>",
        g(width),
        g(height),
        esc(chart.title),
        esc(chart.desc),
    );
    let drawn: Vec<(usize, &Series<'_>)> = series
        .iter()
        .enumerate()
        .filter(|(_, s)| s.points.len() >= 2)
        .collect();
    out.push_str("<defs>");
    for (i, s) in &drawn {
        let last = (s.stops.len().max(2) - 1) as f64;
        let mut stops = String::new();
        for (j, color) in s.stops.iter().enumerate() {
            let _ = write!(
                stops,
                "<stop offset=\"{}\" style=\"stop-color:{}\"/>",
                g(j as f64 / last),
                esc(color)
            );
        }
        let _ = write!(
            out,
            "<linearGradient id=\"{uid}-g{i}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" x2=\"{}\" \
             y1=\"0\" y2=\"0\">{stops}</linearGradient>",
            n(left),
            n(width - right),
        );
        if s.area {
            let _ = write!(
                out,
                "<linearGradient id=\"{uid}-a{i}\" gradientUnits=\"userSpaceOnUse\" x1=\"0\" x2=\"0\" \
                 y1=\"{}\" y2=\"{}\"><stop offset=\"0\" style=\"stop-color:{};stop-opacity:.28\"/>\
                 <stop offset=\"1\" style=\"stop-color:{};stop-opacity:0\"/></linearGradient>",
                n(top),
                n(plot_bottom),
                esc(s.stops[s.stops.len() / 2]),
                esc(s.stops[0]),
            );
        }
    }
    out.push_str("</defs>");

    for band in &chart.bands {
        let (lo, hi) = (band.lo.max(chart.y_domain.0), band.hi.min(chart.y_domain.1));
        if hi > lo {
            let _ = write!(
                out,
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" style=\"fill:{}\"/>",
                g(left),
                n(sy(hi)),
                g(width - left - right),
                n(sy(lo) - sy(hi)),
                esc(band.color),
            );
        }
    }
    for tick in &chart.y_ticks {
        let y = sy(tick.value);
        let dash = if tick.dash.is_empty() {
            String::new()
        } else {
            format!(";stroke-dasharray:{}", esc(tick.dash))
        };
        let _ = write!(
            out,
            "<line x1=\"{}\" x2=\"{}\" y1=\"{}\" y2=\"{}\" style=\"stroke:{}{dash}\"/>",
            g(left),
            g(width - right),
            n(y),
            n(y),
            esc(tick.color),
        );
        if !tick.label.is_empty() {
            let _ = write!(
                out,
                "<text class=\"ch-tick\" x=\"{}\" y=\"{}\" text-anchor=\"end\" \
                 style=\"fill:var(--muted-2)\">{}</text>",
                g(left - 12.0),
                n(y + 4.0),
                esc(&tick.label),
            );
        }
    }
    for tick in &chart.x_ticks {
        let _ = write!(
            out,
            "<text class=\"ch-tick\" x=\"{}\" y=\"{}\" text-anchor=\"middle\" \
             style=\"fill:var(--muted-2)\">{}</text>",
            n(sx(tick.value)),
            g(plot_bottom + 30.0),
            esc(&tick.label),
        );
    }

    for (i, s) in &drawn {
        let points: Vec<(f64, f64)> = s.points.iter().map(|&(x, y)| (sx(x), sy(y))).collect();
        let line = path(&points);
        let (first, last) = (points[0], points[points.len() - 1]);
        if s.area {
            let _ = write!(
                out,
                "<path data-fade=\"1\" data-delay=\"{}\" d=\"{line} L{},{} L{},{} Z\" \
                 style=\"fill:url(#{uid}-a{i})\"/>",
                s.delay_ms + s.trace_ms - 500,
                n(last.0),
                n(plot_bottom),
                n(first.0),
                n(plot_bottom),
            );
        }
        let _ = write!(
            out,
            "<path class=\"ch-line\" data-trace=\"{}\" data-delay=\"{}\" d=\"{line}\" \
             style=\"stroke:url(#{uid}-g{i});stroke-width:{}\"/>",
            s.trace_ms,
            s.delay_ms,
            g(s.width),
        );
        let span = if last.0 - first.0 == 0.0 {
            1.0
        } else {
            last.0 - first.0
        };
        for (j, &(x, y)) in points.iter().enumerate() {
            let when = (s.delay_ms as f64 + (x - first.0) / span * s.trace_ms as f64) as i64;
            if j == points.len() - 1 && !s.end_label.is_empty() {
                end_point(&mut out, (x, y), &s.end_label, when, width);
            }
        }
    }

    let (x0, x1) = (sx(chart.x_domain.0), sx(chart.x_domain.1));
    for mark in &chart.marks {
        let (x, y) = (sx(mark.x), sy(mark.y));
        let offset = if mark.above { -22.0 } else { 28.0 };
        let label = if mark.label.is_empty() {
            String::new()
        } else {
            format!(
                "<text class=\"ch-mark-label\" x=\"{}\" y=\"{}\" text-anchor=\"middle\" \
                 style=\"fill:{}\">{}</text>",
                n(x),
                n(y + offset),
                esc(&mark.color),
                esc(&mark.label),
            )
        };
        let range = if x1 - x0 == 0.0 { 1.0 } else { x1 - x0 };
        let when = (300.0 + (x - x0) / range * 2600.0) as i64;
        let _ = write!(
            out,
            "<g class=\"ch-mark\" data-pop=\"1\" data-delay=\"{when}\"><circle cx=\"{}\" cy=\"{}\" \
             r=\"7\" style=\"stroke:{}\"/>{label}</g>",
            n(x),
            n(y),
            esc(&mark.color),
        );
    }
    out.push_str("</svg>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec<'a>() -> Spark<'a> {
        Spark {
            size: (392.0, 70.0),
            uid: "spark-test",
            title: "Titre <&>",
            desc: "",
            y_domain: None,
            baseline: None,
            trace_ms: 1800,
            delay_ms: 500,
            pad: 4.0,
        }
    }

    #[test]
    fn une_ligne_pleine_est_tracee_de_gauche_a_droite() {
        let line = SparkLine {
            values: &[10.0, 20.0, 15.0],
            color: "oklch(0.8 0.1 165)",
            dashed: false,
            width: 1.8,
        };
        assert_eq!(
            sparkline(&[line], &spec()),
            "<svg class=\"spark\" viewBox=\"0 0 392 70\" role=\"img\" \
             aria-labelledby=\"spark-test-t spark-test-d\"><title id=\"spark-test-t\">Titre &lt;&amp;&gt;</title>\
             <desc id=\"spark-test-d\">Titre &lt;&amp;&gt;</desc>\
             <path class=\"spark-line\" data-trace=\"1800\" data-delay=\"500\" \
             d=\"M0.0,66.0 L196.0,4.0 L392.0,35.0\" data-pen=\"oklch(0.8 0.1 165)\" \
             style=\"stroke:oklch(0.8 0.1 165);stroke-width:1.8\"/></svg>"
        );
    }

    #[test]
    fn pointille_filet_et_domaine_imposes() {
        let line = SparkLine {
            values: &[-5.0, 0.0, 9.0],
            color: "var(--copper)",
            dashed: true,
            width: 2.0,
        };
        let spec = Spark {
            y_domain: Some((-1.0, 1.0)),
            baseline: Some(0.0),
            ..spec()
        };
        let svg = sparkline(&[line], &spec);
        // Valeurs bornées au domaine ; filet au milieu ; ni tracé ni plume, mais un fondu.
        assert!(
            svg.contains(
                "<line class=\"spark-base\" x1=\"0\" x2=\"392\" y1=\"35.0\" y2=\"35.0\"/>"
            )
        );
        assert!(svg.contains("d=\"M0.0,66.0 L196.0,35.0 L392.0,4.0\""));
        assert!(svg.contains(" data-fade=\"1\" data-delay=\"1100\""));
        assert!(!svg.contains("data-trace") && !svg.contains("data-pen"));
        assert!(svg.contains("style=\"stroke:var(--copper);stroke-width:2;stroke-dasharray:4 4\""));
    }

    #[test]
    fn une_ligne_d_une_valeur_n_est_pas_tracee() {
        let line = SparkLine {
            values: &[3.0],
            color: "var(--mint)",
            dashed: false,
            width: 2.0,
        };
        assert!(!sparkline(&[line], &spec()).contains("<path"));
        assert!(sparkline(&[], &spec()).ends_with("</svg>"));
    }
}
