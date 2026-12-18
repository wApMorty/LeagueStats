//! L'écran Rang : courbes par file, histogramme des LP par partie, cartes par file (`rank_view` de
//! `src/client/data.py`, SPEC-21 §4.4). Une file sous `RANK_MIN_PHOTOS` photos n'a pas de courbe (l'ignorance
//! reste visible) ; la courbe omet les photos qui répètent leur voisine.

use ls_db::repo::ranks::RankShot;
use ls_domain::config::client::{
    RANK_BARS, RANK_BARS_SIZE, RANK_CHART_SIZE, RANK_MIN_PHOTOS, RANK_QUEUE_HUES, RANK_QUEUE_NAMES,
    RANK_QUEUE_STYLE, RANK_X_TICKS, TIERS,
};
use ls_domain::view::{QueueCard, RankBars, RankView};
use ls_model::coaching::progression::DIVISIONS;

use super::charts::{Band, Bars, Chart, Series, Tick, bar_chart, line_chart};
use super::home::{captured_s, queue_window, scale_of, tier_name};
use super::text::{date_fr, plural, signed};

/// Le palier de la graduation `value` de l'échelle continue (400 LP par palier), au plus le dernier.
fn tier_index(value: i64) -> usize {
    usize::try_from(value.div_euclid(400)).map_or(0, |index| index.min(TIERS.len() - 1))
}

/// Libellé d'une graduation de l'échelle continue (100 LP par division, 400 par palier) : « Émeraude II »,
/// « Maître 120 LP » (`scale_label`).
fn scale_label(value: i64) -> String {
    let index = tier_index(value);
    let within = value - i64::try_from(index).unwrap_or(0) * 400;
    let name = TIERS[index].1;
    let master = TIERS.iter().position(|(code, _, _)| *code == "MASTER");
    if master.is_some_and(|master| index >= master) {
        return if within == 0 {
            name.to_owned()
        } else {
            format!("{name} {within} LP")
        };
    }
    let division = DIVISIONS
        .get(usize::try_from(within / 100).unwrap_or(0))
        .copied()
        .unwrap_or("");
    format!("{name} {division}")
}

/// Retire une photo identique à celle d'avant et à celle d'après : un plateau ne change pas la courbe, et
/// chaque démarrage du Live Coach en prend une (`_distinct`).
fn distinct(points: &[(f64, i64)]) -> Vec<(f64, i64)> {
    points
        .iter()
        .enumerate()
        .filter(|&(i, point)| {
            !(0 < i
                && i + 1 < points.len()
                && points[i - 1].1 == point.1
                && point.1 == points[i + 1].1)
        })
        .map(|(_, point)| *point)
        .collect()
}

/// Un repère de l'axe des LP : valeur, libellé, couleur du filet, couleur du libellé.
type RankTick = (f64, String, String, String);

/// Le domaine vertical, ses repères et ses bandes de palier (début, fin, couleur).
type Axis = ((f64, f64), Vec<RankTick>, Vec<(f64, f64, String)>);

/// Domaine vertical arrondi à la centaine, graduations par division, bandes par palier (`_axis`).
fn axis(values: &[i64]) -> Axis {
    let min = values.iter().copied().min().unwrap_or(0);
    let max = values.iter().copied().max().unwrap_or(0);
    let low = ((min.div_euclid(100)) * 100 - 100).max(0);
    let high = ((max + 99).div_euclid(100)) * 100 + 100;
    let hue_of = |index: usize| TIERS[index.min(TIERS.len() - 1)].2;
    let ticks = (low..=high)
        .step_by(100)
        .map(|value| {
            let hue = hue_of(tier_index(value));
            let edge = value % 400 == 0;
            #[allow(clippy::cast_precision_loss)]
            (
                value as f64,
                scale_label(value),
                if edge {
                    "oklch(0.86 0.13 85 / 0.6)".to_owned()
                } else {
                    format!("oklch(0.78 0.12 {hue} / 0.16)")
                },
                format!("oklch(0.8 0.12 {hue})"),
            )
        })
        .collect();
    let bands = (low.div_euclid(400)..=high.div_euclid(400))
        .map(|index| {
            let hue = hue_of(usize::try_from(index).unwrap_or(0));
            #[allow(clippy::cast_precision_loss)]
            (
                (index * 400) as f64,
                ((index + 1) * 400) as f64,
                format!("oklch(0.76 0.13 {hue} / 0.07)"),
            )
        })
        .collect();
    #[allow(clippy::cast_precision_loss)]
    ((low as f64, high as f64), ticks, bands)
}

