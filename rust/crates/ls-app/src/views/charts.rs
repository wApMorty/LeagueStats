//! Graphiques `SVG` (`src/client/charts.py`) : des chaînes au caractère près comme celles du Python,
//! que l'écran pose telles quelles. `sparkline` (accueil), `line_chart` (écrans « En partie » et Parties),
//! `bar_chart` et `reliability_chart` (écrans Progression et Calibration), `diverging` (barres du classement).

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
    /// Couleur du libellé.
    pub label_color: &'a str,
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
            label_color: "var(--muted-2)",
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
    /// Un point sur chaque valeur (le dernier garde son étiquette, s'il en a une).
    pub dots: bool,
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
                 style=\"fill:{}\">{}</text>",
                g(left - 12.0),
                n(y + 4.0),
                esc(tick.label_color),
                esc(&tick.label),
            );
        }
    }
    for tick in &chart.x_ticks {
        let _ = write!(
            out,
            "<text class=\"ch-tick\" x=\"{}\" y=\"{}\" text-anchor=\"middle\" \
             style=\"fill:{}\">{}</text>",
            n(sx(tick.value)),
            g(plot_bottom + 30.0),
            esc(tick.label_color),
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
            } else if s.dots {
                let _ = write!(
                    out,
                    "<circle class=\"ch-dot\" data-fade=\"1\" data-delay=\"{when}\" cx=\"{}\" \
                     cy=\"{}\" r=\"4\" style=\"stroke:{}\"/>",
                    n(x),
                    n(y),
                    esc(s.stops[s.stops.len() / 2]),
                );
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

/// L'ouverture d'un `SVG` : son titre et sa description (`_open`).
fn open_svg(size: (f64, f64), uid: &str, title: &str, desc: &str) -> String {
    format!(
        "<svg class=\"chart\" viewBox=\"0 0 {} {}\" role=\"img\" aria-labelledby=\"{uid}-t {uid}-d\">\
         <title id=\"{uid}-t\">{}</title><desc id=\"{uid}-d\">{}</desc>",
        g(size.0),
        g(size.1),
        esc(title),
        esc(desc),
    )
}

/// Réglages d'un histogramme divergent (arguments de `bar_chart`).
#[derive(Debug, Clone, PartialEq)]
pub struct Bars<'a> {
    /// Taille : largeur, hauteur.
    pub size: (f64, f64),
    /// Préfixe des identifiants du `SVG`.
    pub uid: &'a str,
    /// Titre.
    pub title: &'a str,
    /// Description.
    pub desc: &'a str,
    /// Libellé de chaque barre (son infobulle) ; sa valeur signée à défaut.
    pub labels: Option<&'a [String]>,
    /// Espace entre deux barres.
    pub gap: f64,
    /// Délai de la première barre, en ms.
    pub delay_ms: i64,
}

/// `f"{value:+g}"` : le signe est toujours écrit.
fn signed_g(value: f64) -> String {
    if value.is_sign_negative() {
        // `g` écrit « 0 » pour -0.0, le Python « -0 ».
        return if value == 0.0 {
            "-0".to_owned()
        } else {
            g(value)
        };
    }
    format!("+{}", g(value))
}

/// Histogramme divergent autour d'une ligne médiane : hausse en menthe vers le haut, baisse en rose vers
/// le bas, hauteurs proportionnelles à la plus grande valeur absolue (`bar_chart`).
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn bar_chart(values: &[f64], spec: &Bars<'_>) -> String {
    let (width, height) = spec.size;
    let middle = height / 2.0;
    let top_bar = middle - 2.0;
    let biggest = values.iter().fold(0.0_f64, |top, v| top.max(v.abs()));
    let biggest = if biggest == 0.0 { 1.0 } else { biggest };
    let count = values.len().max(1) as f64;
    let slot = (width - spec.gap * (count - 1.0)) / count;
    let mut out = open_svg(spec.size, spec.uid, spec.title, spec.desc);
    let _ = write!(
        out,
        "<line class=\"ch-axis\" x1=\"0\" x2=\"{}\" y1=\"{}\" y2=\"{}\"/>",
        g(width),
        n(middle),
        n(middle),
    );
    for (i, &value) in values.iter().enumerate() {
        let bar = (value.abs() / biggest * top_bar).max(1.0);
        let positive = value >= 0.0;
        let label = spec
            .labels
            .and_then(|labels| labels.get(i))
            .map_or_else(|| signed_g(value), Clone::clone);
        let _ = write!(
            out,
            "<rect class=\"ch-bar {}\" data-bar=\"y\" data-delay=\"{}\" x=\"{}\" y=\"{}\" \
             width=\"{}\" height=\"{}\" rx=\"3\"><title>{}</title></rect>",
            if positive { "ch-pos" } else { "ch-neg" },
            spec.delay_ms + i64::try_from(i).unwrap_or(0) * 40,
            n(i as f64 * (slot + spec.gap)),
            n(if positive { middle - bar } else { middle }),
            n(slot),
            n(bar),
            esc(&label),
        );
    }
    out.push_str("</svg>");
    out
}

/// Réglages d'un diagramme de fiabilité (arguments de `reliability_chart`).
#[derive(Debug, Clone, PartialEq)]
pub struct Reliability<'a> {
    /// Taille : largeur, hauteur.
    pub size: (f64, f64),
    /// Préfixe des identifiants du `SVG`.
    pub uid: &'a str,
    /// Titre.
    pub title: &'a str,
    /// Description.
    pub desc: &'a str,
    /// Marges : gauche, haut, droite, bas.
    pub margin: (f64, f64, f64, f64),
}

