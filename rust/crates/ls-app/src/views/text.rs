//! Textes des écrans : nombres à la française, âges, pluriels (`fr`, `signed` de `draft_view.py`, `ago`,
//! `plural`, `thousands` de `data.py`, `clock` de `review.py`).

use ls_domain::config::client::FR_MONTHS;

/// Nombre à la française : virgule décimale (`fr`).
#[must_use]
pub fn fr(value: f64, digits: usize) -> String {
    format!("{value:.digits$}").replace('.', ",")
}

/// Écart signé : « + » ou « − » (vrai signe moins), virgule décimale (`signed`).
#[must_use]
pub fn signed(value: f64, digits: usize) -> String {
    let sign = if value >= 0.0 { '+' } else { '−' };
    format!("{sign}{}", fr(value.abs(), digits))
}

/// « il y a 2 h » : l'âge d'un événement, à la minute, à l'heure, puis au jour près (`ago`). Les
/// instants sont en secondes depuis l'époque Unix.
#[must_use]
pub fn ago(moment_s: i64, now_s: i64) -> String {
    let seconds = (now_s - moment_s).max(0);
    match seconds {
        0..60 => "à l'instant".to_owned(),
        60..3600 => format!("il y a {} min", seconds / 60),
        3600..86400 => format!("il y a {} h", seconds / 3600),
        _ => format!("il y a {} j", seconds / 86400),
    }
}

/// « 5 parties » : le mot prend un « s » au-delà d'un (`plural`).
#[must_use]
pub fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count > 1 { "s" } else { "" })
}

/// Durée en `mm:ss` (`clock`).
#[must_use]
pub fn clock(seconds: i64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

/// Entier à la française : espace fine insécable entre les milliers (« 19 265 », `thousands`).
#[must_use]
pub fn thousands(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push('\u{202f}');
        }
        grouped.push(digit);
    }
    if value < 0 {
        grouped.insert(0, '-');
    }
    grouped
}

/// « 20 nov. » : jour et mois abrégé d'un instant en secondes depuis l'époque Unix (`date_fr`).
#[must_use]
pub fn date_fr(moment_s: i64) -> String {
    let (month, day) = civil_month_day(moment_s.div_euclid(86_400));
    format!("{day} {}", FR_MONTHS[month - 1])
}

/// Mois (1 à 12) et jour du mois du jour `days` depuis le 1ᵉʳ janvier 1970 (calendrier grégorien).
fn civil_month_day(days: i64) -> (usize, i64) {
    let z = days + 719_468;
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    (usize::try_from(month).unwrap_or(1), day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_nombres_sont_arrondis_comme_le_python() {
        // Les égalités exactes vont au pair, comme `format(x, ".2f")` : 0,125 est exact en binaire.
        assert_eq!(fr(0.125, 2), "0,12");
        assert_eq!(fr(0.375, 2), "0,38");
        assert_eq!(fr(2.5, 0), "2");
        assert_eq!(fr(3.5, 0), "4");
        assert_eq!(fr(1234.5678, 1), "1234,6");
        assert_eq!(signed(0.42, 2), "+0,42");
        assert_eq!(signed(-0.42, 2), "−0,42");
        assert_eq!(signed(0.0, 1), "+0,0");
        assert_eq!(signed(-0.0, 1), "+0,0");
        assert_eq!(signed(-51.0, 0), "−51");
    }

    #[test]
    fn l_age_passe_de_la_minute_a_l_heure_puis_au_jour() {
        let now = 1_000_000;
        for (age, text) in [
            (0, "à l'instant"),
            (-30, "à l'instant"),
            (59, "à l'instant"),
            (60, "il y a 1 min"),
            (3599, "il y a 59 min"),
            (3600, "il y a 1 h"),
            (86_399, "il y a 23 h"),
            (86_400, "il y a 1 j"),
            (12 * 86_400 + 5, "il y a 12 j"),
        ] {
            assert_eq!(ago(now - age, now), text, "{age}");
        }
    }

    #[test]
    fn pluriels_durees_et_dates() {
        assert_eq!(plural(0, "partie"), "0 partie");
        assert_eq!(plural(1, "dernière"), "1 dernière");
        assert_eq!(plural(2, "axe"), "2 axes");
        assert_eq!(clock(0), "00:00");
        assert_eq!(clock(1935), "32:15");
        assert_eq!(clock(6005), "100:05");
        // 2026-11-20 10:00:00 UTC, 2024-02-29 (bissextile), 1970-01-01.
        assert_eq!(date_fr(1_795_168_800), "20 nov.");
        assert_eq!(date_fr(1_709_164_800), "29 févr.");
        assert_eq!(date_fr(0), "1 janv.");
        assert_eq!(date_fr(-1), "31 déc.");
    }
}
