//! Écran Profil (`profile_view` de `src/client/profil.py`) : l'invocateur, ses rangs, sa régalia et ses
//! défis. Une section que le client ne sert pas (`None`) devient « indisponible » à l'écran ; une valeur
//! manquante dans une réponse reçue rend `None` pour tout l'écran.

use ls_domain::config::client::{
    CHALLENGE_CATEGORIES, PROFILE_QUEUES, RANK_QUEUE_HUES, RANK_QUEUE_NAMES, RANK_QUEUE_STYLE,
    TIERS,
};
use ls_domain::view::{ChallengeCategory, Challenges, ProfileQueue, ProfileView, TopChallenge, Xp};
use serde_json::Value;

use super::super::home::tier_label;
use super::super::queue::truthy;
use super::super::text::{fr, thousands};
use super::{field, int, list, num, py_str, rounded, text, text_or_empty, text_or_null, title};

/// Les quatre réponses du client ; seul l'invocateur est obligatoire.
#[derive(Debug, Clone, Copy)]
pub struct ProfileReads<'a> {
    /// `/lol-summoner/v1/current-summoner`.
    pub summoner: &'a Value,
    /// `/lol-ranked/v1/current-ranked-stats`.
    pub ranked: Option<&'a Value>,
    /// `/lol-regalia/v2/current-summoner/regalia`.
    pub regalia: Option<&'a Value>,
    /// `/lol-challenges/v1/summary-player-data/local-player`.
    pub challenges: Option<&'a Value>,
}

/// Confidentialité du profil (`PRIVACY`).
const PRIVACY: [(&str, &str); 2] = [("PUBLIC", "Profil public"), ("PRIVATE", "Profil privé")];

/// Série de promotion : victoire, défaite, à jouer (`SERIES`).
fn series_mark(letter: char) -> &'static str {
    match letter {
        'W' => "V",
        'L' => "D",
        _ => "·",
    }
}

/// « Émeraude II » ; « Non classé » sans palier ; la division « NA » (Maître et au-delà) est omise
/// (`_tier`).
pub(super) fn tier(tier: &str, division: &str) -> String {
    if tier.is_empty() {
        return "Non classé".to_owned();
    }
    let division = if division == "NA" { "" } else { division };
    tier_label(tier, Some(division))
}

fn queue_name(queue: &str) -> String {
    RANK_QUEUE_NAMES
        .iter()
        .find(|(known, _)| *known == queue)
        .map_or_else(String::new, |(_, name)| (*name).to_owned())
}

/// La carte d'une file (`_queue_card`) ; `None` si l'entrée est incomplète.
fn queue_card(entry: &Value) -> Option<ProfileQueue> {
    let queue = text(entry, "queueType")?;
    let hue = RANK_QUEUE_HUES.iter().find(|(known, _)| *known == queue)?.1;
    let spin = RANK_QUEUE_STYLE
        .iter()
        .find(|(known, ..)| *known == queue)?
        .3;
    let (wins, losses) = (int(entry, "wins")?, int(entry, "losses")?);
    let games = wins + losses;
    let mut card = ProfileQueue {
        name: queue_name(queue),
        empty: true,
        tier: None,
        lp: None,
        stats: None,
        note: String::new(),
        hue,
        spin,
    };
    if text_or_null(entry, "tier")?.is_empty() {
        card.note = if field(entry, "isProvisional").is_some_and(truthy) {
            format!(
                "Placement : {} parties à jouer",
                py_str(field(entry, "provisionalGamesRemaining")?)
            )
        } else {
            "Pas encore classé dans cette file.".to_owned()
        };
        return Some(card);
    }
    let progress = text_or_empty(entry, "miniSeriesProgress")?;
    let series = progress
        .chars()
        .map(series_mark)
        .collect::<Vec<_>>()
        .join(" ");
    let best = tier(
        text_or_empty(entry, "highestTier")?,
        text_or_empty(entry, "highestDivision")?,
    );
    let rate = if games == 0 {
        "—".to_owned()
    } else {
        #[allow(clippy::cast_precision_loss, reason = "des parties")]
        let percent = 100.0 * wins as f64 / games as f64;
        format!("{} %", fr(percent, 0))
    };
    card.empty = false;
    card.tier = Some(tier(
        text_or_null(entry, "tier")?,
        text_or_null(entry, "division")?,
    ));
    card.lp = Some(int(entry, "leaguePoints")?);
    card.stats = Some(vec![
        (wins.to_string(), "victoires".to_owned()),
        (losses.to_string(), "défaites".to_owned()),
        (rate, "taux de victoire".to_owned()),
    ]);
    card.note = if series.is_empty() {
        format!("Plus haut atteint : {best}")
    } else {
        format!("Série de promotion : {series}")
    };
    Some(card)
}

/// Les cartes des files suivies, dans l'ordre de `PROFILE_QUEUES` (`_queues`).
fn queues(ranked: &Value) -> Option<Vec<ProfileQueue>> {
    let entries = list(ranked, "queues")?;
    // Toutes les entrées doivent porter leur file, même celles qu'on n'affiche pas.
    for entry in entries {
        text(entry, "queueType")?;
    }
    let mut cards = Vec::new();
    for wanted in PROFILE_QUEUES {
        // Le dernier venu l'emporte, comme dans le dictionnaire du Python.
        if let Some(entry) = entries
            .iter()
            .rev()
            .find(|entry| text(entry, "queueType") == Some(wanted))
        {
            cards.push(queue_card(entry)?);
        }
    }
    Some(cards)
}

