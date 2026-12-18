//! Accueil du coaching (`src/client/home.py`) : le rang, l'écran Résultats (session, dernières parties,
//! tableaux, adhérence au conseil), puis les axes de travail. Lecture de la base seulement ; fixer ou
//! clore un axe est dans `commands::home`.
//!
//! Le Python lit aussi la révision Alembic de la base (`revision_alert`) : sans objet ici, la base est
//! migrée par `sqlx`. `empty_home` (base non migrée) n'existe pas non plus.

use ls_db::Db;
use ls_db::legacy::parse_timestamp_ms;
use ls_db::repo::coaching::{ResultGame, goals, player_roles, result_games, verdicts};
use ls_db::repo::games::list_games;
use ls_db::repo::ranks::{RankShot, rank_account, rank_snapshots};
use ls_domain::Role;
use ls_domain::config::client::{
    GOAL_HUES, GOAL_ORIGIN_LABELS, RANK_DELTA_DAYS, RANK_MIN_PHOTOS, RANK_QUEUE_HUES,
    RANK_QUEUE_NAMES, RANK_SPARK_SIZE, RESULTS_MIN_RATE_GAMES, ROLE_LABELS, TIERS,
};
use ls_domain::config::coaching::{
    GOAL_HOLD, GOAL_WINDOW, MAX_ACTIVE_GOALS, MIN_TREND_SAMPLE, RECURRENCE_WINDOW,
    RESULTS_LAST_GAMES, RESULTS_QUEUE_IDS, RESULTS_SESSION_GAP_MIN,
};
use ls_domain::view::{
    AxesView, FreeCard, GoalCard, GoalOption, GoalSlot, HomeView, LastGame, LastGames, Proposal,
    RankCard, ResultRow, ResultTable,
};
use ls_model::ModelError;
use ls_model::coaching::goals::{Proposal as Suggestion, next_proposal};
use ls_model::coaching::grid::grid_weights;
use ls_model::coaching::metrics::{format_value, metric};
use ls_model::coaching::progression::lp_scale;
use ls_model::coaching::results::{
    Row, adherence, by_duration, by_gold, by_session_rank, current_session,
};

use super::Champions;
use super::charts::{Spark, SparkLine, sparkline};
use super::text::{ago, clock, date_fr, plural, signed};

/// Couleur du trait de la courbe de rang ; littérale, la plume de `motion.js` peint un canvas.
const RANK_SPARK_COLOR: &str = "oklch(0.8 0.1 165)";
/// Épaisseur du trait de la courbe de rang.
const RANK_SPARK_WIDTH: f64 = 1.8;
/// Préfixe des identifiants du `SVG` de la courbe de rang.
const RANK_SPARK_UID: &str = "spark-accueil";
/// Durée et délai du tracé de la courbe de rang, en ms.
const RANK_SPARK_TRACE_MS: (u32, u32) = (1800, 500);
/// Marge verticale de la courbe de rang.
const RANK_SPARK_PAD: f64 = 4.0;

/// Libellé du poste, ou le poste tel quel s'il est inconnu (`ROLE_LABELS.get(role, role)`).
fn role_label(role: &str) -> &str {
    ROLE_LABELS
        .iter()
        .find(|(known, _)| *known == role)
        .map_or(role, |(_, label)| label)
}

/// Le poste le plus joué parmi les parties analysées, `None` sans partie analysée (`main_role`) :
/// le premier de l'ordre des postes à égalité.
async fn main_role(db: &Db, account: Option<i64>) -> Result<Option<Role>, ModelError> {
    let roles = player_roles(db, account).await?;
    if roles.is_empty() {
        return Ok(None);
    }
    let played = |role: Role| {
        roles
            .iter()
            .find(|(name, _)| name == role.as_str())
            .map_or(0, |(_, n)| *n)
    };
    let (mut best, mut best_games) = (Role::Top, 0);
    for role in Role::ALL {
        if played(role) > best_games {
            (best, best_games) = (role, played(role));
        }
    }
    Ok(Some(best))
}

/// Libellé de la métrique, ou son nom si elle est inconnue.
fn metric_label(name: &str) -> &str {
    metric(name).map_or(name, |m| m.label)
}

