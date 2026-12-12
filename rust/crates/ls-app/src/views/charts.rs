//! Graphiques `SVG` (`src/client/charts.py`) : des chaînes au caractère près comme celles du Python,
//! que l'écran pose telles quelles. Ici `sparkline` seulement ; `line_chart` vient avec l'écran
//! « En partie ».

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

/// `f"{value:g}"` pour les réglages (tailles, épaisseurs : quelques chiffres significatifs).
fn g(value: f64) -> String {
    format!("{value}")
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