/// Marges par défaut d'un diagramme de fiabilité (`margin` de `reliability_chart`).
pub const RELIABILITY_MARGIN: (f64, f64, f64, f64) = (64.0, 24.0, 24.0, 56.0);

/// Diagramme de fiabilité : probabilité prédite (x) contre fréquence observée (y), de 0 à 1.
/// `points` : `(prédite moyenne, observée, parties)` par classe non vide (`reliability_chart`).
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn reliability_chart(points: &[(f64, f64, i64)], spec: &Reliability<'_>) -> String {
    let (width, height) = spec.size;
    let (left, top, right, bottom) = spec.margin;
    let sx = scale((0.0, 1.0), left, width - right);
    let sy = scale((0.0, 1.0), height - bottom, top);
    let mut out = open_svg(spec.size, spec.uid, spec.title, spec.desc);
    for i in (0..11).step_by(2) {
        let value = f64::from(i) / 10.0;
        let (x, y) = (n(sx(value)), n(sy(value)));
        let percent = (value * 100.0).round_ties_even();
        let _ = write!(
            out,
            "<line class=\"ch-grid\" x1=\"{}\" x2=\"{}\" y1=\"{y}\" y2=\"{y}\"/>\
             <line class=\"ch-grid\" x1=\"{x}\" x2=\"{x}\" y1=\"{}\" y2=\"{}\"/>\
             <text class=\"ch-tick\" x=\"{}\" y=\"{}\" text-anchor=\"end\">{percent} %</text>\
             <text class=\"ch-tick\" x=\"{x}\" y=\"{}\" text-anchor=\"middle\">{percent} %</text>",
            g(left),
            g(width - right),
            g(top),
            g(height - bottom),
            g(left - 10.0),
            n(sy(value) + 4.0),
            g(height - bottom + 24.0),
        );
    }
    let _ = write!(
        out,
        "<line class=\"ch-diag\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>",
        n(sx(0.0)),
        n(sy(0.0)),
        n(sx(1.0)),
        n(sy(1.0)),
    );
    let coords: Vec<(f64, f64)> = points.iter().map(|&(p, o, _)| (sx(p), sy(o))).collect();
    if coords.len() >= 2 {
        let _ = write!(
            out,
            "<path class=\"ch-line\" data-trace=\"1600\" data-delay=\"300\" d=\"{}\" \
             style=\"stroke:var(--gold);stroke-width:2.4\"/>",
            path(&coords),
        );
    }
    let biggest = points.iter().map(|&(_, _, n)| n).max().unwrap_or(1);
    let biggest = if biggest == 0 { 1 } else { biggest };
    for (&(x, y), &(predicted, observed, count)) in coords.iter().zip(points) {
        let radius = 4.0 + 7.0 * (count as f64 / biggest as f64).sqrt();
        let _ = write!(
            out,
            "<circle class=\"ch-dot ch-dot-solid\" data-fade=\"1\" data-delay=\"900\" cx=\"{}\" \
             cy=\"{}\" r=\"{}\"><title>prédit {:.0} %, observé {:.0} %, {count} partie{}</title></circle>",
            n(x),
            n(y),
            n(radius),
            predicted * 100.0,
            observed * 100.0,
            if count > 1 { "s" } else { "" },
        );
    }
    out.push_str("</svg>");
    out
}