fn origin_label(origin: &str) -> &str {
    GOAL_ORIGIN_LABELS
        .iter()
        .find(|(known, _)| *known == origin)
        .map_or(origin, |(_, label)| label)
}

async fn goal_card(
    db: &Db,
    account: Option<i64>,
    goal: &ls_db::repo::coaching::CoachingGoalRow,
    index: usize,
) -> Result<GoalCard, ModelError> {
    let window = i64::try_from(GOAL_WINDOW).unwrap_or(i64::MAX);
    let recent = verdicts(db, account, goal.id, window).await?; // du plus récent au plus ancien
    let judged = verdicts(db, account, goal.id, 1_000_000).await?.len();
    let mut marks: Vec<Option<bool>> = recent.iter().rev().map(|held| Some(*held)).collect();
    marks.resize(GOAL_WINDOW, None); // pas encore jugées
    let held = recent.iter().filter(|held| **held).count();
    let sense = metric(&goal.metric).map_or(1, |m| m.sense);
    let target = if goal.reference == "objective" {
        "objectif OneTricks de ton champion".to_owned()
    } else {
        format!(
            "{} {}",
            if sense > 0 { '≥' } else { '≤' },
            format_value(&goal.metric, goal.target).unwrap_or_default()
        )
    };
    Ok(GoalCard {
        id: goal.id,
        hue: GOAL_HUES[index % GOAL_HUES.len()],
        tag: format!("Axe {} · {}", index + 1, origin_label(&goal.origin)),
        label: metric_label(&goal.metric).to_owned(),
        role: role_label(&goal.role).to_owned(),
        target,
        marks,
        hold: if recent.is_empty() {
            "Pas encore jugé : le verdict tombe après ta prochaine partie à ce poste".to_owned()
        } else {
            format!(
                "Tenu {held} fois sur les {} dernières · acquis à {GOAL_HOLD} sur {GOAL_WINDOW}",
                recent.len()
            )
        },
        since: if judged > 0 {
            format!("Actif depuis {}", plural(judged, "partie"))
        } else {
            "Fixé, pas encore jugé".to_owned()
        },
    })
}

fn proposal_text(proposal: &Suggestion) -> String {
    let label = metric_label(proposal.metric);
    if proposal.net {
        return format!("Le coach propose « {label} », ton schéma négatif le plus net.");
    }
    let gap = proposal.gap.unwrap_or(0.0);
    let above = if gap >= 0.0 {
        ", au-dessus de l'objectif : ta marge la plus faible"
    } else {
        ""
    };
    format!(
        "Le coach propose « {label} » : {} σ face à l'objectif OneTricks sur tes \
         {RECURRENCE_WINDOW} dernières parties{above}. Pas un défaut avéré.",
        signed(gap, 2)
    )
}

/// Les places d'axe : les axes actifs, puis les places libres avec la proposition du coach
/// (`axes_view`). `notice` : le message de la dernière écriture, affiché au-dessus.
///
/// # Errors
///
/// [`ModelError::Db`] sur une erreur de base.
pub async fn axes_view(
    db: &Db,
    account: Option<i64>,
    notice: Option<&str>,
) -> Result<AxesView, ModelError> {
    let role = main_role(db, account).await?;
    let active = goals(db, Some("active")).await?;
    let mut cards = Vec::new();
    for (index, goal) in active.iter().enumerate() {
        cards.push(GoalSlot::Goal(goal_card(db, account, goal, index).await?));
    }
    let proposal = match role {
        Some(role) => next_proposal(db, account, role).await?,
        None => None,
    };
    let options = role.map_or_else(Vec::new, |role| {
        grid_weights(role)
            .iter()
            .filter(|(name, _)| !active.iter().any(|goal| goal.metric == *name))
            .map(|(name, _)| GoalOption {
                metric: (*name).to_owned(),
                label: metric_label(name).to_owned(),
            })
            .collect()
    });
    for slot in active.len()..MAX_ACTIVE_GOALS {
        let first = slot == active.len();
        cards.push(GoalSlot::Free(FreeCard {
            hue: GOAL_HUES[slot % GOAL_HUES.len()],
            proposal: proposal.as_ref().filter(|_| first).map(|p| Proposal {
                metric: p.metric.to_owned(),
                reference: p.reference.to_owned(),
                text: proposal_text(p),
            }),
        }));
    }
    let count = active.len();
    Ok(AxesView {
        role: role.map(|r| r.as_str().to_owned()),
        role_label: role.map(|r| role_label(r.as_str()).to_owned()),
        cards,
        options,
        note: format!(
            "{} actif{} sur {MAX_ACTIVE_GOALS}{}",
            plural(count, "axe"),
            if count > 1 { "s" } else { "" },
            if count >= MAX_ACTIVE_GOALS {
                " · clos-en un pour en fixer un autre"
            } else {
                ""
            }
        ),
        notice: notice.map(str::to_owned),
        minimum: MIN_TREND_SAMPLE,
    })
}