/// La carte d'une file : son rang à la dernière photo, ses victoires, sa variation (`_queue_card`).
fn queue_card(queue: &str, name: &str, photos: &[&RankShot]) -> QueueCard {
    let (stops, color, spin) = RANK_QUEUE_STYLE
        .iter()
        .find(|(known, ..)| *known == queue)
        .map_or((&[][..], "", 0), |(_, stops, color, spin)| {
            (*stops, *color, *spin)
        });
    let mut card = QueueCard {
        key: queue.to_owned(),
        name: name.to_owned(),
        hue: RANK_QUEUE_HUES
            .iter()
            .find(|(known, _)| *known == queue)
            .map_or(0, |(_, hue)| *hue),
        color: color.to_owned(),
        stops: stops.iter().map(|stop| (*stop).to_owned()).collect(),
        spin,
        photos: photos.len(),
        empty: photos.is_empty(),
        curve: photos.len() >= RANK_MIN_PHOTOS,
        tier: None,
        lp: None,
        stats: None,
        note: None,
    };
    let Some(last) = photos.last() else {
        return card;
    };
    card.tier = Some(tier_name(last));
    card.lp = Some(last.lp);
    if let (Some(wins), Some(losses)) = (last.wins, last.losses) {
        #[allow(clippy::cast_precision_loss)]
        let rate = if wins + losses == 0 {
            "—".to_owned()
        } else {
            format!(
                "{} %",
                ((100 * wins) as f64 / (wins + losses) as f64).round_ties_even()
            )
        };
        card.stats = Some(vec![
            (format!("{wins} V"), "victoires".to_owned()),
            (format!("{losses} D"), "défaites".to_owned()),
            (rate, "taux de victoire".to_owned()),
        ]);
    }
    card.note = queue_window(photos).map(|(_, note)| note);
    card
}

/// Une file tracée : clé, nom, photos et points distincts.
type Drawn<'a> = (&'a str, &'a str, &'a Vec<&'a RankShot>, Vec<(f64, i64)>);

