//! Rapprochement prédictions <-> parties réellement jouées (`draft/outcome_tracker.py`, SPEC-08), partie
//! pure : le filtre temporel, la confirmation par composition et le tri du plus proche au plus lointain.
//! La lecture de l'historique du client, l'appariement glouton qui écrit en base (`resolve_pending`) et
//! l'annonce de calibration relèvent de la phase 5.
//!
//! Règle d'appariement, en deux passes : la partie doit démarrer après la prédiction, dans la fenêtre
//! `OUTCOME_MATCH_WINDOW_HOURS` ([`temporal_candidates`]), puis au moins `OUTCOME_MIN_ALLY_OVERLAP`
//! champions doivent être communs des deux côtés ([`composition_confirms`]). Les candidats se traitent
//! du plus proche au plus lointain ([`closest_first`]) : ce tri règle les deux sens d'ambiguïté en une
//! passe.

use std::collections::BTreeSet;

use ls_domain::ChampionId;
use ls_domain::config::draft::{OUTCOME_MATCH_WINDOW_HOURS, OUTCOME_MIN_ALLY_OVERLAP};

/// Une prédiction sans issue (`get_pending_predictions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPrediction {
    /// Identifiant de la prédiction.
    pub id: i64,
    /// Création, `YYYY-MM-DD HH:MM:SS` en UTC (le `datetime('now')` de `SQLite`).
    pub created_utc: Option<String>,
    /// Champions alliés de la draft.
    pub ally_champions: Vec<ChampionId>,
    /// Champions ennemis de la draft.
    pub enemy_champions: Vec<ChampionId>,
}

/// Une partie de l'historique (`get_recent_matches`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentMatch {
    /// Identifiant de la partie.
    pub game_id: i64,
    /// Début de la partie, en ms depuis l'époque Unix.
    pub game_creation_ms: Option<i64>,
    /// Équipe du joueur (100 ou 200).
    pub team_id: Option<i64>,
    /// La partie est une victoire.
    pub win: bool,
}

/// Les champions de chaque équipe d'une partie, dans l'ordre où le client les donne
/// (`get_match_participants`).
pub type Participants = [(i64, Vec<ChampionId>)];

/// Une paire (prédiction, partie) retenue par le filtre temporel, par indices dans les deux listes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate {
    /// Indice de la prédiction.
    pub prediction: usize,
    /// Indice de la partie.
    pub game: usize,
    /// Secondes entre la prédiction et le début de la partie.
    pub delta_seconds: f64,
}

/// Jours depuis le 1970-01-01 d'une date du calendrier grégorien (algorithme de Howard Hinnant).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Jours du mois `month` de l'année `year`.
fn days_in_month(year: i64, month: i64) -> i64 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Un champ de date de `strptime` : `min` à `max` chiffres ASCII, sans signe ni espace.
fn field(text: &str, min: usize, max: usize) -> Option<i64> {
    let digits = text.bytes().all(|b| b.is_ascii_digit());
    if digits && (min..=max).contains(&text.len()) {
        text.parse().ok()
    } else {
        None
    }
}

/// `created_utc`, écrit par `datetime('now')` de `SQLite` (naïf, UTC, `YYYY-MM-DD HH:MM:SS`), en
/// secondes depuis l'époque Unix ; `None` si le texte est absent ou ne se lit pas comme
/// `datetime.strptime` le lit (`_parse_created_utc`). L'année a quatre chiffres, les autres champs
/// un ou deux ; les dates impossibles (30 février) et les secondes 60 et 61 sont refusées.
#[must_use]
pub fn parse_created_utc(created_utc: &str) -> Option<i64> {
    let (date, time) = created_utc.split_once(char::is_whitespace)?;
    let time = time.trim_start_matches(char::is_whitespace);
    let [year, month, day] = date.split('-').collect::<Vec<_>>()[..] else {
        return None;
    };
    let [hour, minute, second] = time.split(':').collect::<Vec<_>>()[..] else {
        return None;
    };
    let (year, month, day) = (field(year, 4, 4)?, field(month, 1, 2)?, field(day, 1, 2)?);
    let (hour, minute, second) = (
        field(hour, 1, 2)?,
        field(minute, 1, 2)?,
        field(second, 1, 2)?,
    );
    let valid = year >= 1
        && (1..=12).contains(&month)
        && (1..=days_in_month(year, month)).contains(&day)
        && hour < 24
        && minute < 60
        && second < 60;
    valid.then(|| days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second)
}

/// Passe 1 : `(prédiction, partie, écart en secondes)` pour chaque paire où la partie démarre après
/// la prédiction, dans la fenêtre `OUTCOME_MATCH_WINDOW_HOURS` (`_temporal_candidates`). Dans l'ordre
/// des prédictions, puis des parties.
#[must_use]
pub fn temporal_candidates(
    pending: &[PendingPrediction],
    matches: &[RecentMatch],
) -> Vec<Candidate> {
    let window_seconds = OUTCOME_MATCH_WINDOW_HOURS * 3600.0;
    let mut pairs = Vec::new();
    for (prediction, pending) in pending.iter().enumerate() {
        let Some(created) = pending.created_utc.as_deref().and_then(parse_created_utc) else {
            continue;
        };
        for (game, recent) in matches.iter().enumerate() {
            let Some(creation_ms) = recent.game_creation_ms else {
                continue;
            };
            // Écart en microsecondes, comme le `timedelta` du Python : un entier exact.
            let micros = i128::from(creation_ms) * 1000 - i128::from(created) * 1_000_000;
            #[allow(clippy::cast_precision_loss)]
            let delta_seconds = micros as f64 / 1e6;
            if 0.0 < delta_seconds && delta_seconds < window_seconds {
                pairs.push(Candidate {
                    prediction,
                    game,
                    delta_seconds,
                });
            }
        }
    }
    pairs
}

/// Trie les candidats du plus proche au plus lointain dans le temps ; à écart égal, l'ordre de
/// [`temporal_candidates`] est gardé (tri stable).
pub fn closest_first(candidates: &mut [Candidate]) {
    candidates.sort_by(|a, b| a.delta_seconds.total_cmp(&b.delta_seconds));
}

/// Passe 2 : au moins `OUTCOME_MIN_ALLY_OVERLAP` champions communs des deux côtés, alliés et ennemis
/// (`_composition_confirms`). Abstention (`false`) si le détail de la partie est indisponible.
#[must_use]
pub fn composition_confirms(
    prediction: &PendingPrediction,
    game: &RecentMatch,
    participants: &Participants,
) -> bool {
    let Some(player_team) = game.team_id else {
        return false;
    };
    let roster_of = |team: i64| -> Option<BTreeSet<ChampionId>> {
        participants
            .iter()
            .find(|(id, _)| *id == team)
            .map(|(_, champions)| champions.iter().copied().collect())
    };
    let Some(ally_roster) = roster_of(player_team) else {
        return false;
    };
    let Some(enemy_team) = participants
        .iter()
        .map(|(id, _)| *id)
        .find(|&id| id != player_team)
    else {
        return false;
    };
    let enemy_roster = roster_of(enemy_team).unwrap_or_default();
    let overlap = |picks: &[ChampionId], roster: &BTreeSet<ChampionId>| {
        picks
            .iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter(|champion| roster.contains(champion))
            .count()
    };
    overlap(&prediction.ally_champions, &ally_roster) >= OUTCOME_MIN_ALLY_OVERLAP
        && overlap(&prediction.enemy_champions, &enemy_roster) >= OUTCOME_MIN_ALLY_OVERLAP
}