/// « Émeraude II » ; sans division à partir de Maître (`tier_name`).
pub(crate) fn tier_name(shot: &RankShot) -> String {
    tier_label(&shot.tier, shot.division.as_deref())
}

/// Le palier et sa division, d'après leurs codes (`tier_name` du Python sur `{tier, division}`).
pub(crate) fn tier_label(tier: &str, division: Option<&str>) -> String {
    let known = TIERS.iter().position(|(code, _, _)| *code == tier);
    let name = known.map_or_else(
        || {
            let mut chars = tier.chars();
            chars.next().map_or_else(String::new, |first| {
                first
                    .to_uppercase()
                    .chain(chars.flat_map(char::to_lowercase))
                    .collect()
            })
        },
        |index| TIERS[index].1.to_owned(),
    );
    let master = TIERS.iter().position(|(code, _, _)| *code == "MASTER");
    let top = known
        .zip(master)
        .is_some_and(|(index, master)| index >= master);
    match division {
        Some(division) if !division.is_empty() && !top => format!("{name} {division}"),
        _ => name,
    }
}

/// Le rang d'une photo sur l'échelle continue de LP (`scale_of`).
pub(crate) fn scale_of(shot: &RankShot) -> i64 {
    lp_scale(&shot.tier, shot.division.as_deref(), shot.lp)
}

/// Secondes depuis l'époque Unix de la capture (`parse_utc`) ; 0 si le texte est illisible.
pub(crate) fn captured_s(shot: &RankShot) -> i64 {
    parse_timestamp_ms(&shot.captured).map_or(0, |ms| ms.div_euclid(1000))
}

/// Les photos d'une file des `RANK_DELTA_DAYS` derniers jours, avec leur rang dans la file, et la note
/// de la carte : variation de LP puis nombre de photos (`_queue_card`). `photos` : celles de la file,
/// de la plus ancienne à la plus récente ; `None` sans photo.
pub(crate) fn queue_window<'a>(
    photos: &[&'a RankShot],
) -> Option<(Vec<(usize, &'a RankShot)>, String)> {
    let last = *photos.last()?;
    let since = captured_s(last);
    let in_window =
        |shot: &RankShot| (since - captured_s(shot)).div_euclid(86_400) < RANK_DELTA_DAYS;
    let window: Vec<(usize, &RankShot)> = photos
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, shot)| in_window(shot))
        .collect();
    let (first_index, first) = *window.first()?;
    let last_index = photos.len() - 1;
    let delta = scale_of(last) - scale_of(first);
    let when = if first_index == 0 {
        format!("depuis le {}", date_fr(captured_s(first)))
    } else {
        format!("sur {RANK_DELTA_DAYS} jours")
    };
    let mut note = Vec::new();
    if first_index != last_index {
        #[allow(clippy::cast_precision_loss, reason = "des LP : quelques milliers")]
        note.push(format!("{} LP {when}", signed(delta as f64, 0)));
    }
    note.push(plural(photos.len(), "photo"));
    Some((window, note.join(" · ")))
}