/// La courbe de rang des files qui ont assez de photos ; `None` si aucune (`rank_view`).
fn chart(by_queue: &[(&str, &str, Vec<&RankShot>)]) -> Option<String> {
    let drawn: Vec<Drawn<'_>> = by_queue
        .iter()
        .filter(|(_, _, photos)| photos.len() >= RANK_MIN_PHOTOS)
        .map(|(queue, name, photos)| {
            #[allow(clippy::cast_precision_loss)]
            let points: Vec<(f64, i64)> = photos
                .iter()
                .map(|shot| (captured_s(shot) as f64, scale_of(shot)))
                .collect();
            (*queue, *name, photos, distinct(&points))
        })
        .collect();
    if drawn.is_empty() {
        return None;
    }
    let every = || drawn.iter().flat_map(|(.., points)| points.iter());
    let start = every().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let end = every().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    let values: Vec<i64> = every().map(|p| p.1).collect();
    let (y_domain, y_ticks, bands) = axis(&values);
    let points: Vec<Vec<(f64, f64)>> = drawn
        .iter()
        .map(|(.., points)| {
            #[allow(clippy::cast_precision_loss)]
            points.iter().map(|&(x, y)| (x, y as f64)).collect()
        })
        .collect();
    let series: Vec<Series<'_>> = drawn
        .iter()
        .zip(&points)
        .enumerate()
        .map(|(index, ((queue, _, photos, _), points))| {
            let labelled = index == 0; // la file principale porte l'étiquette du dernier point
            let stops = RANK_QUEUE_STYLE
                .iter()
                .find(|(known, ..)| known == queue)
                .map_or(&[][..], |(_, stops, ..)| *stops);
            Series {
                points,
                stops,
                width: if labelled { 2.8 } else { 2.2 },
                area: labelled,
                dots: true,
                trace_ms: if labelled { 2400 } else { 2600 },
                delay_ms: if labelled { 300 } else { 500 },
                end_label: match photos.last() {
                    Some(last) if labelled => format!("{} · {} LP", tier_name(last), last.lp),
                    _ => String::new(),
                },
            }
        })
        .collect();
    let steps = RANK_X_TICKS.saturating_sub(1).max(1);
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let x_ticks: Vec<Tick<'_>> = (0..RANK_X_TICKS)
        .map(|i| {
            let x = start + (end - start) * i as f64 / steps as f64;
            Tick::new(x, date_fr(x.floor() as i64))
        })
        .collect();
    let desc = format!(
        "Rang sur une échelle continue, 100 LP par division, {}",
        drawn
            .iter()
            .map(|(_, name, photos, _)| format!("{name} : {} photos", photos.len()))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let chart = Chart {
        size: RANK_CHART_SIZE,
        margin: DEFAULT_MARGIN,
        x_domain: (start, if end > start { end } else { start + 1.0 }),
        y_domain,
        uid: "rang",
        title: "Courbe de classement",
        desc: &desc,
        x_ticks,
        y_ticks: ticks_of(&y_ticks),
        bands: bands
            .iter()
            .map(|(lo, hi, color)| Band {
                lo: *lo,
                hi: *hi,
                color,
            })
            .collect(),
        marks: Vec::new(),
    };
    Some(line_chart(&series, &chart))
}

/// Marges par défaut d'une courbe (`margin` de `line_chart`) : gauche, haut, droite, bas.
const DEFAULT_MARGIN: (f64, f64, f64, f64) = (90.0, 40.0, 44.0, 60.0);

/// Les repères de l'axe vertical, aux couleurs de leur palier.
fn ticks_of(ticks: &[RankTick]) -> Vec<Tick<'_>> {
    ticks
        .iter()
        .map(|(value, label, color, label_color)| Tick {
            value: *value,
            label: label.clone(),
            color,
            dash: "",
            label_color,
        })
        .collect()
}