/// Rang le plus élevé, saison précédente et emblème (`_regalia`).
fn regalia(regalia: &Value) -> Option<Vec<(String, String)>> {
    let best = field(regalia, "highestRankedEntry")?;
    let last = field(regalia, "lastSeasonHighestRank")?;
    let best_rank = tier(
        text_or_empty(best, "tier")?,
        text_or_empty(best, "division")?,
    );
    let last_rank = if truthy(last) {
        tier(last.as_str()?, "")
    } else {
        "Non classé".to_owned()
    };
    let crest = py_str(field(regalia, "selectedPrestigeCrest")?);
    Some(vec![
        ("Rang le plus élevé".to_owned(), best_rank),
        ("Saison précédente".to_owned(), last_rank),
        ("Emblème de prestige".to_owned(), format!("n° {crest}")),
    ])
}

/// Nom français d'un niveau de défi, `Title` à défaut (`TIER_NAMES.get(level, level.title())`).
fn level_name(level: &str) -> String {
    TIERS
        .iter()
        .find(|(code, ..)| *code == level)
        .map_or_else(|| title(level), |(_, name, _)| (*name).to_owned())
}

/// `thousands(valeur)` d'un nombre du client.
fn count(value: &Value, key: &str) -> Option<String> {
    Some(thousands(rounded(num(value, key)?)))
}

fn category(entry: &Value) -> Option<ChallengeCategory> {
    let code = text(entry, "category")?;
    let (current, max) = (num(entry, "current")?, num(entry, "max")?);
    let percent = if max == 0.0 {
        0
    } else {
        rounded(100.0 * current / max)
    };
    Some(ChallengeCategory {
        name: CHALLENGE_CATEGORIES
            .iter()
            .find(|(known, _)| *known == code)
            .map_or_else(|| title(code), |(_, name)| (*name).to_owned()),
        level: level_name(text(entry, "level")?),
        current: count(entry, "current")?,
        max: count(entry, "max")?,
        percent,
    })
}

fn top_challenge(entry: &Value) -> Option<TopChallenge> {
    let next = if field(entry, "nextLevel").is_some_and(truthy) {
        Some(count(entry, "nextThreshold")?)
    } else {
        None
    };
    Some(TopChallenge {
        name: text(entry, "name")?.to_owned(),
        text: text(entry, "descriptionShort")?.to_owned(),
        level: level_name(text(entry, "currentLevel")?),
        value: count(entry, "currentValue")?,
        next,
        percentile: fr(num(entry, "percentile")?, 1),
    })
}

/// Les défis (`_challenges`).
fn challenges(summary: &Value) -> Option<Challenges> {
    let title = match field(summary, "title") {
        Some(value) if truthy(value) => text_or_empty(value, "name")?.to_owned(),
        _ => String::new(),
    };
    Some(Challenges {
        level: level_name(text(summary, "overallChallengeLevel")?),
        score: count(summary, "totalChallengeScore")?,
        missing: count(summary, "pointsUntilNextRank")?,
        percentile: fr(num(summary, "positionPercentile")?, 1),
        title,
        categories: list(summary, "categoryProgress")?
            .iter()
            .map(category)
            .collect::<Option<_>>()?,
        top: list(summary, "topChallenges")?
            .iter()
            .map(top_challenge)
            .collect::<Option<_>>()?,
    })
}

/// Une section facultative : absente, elle reste absente ; reçue, elle doit se lire en entier.
#[allow(clippy::option_option)] // échec de lecture / section absente / section lue
fn section<T>(read: Option<&Value>, build: fn(&Value) -> Option<T>) -> Option<Option<T>> {
    read.map_or(Some(None), |value| build(value).map(Some))
}

/// L'écran Profil ; `None` si une valeur manque dans une réponse reçue (`profile_view`).
#[must_use]
pub fn profile_view(reads: &ProfileReads<'_>) -> Option<ProfileView> {
    let summoner = reads.summoner;
    let privacy = field(summoner, "privacy")
        .and_then(Value::as_str)
        .and_then(|key| PRIVACY.iter().find(|(known, _)| *known == key))
        .map_or("Profil", |(_, label)| label);
    Some(ProfileView {
        name: text(summoner, "gameName")?.to_owned(),
        tag: text(summoner, "tagLine")?.to_owned(),
        level: int(summoner, "summonerLevel")?,
        icon: format!(
            "/assets/profileicon/{}.png",
            py_str(field(summoner, "profileIconId")?)
        ),
        xp: Xp {
            percent: int(summoner, "percentCompleteForNextLevel")?,
            since: count(summoner, "xpSinceLastLevel")?,
            until: count(summoner, "xpUntilNextLevel")?,
        },
        privacy: privacy.to_owned(),
        queues: section(reads.ranked, queues)?,
        regalia: section(reads.regalia, regalia)?,
        challenges: section(reads.challenges, challenges)?,
    })
}