/// La carte de rang de la colonne : la file solo/duo, à défaut la flexible ; `None` sans photo
/// (`_rank_card`).
fn rank_card(history: &[RankShot]) -> Option<RankCard> {
    let (queue, name) = RANK_QUEUE_NAMES
        .iter()
        .find(|(queue, _)| history.iter().any(|shot| shot.queue == *queue))?;
    let photos: Vec<&RankShot> = history.iter().filter(|shot| shot.queue == *queue).collect();
    let last = *photos.last()?;
    let (window, note) = queue_window(&photos)?;
    #[allow(clippy::cast_precision_loss, reason = "des LP : quelques milliers")]
    let recent: Vec<f64> = window
        .iter()
        .map(|(_, shot)| scale_of(shot) as f64)
        .collect();
    let spark = (recent.len() >= RANK_MIN_PHOTOS).then(|| {
        let title = format!("Rang sur {RANK_DELTA_DAYS} jours");
        sparkline(
            &[SparkLine {
                values: &recent,
                color: RANK_SPARK_COLOR,
                dashed: false,
                width: RANK_SPARK_WIDTH,
            }],
            &Spark {
                size: RANK_SPARK_SIZE,
                uid: RANK_SPARK_UID,
                title: &title,
                desc: "",
                y_domain: None,
                baseline: None,
                trace_ms: RANK_SPARK_TRACE_MS.0,
                delay_ms: RANK_SPARK_TRACE_MS.1,
                pad: RANK_SPARK_PAD,
            },
        )
    });
    Some(RankCard {
        name: (*name).to_owned(),
        hue: RANK_QUEUE_HUES
            .iter()
            .find(|(known, _)| known == queue)
            .map_or(0, |(_, hue)| *hue),
        tier: tier_name(last),
        lp: last.lp,
        note,
        spark,
    })
}

/// Une ligne de tableau : bilan victoires–défaites, taux de victoires de la ligne (« — » sous
/// `RESULTS_MIN_RATE_GAMES` parties) et part des victoires pour la barre (0 sans partie) (`_cell`).
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "des comptes de parties, au plus quelques milliers"
)]
fn cell((label, games, wins): &Row) -> ResultRow {
    let (games, wins) = (*games, *wins);
    let reliable = games >= RESULTS_MIN_RATE_GAMES;
    let rate = if games > 0 {
        ((100 * wins) as f64 / games as f64).round_ties_even() as i64
    } else {
        0
    };
    let seen = format!("{} : {wins} V, {} D", plural(games, "partie"), games - wins);
    let hint = if reliable {
        seen
    } else {
        format!("{seen} · taux affiché à partir de {RESULTS_MIN_RATE_GAMES} parties")
    };
    ResultRow {
        label: label.clone(),
        games,
        record: format!("{wins}–{}", games - wins),
        rate: if reliable {
            format!("{rate} %")
        } else {
            "—".to_owned()
        },
        win_pct: rate,
        reliable,
        hint,
    }
}

fn table(title: &str, rows: &[Row]) -> ResultTable {
    ResultTable {
        title: title.to_owned(),
        rows: rows.iter().map(cell).collect(),
    }
}

fn last_games(games: &[ResultGame], champions: &Champions) -> LastGames {
    let recent: Vec<&ResultGame> = games.iter().rev().take(RESULTS_LAST_GAMES).collect();
    let wins = recent.iter().filter(|game| game.win).count();
    LastGames {
        title: if recent.is_empty() {
            "Aucune partie".to_owned()
        } else {
            format!(
                "{} parties · {wins} V · {} D",
                plural(recent.len(), "dernière"),
                recent.len() - wins
            )
        },
        games: recent
            .iter()
            .map(|game| LastGame {
                href: format!("/parties/{}", game.game_id),
                champion: champions.name(game.champion_id),
                portrait: champions.image(game.champion_id),
                win: game.win,
                outcome: if game.win { "Victoire" } else { "Défaite" }.to_owned(),
                duration: clock(game.duration_s.unwrap_or(0)),
            })
            .collect(),
    }
}