/// L'histogramme des LP des dernières parties classées en solo/duo ; `None` sans variation enregistrée.
fn bars(by_queue: &[(&str, &str, Vec<&RankShot>)]) -> Option<RankBars> {
    let solo = by_queue
        .iter()
        .find(|(queue, ..)| *queue == "RANKED_SOLO_5x5")?;
    let known: Vec<i64> = solo
        .2
        .iter()
        .filter(|shot| shot.game_id.is_some())
        .filter_map(|shot| shot.lp_delta)
        .collect();
    let deltas = &known[known.len().saturating_sub(RANK_BARS)..];
    if deltas.is_empty() {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let values: Vec<f64> = deltas.iter().map(|&d| d as f64).collect();
    #[allow(clippy::cast_precision_loss)]
    let mean = deltas.iter().sum::<i64>() as f64 / deltas.len() as f64;
    let labels: Vec<String> = values
        .iter()
        .map(|&d| format!("{} LP", signed(d, 0)))
        .collect();
    Some(RankBars {
        title: format!(
            "LP par partie · {} en solo/duo",
            plural(deltas.len(), "dernière")
        ),
        mean: format!("Moyenne {} LP", signed(mean, 1)),
        svg: bar_chart(
            &values,
            &Bars {
                size: RANK_BARS_SIZE,
                uid: "rang-lp",
                title: "LP par partie",
                desc: "Variation de LP de chaque partie classée solo/duo, de la plus ancienne à la plus récente",
                labels: Some(&labels),
                gap: 10.0,
                delay_ms: 700,
            },
        ),
    })
}

/// L'écran Rang. `history` : les photos d'un seul compte, de la plus ancienne à la plus récente.
#[must_use]
pub fn rank_view(history: &[RankShot]) -> RankView {
    let by_queue: Vec<(&str, &str, Vec<&RankShot>)> = RANK_QUEUE_NAMES
        .iter()
        .map(|(queue, name)| {
            let photos = history.iter().filter(|shot| shot.queue == *queue).collect();
            (*queue, *name, photos)
        })
        .collect();
    RankView {
        empty: history.is_empty(),
        kicker: format!("{} de rang", plural(history.len(), "photo")),
        cards: by_queue
            .iter()
            .map(|(queue, name, photos)| queue_card(queue, name, photos))
            .collect(),
        chart: chart(&by_queue),
        bars: bars(&by_queue),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn shot(at: &str, queue: &str, tier: &str, division: Option<&str>, lp: i64) -> RankShot {
        RankShot {
            captured: at.to_owned(),
            queue: queue.to_owned(),
            tier: tier.to_owned(),
            division: division.map(str::to_owned),
            lp,
            wins: None,
            losses: None,
            lp_delta: None,
            game_id: None,
        }
    }

    #[test]
    fn les_graduations_disent_la_division_puis_les_lp_a_partir_de_maitre() {
        assert_eq!(scale_label(0), "Fer IV");
        assert_eq!(scale_label(2000), "Émeraude IV");
        assert_eq!(scale_label(2200), "Émeraude II");
        assert_eq!(scale_label(2800), "Maître");
        assert_eq!(scale_label(2920), "Maître 120 LP");
    }

    #[test]
    fn un_plateau_ne_change_pas_la_courbe() {
        let points = [(0.0, 10), (1.0, 10), (2.0, 10), (3.0, 12), (4.0, 12)];
        assert_eq!(
            distinct(&points),
            [(0.0, 10), (2.0, 10), (3.0, 12), (4.0, 12)]
        );
    }

    #[test]
    fn sans_photo_l_ecran_est_vide_et_chaque_file_aussi() {
        let view = rank_view(&[]);
        assert!(view.empty && view.chart.is_none() && view.bars.is_none());
        assert_eq!(view.kicker, "0 photo de rang");
        assert_eq!(view.cards.len(), 2);
        assert!(
            view.cards
                .iter()
                .all(|card| card.empty && card.note.is_none())
        );
    }

    #[test]
    fn sous_deux_photos_une_file_n_a_pas_de_courbe_mais_sa_carte() {
        let history = [shot(
            "2026-11-20 10:00:00",
            "RANKED_SOLO_5x5",
            "EMERALD",
            Some("II"),
            40,
        )];
        let view = rank_view(&history);
        assert!(view.chart.is_none());
        let card = &view.cards[0];
        assert_eq!(card.tier.as_deref(), Some("Émeraude II"));
        assert!(!card.curve);
        assert_eq!(card.note.as_deref(), Some("1 photo"));
    }

    #[test]
    fn la_courbe_et_l_histogramme_se_tracent_avec_deux_photos() {
        let mut second = shot(
            "2026-11-21 10:00:00",
            "RANKED_SOLO_5x5",
            "EMERALD",
            Some("II"),
            58,
        );
        second.lp_delta = Some(18);
        second.game_id = Some(7);
        second.wins = Some(12);
        second.losses = Some(8);
        let history = [
            shot(
                "2026-11-20 10:00:00",
                "RANKED_SOLO_5x5",
                "EMERALD",
                Some("II"),
                40,
            ),
            second,
        ];
        let view = rank_view(&history);
        assert!(view.chart.unwrap().contains("Courbe de classement"));
        let bars = view.bars.unwrap();
        assert_eq!(bars.title, "LP par partie · 1 dernière en solo/duo");
        assert_eq!(bars.mean, "Moyenne +18,0 LP");
        let card = &view.cards[0];
        assert_eq!(
            card.note.as_deref(),
            Some("+18 LP depuis le 20 nov. · 2 photos")
        );
        assert_eq!(card.stats.as_ref().unwrap()[2].0, "60 %");
    }
}