/// `(gauche, largeur)` en % d'une barre divergente centrée : `scale` est la valeur qui remplit une
/// demi-largeur ; une valeur positive part du centre vers la droite, une négative vers la gauche
/// (`diverging`).
#[must_use]
pub fn diverging(value: f64, scale: f64, half: f64) -> (f64, f64) {
    let scale = if scale == 0.0 { 1.0 } else { scale };
    let width = half.min(value.abs() / scale * half);
    (if value >= 0.0 { half } else { half - width }, width)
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

    fn bars(size: (f64, f64), labels: Option<&[String]>) -> Bars<'_> {
        Bars {
            size,
            uid: "b",
            title: "T",
            desc: "D",
            labels,
            gap: 10.0,
            delay_ms: 700,
        }
    }

    fn reliability<'a>() -> Reliability<'a> {
        Reliability {
            size: (620.0, 520.0),
            uid: "r",
            title: "T",
            desc: "D",
            margin: RELIABILITY_MARGIN,
        }
    }

    #[test]
    fn un_histogramme_vide_n_a_que_son_axe() {
        let spec = Bars {
            title: "T <x>",
            ..bars((300.0, 100.0), None)
        };
        assert_eq!(
            bar_chart(&[], &spec),
            "<svg class=\"chart\" viewBox=\"0 0 300 100\" role=\"img\" aria-labelledby=\"b-t b-d\"><title id=\"b-t\">T &lt;x&gt;</title><desc id=\"b-d\">D</desc><line class=\"ch-axis\" x1=\"0\" x2=\"300\" y1=\"50.0\" y2=\"50.0\"/></svg>"
        );
    }

    #[test]
    fn des_valeurs_nulles_gardent_une_barre_d_un_pixel() {
        assert_eq!(
            bar_chart(&[0.0, 0.0], &bars((300.0, 100.0), None)),
            "<svg class=\"chart\" viewBox=\"0 0 300 100\" role=\"img\" aria-labelledby=\"b-t b-d\"><title id=\"b-t\">T</title><desc id=\"b-d\">D</desc><line class=\"ch-axis\" x1=\"0\" x2=\"300\" y1=\"50.0\" y2=\"50.0\"/><rect class=\"ch-bar ch-pos\" data-bar=\"y\" data-delay=\"700\" x=\"0.0\" y=\"49.0\" width=\"145.0\" height=\"1.0\" rx=\"3\"><title>+0</title></rect><rect class=\"ch-bar ch-pos\" data-bar=\"y\" data-delay=\"740\" x=\"155.0\" y=\"49.0\" width=\"145.0\" height=\"1.0\" rx=\"3\"><title>+0</title></rect></svg>"
        );
    }

    #[test]
    fn un_histogramme_porte_ses_libelles_ou_ses_valeurs_signees() {
        let labels = ["a".to_owned(), "b&".to_owned(), "c".to_owned()];
        assert_eq!(
            bar_chart(&[2.5, -5.0, 0.5], &bars((301.0, 100.0), Some(&labels))),
            "<svg class=\"chart\" viewBox=\"0 0 301 100\" role=\"img\" aria-labelledby=\"b-t b-d\"><title id=\"b-t\">T</title><desc id=\"b-d\">D</desc><line class=\"ch-axis\" x1=\"0\" x2=\"301\" y1=\"50.0\" y2=\"50.0\"/><rect class=\"ch-bar ch-pos\" data-bar=\"y\" data-delay=\"700\" x=\"0.0\" y=\"26.0\" width=\"93.7\" height=\"24.0\" rx=\"3\"><title>a</title></rect><rect class=\"ch-bar ch-neg\" data-bar=\"y\" data-delay=\"740\" x=\"103.7\" y=\"50.0\" width=\"93.7\" height=\"48.0\" rx=\"3\"><title>b&amp;</title></rect><rect class=\"ch-bar ch-pos\" data-bar=\"y\" data-delay=\"780\" x=\"207.3\" y=\"45.2\" width=\"93.7\" height=\"4.8\" rx=\"3\"><title>c</title></rect></svg>"
        );
        assert_eq!(
            bar_chart(&[2.5, -5.0, -0.0], &bars((301.0, 100.0), None)),
            "<svg class=\"chart\" viewBox=\"0 0 301 100\" role=\"img\" aria-labelledby=\"b-t b-d\"><title id=\"b-t\">T</title><desc id=\"b-d\">D</desc><line class=\"ch-axis\" x1=\"0\" x2=\"301\" y1=\"50.0\" y2=\"50.0\"/><rect class=\"ch-bar ch-pos\" data-bar=\"y\" data-delay=\"700\" x=\"0.0\" y=\"26.0\" width=\"93.7\" height=\"24.0\" rx=\"3\"><title>+2.5</title></rect><rect class=\"ch-bar ch-neg\" data-bar=\"y\" data-delay=\"740\" x=\"103.7\" y=\"50.0\" width=\"93.7\" height=\"48.0\" rx=\"3\"><title>-5</title></rect><rect class=\"ch-bar ch-pos\" data-bar=\"y\" data-delay=\"780\" x=\"207.3\" y=\"49.0\" width=\"93.7\" height=\"1.0\" rx=\"3\"><title>-0</title></rect></svg>"
        );
    }

    #[test]
    fn un_diagramme_sans_point_n_a_que_sa_grille_et_sa_diagonale() {
        assert_eq!(
            reliability_chart(&[], &reliability()),
            "<svg class=\"chart\" viewBox=\"0 0 620 520\" role=\"img\" aria-labelledby=\"r-t r-d\"><title id=\"r-t\">T</title><desc id=\"r-d\">D</desc><line class=\"ch-grid\" x1=\"64\" x2=\"596\" y1=\"464.0\" y2=\"464.0\"/><line class=\"ch-grid\" x1=\"64.0\" x2=\"64.0\" y1=\"24\" y2=\"464\"/><text class=\"ch-tick\" x=\"54\" y=\"468.0\" text-anchor=\"end\">0 %</text><text class=\"ch-tick\" x=\"64.0\" y=\"488\" text-anchor=\"middle\">0 %</text><line class=\"ch-grid\" x1=\"64\" x2=\"596\" y1=\"376.0\" y2=\"376.0\"/><line class=\"ch-grid\" x1=\"170.4\" x2=\"170.4\" y1=\"24\" y2=\"464\"/><text class=\"ch-tick\" x=\"54\" y=\"380.0\" text-anchor=\"end\">20 %</text><text class=\"ch-tick\" x=\"170.4\" y=\"488\" text-anchor=\"middle\">20 %</text><line class=\"ch-grid\" x1=\"64\" x2=\"596\" y1=\"288.0\" y2=\"288.0\"/><line class=\"ch-grid\" x1=\"276.8\" x2=\"276.8\" y1=\"24\" y2=\"464\"/><text class=\"ch-tick\" x=\"54\" y=\"292.0\" text-anchor=\"end\">40 %</text><text class=\"ch-tick\" x=\"276.8\" y=\"488\" text-anchor=\"middle\">40 %</text><line class=\"ch-grid\" x1=\"64\" x2=\"596\" y1=\"200.0\" y2=\"200.0\"/><line class=\"ch-grid\" x1=\"383.2\" x2=\"383.2\" y1=\"24\" y2=\"464\"/><text class=\"ch-tick\" x=\"54\" y=\"204.0\" text-anchor=\"end\">60 %</text><text class=\"ch-tick\" x=\"383.2\" y=\"488\" text-anchor=\"middle\">60 %</text><line class=\"ch-grid\" x1=\"64\" x2=\"596\" y1=\"112.0\" y2=\"112.0\"/><line class=\"ch-grid\" x1=\"489.6\" x2=\"489.6\" y1=\"24\" y2=\"464\"/><text class=\"ch-tick\" x=\"54\" y=\"116.0\" text-anchor=\"end\">80 %</text><text class=\"ch-tick\" x=\"489.6\" y=\"488\" text-anchor=\"middle\">80 %</text><line class=\"ch-grid\" x1=\"64\" x2=\"596\" y1=\"24.0\" y2=\"24.0\"/><line class=\"ch-grid\" x1=\"596.0\" x2=\"596.0\" y1=\"24\" y2=\"464\"/><text class=\"ch-tick\" x=\"54\" y=\"28.0\" text-anchor=\"end\">100 %</text><text class=\"ch-tick\" x=\"596.0\" y=\"488\" text-anchor=\"middle\">100 %</text><line class=\"ch-diag\" x1=\"64.0\" y1=\"464.0\" x2=\"596.0\" y2=\"24.0\"/></svg>"
        );
    }

    #[test]
    fn un_diagramme_trace_sa_courbe_et_le_rayon_suit_les_parties() {
        let points = [(0.3, 0.25, 1), (0.55, 0.6, 12), (0.8, 0.9, 4)];
        assert_eq!(
            reliability_chart(&points, &reliability()),
            "<svg class=\"chart\" viewBox=\"0 0 620 520\" role=\"img\" aria-labelledby=\"r-t r-d\"><title id=\"r-t\">T</title><desc id=\"r-d\">D</desc><line class=\"ch-grid\" x1=\"64\" x2=\"596\" y1=\"464.0\" y2=\"464.0\"/><line class=\"ch-grid\" x1=\"64.0\" x2=\"64.0\" y1=\"24\" y2=\"464\"/><text class=\"ch-tick\" x=\"54\" y=\"468.0\" text-anchor=\"end\">0 %</text><text class=\"ch-tick\" x=\"64.0\" y=\"488\" text-anchor=\"middle\">0 %</text><line class=\"ch-grid\" x1=\"64\" x2=\"596\" y1=\"376.0\" y2=\"376.0\"/><line class=\"ch-grid\" x1=\"170.4\" x2=\"170.4\" y1=\"24\" y2=\"464\"/><text class=\"ch-tick\" x=\"54\" y=\"380.0\" text-anchor=\"end\">20 %</text><text class=\"ch-tick\" x=\"170.4\" y=\"488\" text-anchor=\"middle\">20 %</text><line class=\"ch-grid\" x1=\"64\" x2=\"596\" y1=\"288.0\" y2=\"288.0\"/><line class=\"ch-grid\" x1=\"276.8\" x2=\"276.8\" y1=\"24\" y2=\"464\"/><text class=\"ch-tick\" x=\"54\" y=\"292.0\" text-anchor=\"end\">40 %</text><text class=\"ch-tick\" x=\"276.8\" y=\"488\" text-anchor=\"middle\">40 %</text><line class=\"ch-grid\" x1=\"64\" x2=\"596\" y1=\"200.0\" y2=\"200.0\"/><line class=\"ch-grid\" x1=\"383.2\" x2=\"383.2\" y1=\"24\" y2=\"464\"/><text class=\"ch-tick\" x=\"54\" y=\"204.0\" text-anchor=\"end\">60 %</text><text class=\"ch-tick\" x=\"383.2\" y=\"488\" text-anchor=\"middle\">60 %</text><line class=\"ch-grid\" x1=\"64\" x2=\"596\" y1=\"112.0\" y2=\"112.0\"/><line class=\"ch-grid\" x1=\"489.6\" x2=\"489.6\" y1=\"24\" y2=\"464\"/><text class=\"ch-tick\" x=\"54\" y=\"116.0\" text-anchor=\"end\">80 %</text><text class=\"ch-tick\" x=\"489.6\" y=\"488\" text-anchor=\"middle\">80 %</text><line class=\"ch-grid\" x1=\"64\" x2=\"596\" y1=\"24.0\" y2=\"24.0\"/><line class=\"ch-grid\" x1=\"596.0\" x2=\"596.0\" y1=\"24\" y2=\"464\"/><text class=\"ch-tick\" x=\"54\" y=\"28.0\" text-anchor=\"end\">100 %</text><text class=\"ch-tick\" x=\"596.0\" y=\"488\" text-anchor=\"middle\">100 %</text><line class=\"ch-diag\" x1=\"64.0\" y1=\"464.0\" x2=\"596.0\" y2=\"24.0\"/><path class=\"ch-line\" data-trace=\"1600\" data-delay=\"300\" d=\"M223.6,354.0 L356.6,200.0 L489.6,68.0\" style=\"stroke:var(--gold);stroke-width:2.4\"/><circle class=\"ch-dot ch-dot-solid\" data-fade=\"1\" data-delay=\"900\" cx=\"223.6\" cy=\"354.0\" r=\"6.0\"><title>prédit 30 %, observé 25 %, 1 partie</title></circle><circle class=\"ch-dot ch-dot-solid\" data-fade=\"1\" data-delay=\"900\" cx=\"356.6\" cy=\"200.0\" r=\"11.0\"><title>prédit 55 %, observé 60 %, 12 parties</title></circle><circle class=\"ch-dot ch-dot-solid\" data-fade=\"1\" data-delay=\"900\" cx=\"489.6\" cy=\"68.0\" r=\"8.0\"><title>prédit 80 %, observé 90 %, 4 parties</title></circle></svg>"
        );
        // Un seul point : aucun trait, un cercle.
        let one = reliability_chart(&points[..1], &reliability());
        assert!(!one.contains("<path") && one.contains("r=\"11.0\""));
    }

    #[test]
    fn la_barre_divergente_part_du_centre_et_remplit_la_demi_largeur_au_plus() {
        assert_eq!(diverging(0.0, 0.0, 50.0), (50.0, 0.0));
        assert_eq!(diverging(-3.0, 6.0, 50.0), (25.0, 25.0));
        assert_eq!(diverging(9.0, 6.0, 50.0), (50.0, 50.0));
        assert_eq!(diverging(2.5, 10.0, 50.0), (50.0, 12.5));
    }
}