/// L'accueil du coaching du compte `account` : rang, Résultats, puis axes (`home_view`). `now_ms` :
/// l'instant, en ms depuis l'époque Unix ; `notice`, le message d'une écriture sur les axes.
///
/// # Errors
///
/// [`ModelError::Db`] sur une erreur de base.
pub async fn home_view(
    db: &Db,
    account: Option<i64>,
    champions: &Champions,
    now_ms: i64,
    notice: Option<&str>,
) -> Result<HomeView, ModelError> {
    let role = main_role(db, account).await?;
    let captured: Vec<i64> = list_games(db)
        .await?
        .iter()
        .filter(|game| account.is_none_or(|account| game.account_id == account))
        .map(|game| game.captured_ms)
        .collect();
    let rank_of = match account {
        Some(account) => Some(account),
        None => rank_account(db).await?,
    };
    let history = rank_snapshots(db, rank_of).await?;
    let games = result_games(db, account, &RESULTS_QUEUE_IDS).await?;
    let count = captured.len();
    let status = match captured.iter().max() {
        Some(latest) => format!(
            "{} capturée{} · dernière {}",
            plural(count, "partie"),
            if count > 1 { "s" } else { "" },
            ago(latest.div_euclid(1000), now_ms.div_euclid(1000))
        ),
        None => "Aucune partie capturée".to_owned(),
    };
    let session = current_session(&games, now_ms, RESULTS_SESSION_GAP_MIN);
    let ((followed, followed_wins), (others, others_wins)) = adherence(&games);
    Ok(HomeView {
        kicker: role.map_or_else(
            || "Coaching".to_owned(),
            |role| format!("Coaching · rôle principal {}", role_label(role.as_str())),
        ),
        status,
        fresh: count > 0,
        rank: rank_card(&history),
        session: if session.games == 0 {
            "Pas de session en cours".to_owned()
        } else {
            format!(
                "Session en cours : {} · {} V · {} D",
                plural(session.games, "partie"),
                session.wins,
                session.losses
            )
        },
        last: last_games(&games, champions),
        tables: vec![
            table("Or à 15 min", &by_gold(&games)),
            table("Durée", &by_duration(&games)),
            table("Rang en session", &by_session_rank(&games)),
        ],
        adherence: Some(table(
            "Conseil n° 1",
            &[
                ("Suivi".to_owned(), followed, followed_wins),
                ("Non suivi".to_owned(), others, others_wins),
            ],
        )),
        rate_min: RESULTS_MIN_RATE_GAMES,
        axes: Some(axes_view(db, account, notice).await?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(captured: &str, tier: &str, division: Option<&str>, lp: i64) -> RankShot {
        RankShot {
            captured: captured.to_owned(),
            queue: "RANKED_SOLO_5x5".to_owned(),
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
    fn le_palier_s_ecrit_avec_sa_division_sauf_a_partir_de_maitre() {
        let name = |tier, division| tier_name(&shot("2026-11-20 10:00:00", tier, division, 0));
        assert_eq!(name("EMERALD", Some("II")), "Émeraude II");
        assert_eq!(name("EMERALD", None), "Émeraude");
        assert_eq!(name("MASTER", Some("I")), "Maître");
        assert_eq!(name("GRANDMASTER", None), "Grand Maître");
        assert_eq!(name("UNRANKED", Some("I")), "Unranked I");
    }

    #[test]
    fn l_horodatage_d_une_photo_se_lit_en_secondes() {
        let at = |text| captured_s(&shot(text, "GOLD", None, 0));
        assert_eq!(at("2026-11-20 10:00:00"), 1_795_168_800);
        assert_eq!(at("2024-02-29 00:00:00"), 1_709_164_800);
        assert_eq!(at("1970-01-01 00:00:01"), 1);
    }

    #[test]
    fn le_taux_arrondit_les_egalites_au_pair_et_se_masque_sous_le_seuil() {
        let row = cell(&("Case".to_owned(), 8, 1));
        assert_eq!((row.win_pct, row.rate.as_str()), (12, "—"));
        assert_eq!(
            row.hint,
            "8 parties : 1 V, 7 D · taux affiché à partir de 10 parties"
        );
        let row = cell(&("Case".to_owned(), 8, 3));
        assert_eq!(row.win_pct, 38);
        let row = cell(&("Case".to_owned(), 10, 5));
        assert_eq!((row.win_pct, row.rate.as_str()), (50, "50 %"));
        assert_eq!(row.hint, "10 parties : 5 V, 5 D");
        let row = cell(&("Case".to_owned(), 0, 0));
        assert_eq!((row.win_pct, row.record.as_str()), (0, "0–0"));
        assert!(
            row.hint
                .starts_with("0 partie : 0 V, 0 D · taux affiché à partir de")
        );
    }
}
