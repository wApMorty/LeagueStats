//! La page d'une partie capturée (`game_page`, `lp_view` de `src/client/review.py`, SPEC-21 §4.4) : le
//! brut de la partie et sa timeline donnent les noms, les postes et le libellé des événements ; l'impact
//! par événement vient de `game_impacts` et la courbe de win chance du modèle entraîné. Une donnée absente
//! est dite, jamais inventée : « impact non calculé », « pas de timeline », « modèle absent ».
//!
//! Les lectures de la base (`PageReads`) et le contexte (modèle, champions, instant) entrent ; la vue
//! sort. Rien ici ne touche la base : `commands::games` lit, puis appelle `game_page`.

use std::collections::{BTreeMap, HashMap};

use ls_db::repo::coaching::{GameFinding as FindingRow, GameVerdict};
use ls_db::repo::games::{CapturedGame, GameImpactRow};
use ls_db::repo::ranks::{RankAfterGame, RankShot};
use ls_domain::Role;
use ls_domain::config::client::{
    GAME_COST_COLOR, GAME_CURVE_MARGIN, GAME_CURVE_SIZE, GAME_CURVE_STOPS, GAME_CURVE_X_STEP_MIN,
    GAME_EVENT_COLORS, GAME_EVENT_LOST, GAME_EVENT_SHORT, GAME_MARKS, GAME_QUEUE_NAMES, GAME_TOP,
};
use ls_domain::config::coaching::{LANE_MINUTE, MIN_NORM_SAMPLE, MONEYBALL_DEATH_PTS};
use ls_domain::view::{
    DeathRow, GameAxis, GameDeaths, GameFinding, GameImpact, GamePage, GameRanking, LpGain,
    RankPlayer, RankTeam, StackEvent, TopEvent,
};
use ls_model::coaching::metrics::{Roles, death_trades, format_value, metric};
use ls_model::raw::{Event, Game, Participant, Timeline};
use ls_model::stats::py_sum;
use ls_model::winprob::impact::{KILL_TYPES, event_kind, impacts, scoring_team};
use ls_model::winprob::model::WinModel;
use ls_model::winprob::report::{curve_points, label};

use super::Champions;
use super::charts::{Band, Chart, Mark, Series, Tick, diverging, line_chart};
use super::home::tier_name;
use super::ranking::{Ranked, RankedTeam, ranking, role_label};
use super::text::{ago, clock, date_fr, fr, signed};

/// Les morts : un événement de mort, seul ou accompagné.
const DEATHS: [&str; 2] = ["death", "death_solo"];

/// Pourquoi la courbe manque sans timeline.
const NO_TIMELINE: &str =
    "Pas de timeline pour cette partie : la courbe et l'impact ne sont pas calculables.";
/// Pourquoi la courbe manque sans modèle (`ls-train` remplace `python -m src.winprob.retrain`).
const NO_MODEL: &str = "Modèle de win chance absent : lance `ls-train --save` pour l'entraîner.";
/// Pourquoi la courbe manque quand elle ne se trace pas.
const NO_CURVE: &str = "Courbe indisponible pour cette partie.";
/// Pourquoi l'impact manque quand la timeline existe.
const NO_IMPACT: &str = "Impact non calculé pour cette partie.";

/// Ce que la base sait de la partie, en dehors du brut.
#[derive(Debug, Clone, Default)]
pub struct PageReads {
    /// Poste de chaque participant (vide si la partie n'est pas analysée).
    pub roles: BTreeMap<i64, String>,
    /// Les lignes d'impact, dans l'ordre des événements.
    pub rows: Vec<GameImpactRow>,
    /// La photo de rang prise à la fin de la partie.
    pub rank: Option<RankAfterGame>,
    /// La prédiction de draft : probabilité et version du modèle.
    pub prediction: Option<(f64, String)>,
    /// Les axes jugés sur la partie.
    pub verdicts: Vec<GameVerdict>,
    /// Les constats de la partie.
    pub findings: Vec<FindingRow>,
}

/// Le logit de draft d'une partie pour la courbe (`draft_of`) : la partie et ses postes.
pub type DraftOf<'a> = dyn Fn(&Game, &Roles) -> f64 + 'a;

/// Le contexte de la page : champions, modèle, instant, revue ou consultation, logit de draft.
pub struct PageContext<'a> {
    /// Les champions de Data Dragon.
    pub champions: &'a Champions,
    /// Le modèle de win chance ; `None` : absent ou illisible.
    pub model: Option<&'a WinModel>,
    /// Maintenant, en secondes depuis l'époque Unix.
    pub now_s: i64,
    /// La revue qui suit la partie (`/postgame`).
    pub review: bool,
    /// Logit de draft de la partie pour la courbe (`recorded_draft`).
    pub draft: &'a DraftOf<'a>,
}

/// Une durée en ms de partie en « mm:ss » (`clock`).
fn clock_ms(ms: i64) -> String {
    clock(ms.div_euclid(1000))
}

/// Le poste d'un participant, tel que la base le stocke.
fn role_of(roles: &BTreeMap<i64, String>, pid: i64) -> Option<Role> {
    roles.get(&pid)?.parse().ok()
}

/// Les postes de la base, sous la forme que lisent `game_draft` et `impacts`.
fn roles_map(roles: &BTreeMap<i64, String>) -> Roles {
    roles
        .keys()
        .map(|&pid| (pid, role_of(roles, pid)))
        .collect()
}

/// Les participants par identifiant.
fn players_of(game: &Game) -> HashMap<i64, &Participant> {
    game.participants
        .iter()
        .map(|p| (p.participant_id, p))
        .collect()
}

/// Première lettre en capitale, le reste en minuscules (`str.capitalize`).
fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect()
    })
}

/// `round(value, 1)` : l'arrondi du Python, exact sur la valeur binaire (égalité au pair).
pub(crate) fn round1(value: f64) -> f64 {
    format!("{value:.1}").parse().unwrap_or(value)
}

/// Points de win chance signés, à la française, sans « −0,0 » (`_pts`).
pub(crate) fn pts(delta: f64) -> String {
    let points = round1(delta * 100.0);
    if points == 0.0 {
        fr(0.0, 1)
    } else {
        signed(points, 1)
    }
}

/// La file de la partie : son nom, à défaut son identifiant.
pub(crate) fn queue_name(queue_id: i64) -> String {
    GAME_QUEUE_NAMES
        .iter()
        .find(|(id, _)| *id == queue_id)
        .map_or_else(|| queue_id.to_string(), |(_, name)| (*name).to_owned())
}

/// Durée de la partie en secondes : `duration_s`, à défaut `gameDuration` du brut (`duration_s or …`).
pub(crate) fn duration_of(record: &CapturedGame, game: &Game) -> i64 {
    match record.duration_s {
        Some(seconds) if seconds != 0 => seconds,
        #[allow(clippy::cast_possible_truncation)]
        _ => game.game_duration.map_or(0, |seconds| seconds as i64),
    }
}

/// Fin de la partie : son début plus sa durée, en secondes depuis l'époque Unix (`_ended`).
pub(crate) fn ended_s(record: &CapturedGame, game: &Game) -> i64 {
    record.created_ms.div_euclid(1000) + duration_of(record, game)
}

/// L'adversaire de voie : le joueur de l'autre équipe au même poste (`_opponent`).
pub(crate) fn opponent_of<'a>(
    game: &'a Game,
    roles: &BTreeMap<i64, String>,
    pid: i64,
) -> Option<&'a Participant> {
    let role = roles.get(&pid)?;
    let mine = game
        .participants
        .iter()
        .find(|p| p.participant_id == pid)?
        .team_id;
    game.participants
        .iter()
        .find(|p| p.team_id != mine && roles.get(&p.participant_id) == Some(role))
}

/// L'impact cumulé du participant ; `None` sans ligne (`_player_impact`).
pub(crate) fn player_impact(rows: &[GameImpactRow], pid: i64) -> Option<f64> {
    let own: Vec<f64> = rows
        .iter()
        .filter(|row| row.participant_id == pid)
        .map(|row| row.delta_p)
        .collect();
    (!own.is_empty()).then(|| py_sum(own))
}

/// Vrai si la partie a fini en remake (sortie précoce), d'après le brut du joueur (`_remake`).
fn remake(me: &Participant) -> bool {
    me.stats.game_ended_in_early_surrender
}

/// L'encart LP de la revue, seule source de l'affichage : ton « gain », « loss » ou « flat » (variation
/// nulle ou inconnue), variation affichée, valeur absolue pour le compteur, mention « remake » pour une
/// variation nulle. `None` sans photo de rang (`lp_view`).
#[must_use]
pub fn lp_view(rank: Option<&RankAfterGame>, remake: bool) -> Option<LpGain> {
    let rank = rank?;
    let delta = rank.lp_delta;
    let (tone, shown) = match delta {
        None => ("flat", None),
        Some(0) => ("flat", Some("0".to_owned())),
        #[allow(clippy::cast_precision_loss)]
        Some(delta) => (
            if delta > 0 { "gain" } else { "loss" },
            Some(signed(delta as f64, 0)),
        ),
    };
    let shot = RankShot {
        captured: String::new(),
        queue: rank.queue.clone(),
        tier: rank.tier.clone(),
        division: rank.division.clone(),
        lp: rank.lp,
        wins: None,
        losses: None,
        lp_delta: None,
        game_id: None,
    };
    Some(LpGain {
        delta: shown,
        tone: tone.to_owned(),
        value: delta.unwrap_or(0).abs(),
        rank: format!("{} · {} LP", tier_name(&shot), rank.lp),
        note: (remake && delta == Some(0)).then(|| "remake".to_owned()),
    })
}

/// L'encart LP d'une partie capturée, relu seul quand sa photo de rang arrive après l'ouverture de la
/// revue ; `None` pour un brut illisible ou sans photo (`game_lp`).
#[must_use]
pub fn lp_of(record: &CapturedGame, rank: Option<&RankAfterGame>) -> Option<LpGain> {
    let game: Game = serde_json::from_str(&record.game).ok()?;
    let me = players_of(&game).get(&record.participant_id?).copied()?;
    lp_view(rank, remake(me))
}

// ---------- événements ----------

/// Un événement de la partie, du point de vue de l'équipe du joueur.
struct Ev {
    ts: i64,
    time: String,
    label: String,
    who: String,
    short: String,
    delta: f64,
    delta_text: String,
    color: String,
    mine: bool,
    mine_delta: f64,
}

/// Le libellé court d'une famille d'événement : `SHORT`, à défaut son libellé de rapport.
fn short_of(kind: &str) -> String {
    GAME_EVENT_SHORT
        .iter()
        .find(|(known, _)| *known == kind)
        .map_or_else(
            || capitalize(label(kind).unwrap_or(kind)),
            |(_, short)| (*short).to_owned(),
        )
}

/// Le nom du champion du participant `id`.
fn name_in(players: &HashMap<i64, &Participant>, champions: &Champions, id: i64) -> String {
    champions.name(players.get(&id).map_or(0, |p| p.champion_id))
}

/// (libellé, qui, libellé court) de l'événement du point de vue de l'équipe du joueur (`_describe`).
fn describe(
    kind: &str,
    event: &Event,
    pid: i64,
    teams: &BTreeMap<i64, i64>,
    name: &dyn Fn(i64) -> String,
) -> (String, String, String) {
    let names = |ids: &[i64]| -> String {
        ids.iter()
            .filter(|id| teams.contains_key(id))
            .map(|&id| {
                if id == pid {
                    "toi".to_owned()
                } else {
                    name(id)
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mine = teams.get(&pid).copied();
    let mut involved = vec![event.killer_id];
    involved.extend(&event.assisting_participant_ids);
    if kind == "kill" {
        let (victim, killer) = (event.victim_id, event.killer_id);
        if victim == pid {
            let solo = teams.contains_key(&killer) && event.assisting_participant_ids.is_empty();
            let who = names(&involved);
            return (
                if solo { "Mort solo" } else { "Mort" }.to_owned(),
                if who.is_empty() {
                    String::new()
                } else {
                    format!("tué par {who}")
                },
                "Mort".to_owned(),
            );
        }
        if teams.get(&victim).copied() == mine {
            return (
                format!("Mort de {}", name(victim)),
                names(&[killer]),
                "Mort".to_owned(),
            );
        }
        return (
            format!("Kill sur {}", name(victim)),
            names(&involved),
            "Kill".to_owned(),
        );
    }
    let won = scoring_team(event, teams) == mine;
    let title = match kind {
        "tower" | "inhibitor" if won => capitalize(if kind == "tower" {
            "tour détruite"
        } else {
            "inhibiteur détruit"
        }),
        "tower" | "inhibitor" => GAME_EVENT_LOST
            .iter()
            .find(|(known, _)| *known == kind)
            .map_or_else(String::new, |(_, lost)| (*lost).to_owned()),
        "grubs" => format!("Larves {}", if won { "prises" } else { "perdues" }),
        _ => format!(
            "{} {}",
            capitalize(label(kind).unwrap_or(kind)),
            if won { "pris" } else { "perdu" }
        ),
    };
    (
        title,
        if won { names(&involved) } else { String::new() },
        short_of(kind),
    )
}

/// Les événements de la partie avec leur ΔP du point de vue de l'équipe du joueur, par ordre
/// chronologique. Un kill compte par la ligne de sa victime, un objectif par celles de l'équipe qui le
/// prend (les autres lignes en sont le partage entre joueurs) (`_events`).
fn events_of(
    rows: &[GameImpactRow],
    timeline: &Timeline,
    game: &Game,
    pid: i64,
    champions: &Champions,
) -> Vec<Ev> {
    let players = players_of(game);
    let teams: BTreeMap<i64, i64> = players.iter().map(|(&id, p)| (id, p.team_id)).collect();
    let mut index: BTreeMap<(i64, &str), Vec<&Event>> = BTreeMap::new();
    for frame in &timeline.frames {
        for event in &frame.events {
            if let Some(kind) = event_kind(event) {
                index
                    .entry((event.timestamp, kind))
                    .or_default()
                    .push(event);
            }
        }
    }
    let mut groups: BTreeMap<(i64, String), Vec<&GameImpactRow>> = BTreeMap::new();
    for row in rows {
        let kind = if KILL_TYPES.contains(&row.event_type.as_str()) {
            "kill"
        } else {
            row.event_type.as_str()
        };
        groups
            .entry((row.event_ms, kind.to_owned()))
            .or_default()
            .push(row);
    }
    let name = |id: i64| name_in(&players, champions, id);
    let mine_team = teams.get(&pid).copied();
    let is_death = |row: &&&GameImpactRow| DEATHS.contains(&row.event_type.as_str());
    let mut events = Vec::new();
    for ((ts, kind), group) in &groups {
        let candidates = index
            .get(&(*ts, kind.as_str()))
            .map_or(&[][..], Vec::as_slice);
        let victims: Vec<i64> = group
            .iter()
            .filter(|row| DEATHS.contains(&row.event_type.as_str()))
            .map(|row| row.participant_id)
            .collect();
        let Some(event) = candidates
            .iter()
            .find(|e| victims.contains(&e.victim_id))
            .or(candidates.first())
        else {
            continue;
        };
        let primary: Vec<&&GameImpactRow> = if kind == "kill" {
            group.iter().filter(is_death).collect()
        } else {
            group.iter().collect()
        };
        let delta = py_sum(primary.iter().map(|row| {
            let side = if teams.get(&row.participant_id).copied() == mine_team {
                1.0
            } else {
                -1.0
            };
            side * row.delta_p
        }));
        let own: Vec<&&GameImpactRow> = group.iter().filter(|r| r.participant_id == pid).collect();
        let (title, who, short) = describe(kind, event, pid, &teams, &name);
        let color = if delta < 0.0 {
            GAME_COST_COLOR
        } else {
            GAME_EVENT_COLORS
                .iter()
                .find(|(known, _)| known == kind)
                .map_or(GAME_COST_COLOR, |(_, color)| color)
        };
        events.push(Ev {
            ts: *ts,
            time: clock_ms(*ts),
            label: title,
            who,
            short,
            delta,
            delta_text: pts(delta),
            color: color.to_owned(),
            mine: !own.is_empty(),
            mine_delta: py_sum(own.iter().map(|row| row.delta_p)),
        });
    }
    events
}

/// Les `limit` événements au plus grand impact (valeur absolue), le plus grand d'abord ; à égalité,
/// l'ordre de la partie.
fn biggest(events: &[Ev], limit: usize) -> Vec<&Ev> {
    let mut sorted: Vec<&Ev> = events.iter().collect();
    sorted.sort_by(|a, b| b.delta.abs().total_cmp(&a.delta.abs()));
    sorted.truncate(limit);
    sorted
}

/// Position (en %) de la barre divergente d'un événement : la plus grande remplit la demi-largeur.
fn bar(delta: f64, biggest: f64) -> (f64, f64) {
    let (left, width) = diverging(delta, biggest, 50.0);
    (round1(left), round1(width))
}

// ---------- courbe ----------

/// Win chance (0 à 100) de la courbe à `minute`, par interpolation entre deux images (`_curve_at`).
fn curve_at(points: &[(f64, f64)], minute: f64) -> f64 {
    if minute <= points[0].0 {
        return points[0].1 * 100.0;
    }
    for pair in points.windows(2) {
        let ((m0, p0), (m1, p1)) = (pair[0], pair[1]);
        if m0 <= minute && minute <= m1 {
            let span = if m1 - m0 == 0.0 { 1.0 } else { m1 - m0 };
            return (p0 + (p1 - p0) * ((minute - m0) / span)) * 100.0;
        }
    }
    points[points.len() - 1].1 * 100.0
}

/// Un repère de filet de l'axe vertical.
fn rule(value: f64, label: &str, color: &'static str, dash: &'static str) -> Tick<'static> {
    Tick {
        value,
        label: label.to_owned(),
        color,
        dash,
        label_color: "var(--muted-2)",
    }
}

/// La courbe de win chance de l'équipe du joueur, repères des plus gros événements (`_curve_chart`).
fn curve_chart(points: &[(f64, f64)], events: &[Ev]) -> String {
    let end = points[points.len() - 1].0.max(1.0);
    let percent: Vec<(f64, f64)> = points.iter().map(|&(m, p)| (m, p * 100.0)).collect();
    let desc = format!(
        "Probabilité de victoire de ton équipe minute par minute, de {:.0} % à {:.0} % en fin de partie",
        percent[0].1,
        percent[percent.len() - 1].1,
    );
    let marks: Vec<Mark> = biggest(events, GAME_MARKS)
        .into_iter()
        .map(|e| {
            #[allow(clippy::cast_precision_loss)]
            let minute = e.ts as f64 / 60_000.0;
            Mark {
                x: minute,
                y: curve_at(points, minute),
                color: e.color.clone(),
                label: e.short.clone(),
                above: e.delta >= 0.0,
            }
        })
        .collect();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let x_ticks = (0..=end as u32)
        .step_by(GAME_CURVE_X_STEP_MIN as usize)
        .map(|m| Tick::new(f64::from(m), format!("{m} min")))
        .collect();
    let chart = Chart {
        size: GAME_CURVE_SIZE,
        margin: GAME_CURVE_MARGIN,
        x_domain: (0.0, end),
        y_domain: (0.0, 100.0),
        uid: "partie",
        title: "Chance de victoire",
        desc: &desc,
        x_ticks,
        y_ticks: vec![
            rule(0.0, "0 %", "oklch(0.74 0.11 55 / 0.12)", ""),
            rule(50.0, "50 %", "oklch(0.74 0.11 55 / 0.45)", "4 5"),
            rule(100.0, "100 %", "oklch(0.74 0.11 55 / 0.12)", ""),
        ],
        bands: vec![
            Band {
                lo: 50.0,
                hi: 100.0,
                color: "oklch(0.82 0.15 165 / 0.05)",
            },
            Band {
                lo: 0.0,
                hi: 50.0,
                color: "oklch(0.72 0.21 345 / 0.06)",
            },
        ],
        marks,
    };
    let series = Series {
        points: &percent,
        stops: &GAME_CURVE_STOPS,
        width: 3.0,
        area: true,
        dots: false,
        trace_ms: 2600,
        delay_ms: 400,
        end_label: String::new(),
    };
    line_chart(&[series], &chart)
}

// ---------- morts avant la fin de la phase de lane ----------

/// Libellé court de l'événement qui échange une mort, suivi de son heure. Un objectif que le modèle ne
/// suit pas (Atakhan) se dit « Objectif » (`_traded`).
fn traded(trade: &Event, name: &dyn Fn(i64) -> String) -> String {
    let text = match event_kind(trade) {
        None => "Objectif".to_owned(),
        Some("kill") => format!("Kill sur {}", name(trade.victim_id)),
        Some(kind) => short_of(kind),
    };
    format!("{text} {}", clock_ms(trade.timestamp))
}

/// Les morts de `pid` avant `LANE_MINUTE` : tueur, échange, ΔP, et les taux mesurés de son poste
/// (`_deaths`, SPEC-36 §4.3).
fn deaths_of(
    game: &Game,
    timeline: &Timeline,
    pid: i64,
    role: Option<Role>,
    rows: &[GameImpactRow],
    champions: &Champions,
) -> GameDeaths {
    let players = players_of(game);
    let name = |id: i64| name_in(&players, champions, id);
    let mut impact_at: BTreeMap<i64, f64> = BTreeMap::new();
    for row in rows {
        if row.participant_id == pid && DEATHS.contains(&row.event_type.as_str()) {
            *impact_at.entry(row.event_ms).or_default() += row.delta_p;
        }
    }
    let out: Vec<DeathRow> = death_trades(game, timeline, pid, LANE_MINUTE)
        .into_iter()
        .map(|trade| {
            let death = trade.death;
            let killer = players.get(&death.killer_id);
            DeathRow {
                time: clock_ms(death.timestamp),
                killer: killer.map_or_else(
                    || "Tourelle / sbires".to_owned(),
                    |killer| champions.name(killer.champion_id),
                ),
                solo: killer.is_some() && death.assisting_participant_ids.is_empty(),
                traded: trade.trade.map(|event| traded(event, &name)),
                delta_text: impact_at
                    .get(&death.timestamp)
                    .map_or_else(|| "—".to_owned(), |delta| format!("{} pts", pts(*delta))),
            }
        })
        .collect();
    let rates = role.and_then(|role| {
        let (_, (death_pts, untraded_pts)) = MONEYBALL_DEATH_PTS
            .iter()
            .find(|(known, _)| *known == role)?;
        Some(format!(
            "Taux mesurés en {} : une mort ≈ {} pts, une mort sans contrepartie ≈ {} pts (SPEC-35)",
            role_label(Some(role.as_str()))?,
            signed(*death_pts, 1),
            signed(*untraded_pts, 1),
        ))
    });
    GameDeaths {
        untraded: out.iter().filter(|row| row.traded.is_none()).count(),
        rows: out,
        rates,
    }
}

// ---------- page ----------

/// Ce que la valeur des avances a changé avec l'horloge, hors des événements, pour l'équipe du joueur
/// (non attribuable). Recalculé avec le modèle qui a produit les lignes stockées : d'une autre version, il
/// ne leur correspondrait plus et n'est pas affiché (`_residual`).
fn residual(
    model: Option<&WinModel>,
    game: &Game,
    timeline: &Timeline,
    rows: &[GameImpactRow],
    team: i64,
) -> Option<f64> {
    let model = model?;
    let stored = rows.first()?.model_version.split('+').next()?;
    if stored != model.version() {
        return None;
    }
    impacts(model, game, timeline, None)
        .team(team)
        .map(|summary| summary.unattributed)
}

/// Ce que la page lit du brut.
struct Data<'a> {
    game: &'a Game,
    timeline: &'a Timeline,
    me: &'a Participant,
    pid: i64,
    reads: &'a PageReads,
}

/// Les plus coûteux ou les plus rentables des événements du joueur : ceux que `wanted` retient, du plus
/// grand au plus petit selon `order`, `GAME_TOP` au plus.
fn listed(mine: &[&Ev], wanted: fn(&Ev) -> bool, order: fn(&Ev) -> f64) -> Vec<TopEvent> {
    let mut picked: Vec<&&Ev> = mine.iter().filter(|e| wanted(e)).collect();
    picked.sort_by(|a, b| order(a).total_cmp(&order(b)));
    picked
        .into_iter()
        .take(GAME_TOP)
        .map(|e| TopEvent {
            time: e.time.clone(),
            label: e.label.clone(),
            who: e.who.clone(),
            delta_text: e.delta_text.clone(),
            color: e.color.clone(),
        })
        .collect()
}

/// L'impact par événement et les listes des plus gros événements du joueur.
fn impact_part(events: &[Ev], ctx: &PageContext<'_>, data: &Data<'_>) -> GameImpact {
    let mut stack = biggest(events, GAME_MARKS);
    stack.sort_by_key(|e| e.ts);
    let top = stack.iter().map(|e| e.delta.abs()).fold(0.0_f64, f64::max);
    let top = if top == 0.0 { 1.0 } else { top };
    let mine: Vec<&Ev> = events.iter().filter(|e| e.mine).collect();
    let attributed = py_sum(
        data.reads
            .rows
            .iter()
            .filter(|row| row.participant_id == data.pid)
            .map(|row| row.delta_p),
    );
    GameImpact {
        available: true,
        stack: stack
            .iter()
            .zip(0_i64..)
            .map(|(e, index)| {
                let (left, width) = bar(e.delta, top);
                StackEvent {
                    time: e.time.clone(),
                    label: e.label.clone(),
                    mine: e.mine,
                    delta: e.delta,
                    delta_text: e.delta_text.clone(),
                    color: e.color.clone(),
                    left,
                    width,
                    delay: 500 + index * 110,
                }
            })
            .collect(),
        costly: listed(&mine, |e| e.mine_delta < 0.0, |e| e.mine_delta),
        profitable: listed(&mine, |e| e.mine_delta > 0.0, |e| -e.mine_delta),
        attributed: Some(pts(attributed)),
        residual: residual(
            ctx.model,
            data.game,
            data.timeline,
            &data.reads.rows,
            data.me.team_id,
        )
        .map(pts),
    }
}

/// Le classement avec ses barres : la plus grande valeur remplit la demi-largeur.
fn ranking_view(teams: &[RankedTeam]) -> GameRanking {
    let scale = teams
        .iter()
        .flat_map(|team| &team.players)
        .map(|player| player.impact.abs())
        .fold(0.0_f64, f64::max);
    let scale = if scale == 0.0 { 1.0 } else { scale };
    let player = |p: &Ranked| {
        let (left, width) = bar(p.impact, scale);
        RankPlayer {
            rank: p.rank,
            champion: p.champion.clone(),
            portrait: p.portrait.clone(),
            role: p.role.clone(),
            kda: p.kda.clone(),
            me: p.me,
            badge: p.badge.map(str::to_owned),
            tone: if p.impact >= 0.0 { "gain" } else { "cost" }.to_owned(),
            impact_text: pts(p.impact),
            left,
            width,
        }
    };
    GameRanking {
        teams: teams
            .iter()
            .map(|team| RankTeam {
                win: team.win,
                mine: team.mine,
                players: team.players.iter().map(player).collect(),
            })
            .collect(),
    }
}

/// Les axes de travail jugés sur la partie.
fn axes_of(verdicts: &[GameVerdict]) -> Vec<GameAxis> {
    verdicts
        .iter()
        .filter_map(|verdict| {
            let def = metric(&verdict.metric)?;
            let value = format_value(&verdict.metric, verdict.value)?;
            let target = if verdict.reference == "objective" {
                "objectif OneTricks de ton champion".to_owned()
            } else {
                format!(
                    "{} {}",
                    if def.sense > 0 { "≥" } else { "≤" },
                    format_value(&verdict.metric, verdict.target)?
                )
            };
            Some(GameAxis {
                held: verdict.held,
                text: format!(
                    "Axe « {} » : {} ({value}, cible {target})",
                    def.label,
                    if verdict.held { "tenu" } else { "non tenu" },
                ),
            })
        })
        .collect()
}

/// (norme, objectif) formatés d'un constat ; `None` quand la référence manque ou est en construction
/// (norme sous `MIN_NORM_SAMPLE` parties). Un écart face à l'adversaire de lane a 0 pour norme
/// (`finding_reference`).
fn finding_reference(finding: &FindingRow) -> (Option<String>, Option<String>) {
    let reliable = usize::try_from(finding.norm_n.unwrap_or(0)).is_ok_and(|n| n >= MIN_NORM_SAMPLE);
    let norm = match finding.norm_mean {
        Some(mean) if reliable => {
            if metric(&finding.metric).is_some_and(|m| m.zero_sum) && mean == 0.0 {
                Some("0".to_owned())
            } else {
                format_value(&finding.metric, mean)
            }
        }
        _ => None,
    };
    let objective = finding
        .objective_value
        .and_then(|value| format_value(&finding.metric, value));
    (norm, objective)
}

/// Les écarts à la norme et à l'objectif.
fn findings_of(findings: &[FindingRow]) -> Vec<GameFinding> {
    findings
        .iter()
        .filter_map(|finding| {
            let (norm, objective) = finding_reference(finding);
            let parts: Vec<String> = [
                norm.map(|norm| format!("norme {norm}")),
                objective.map(|objective| format!("obj. {objective}")),
            ]
            .into_iter()
            .flatten()
            .collect();
            Some(GameFinding {
                label: metric(&finding.metric)?.label.to_owned(),
                value: format_value(&finding.metric, finding.value)?,
                reference: if parts.is_empty() {
                    "—".to_owned()
                } else {
                    parts.join(" · ")
                },
                good: finding.z >= 0.0,
            })
        })
        .collect()
}

/// La courbe de win chance et la note qui dit pourquoi elle manque.
fn curve_part(
    game: &Game,
    timeline: Option<&Timeline>,
    me: &Participant,
    roles: &Roles,
    ctx: &PageContext<'_>,
) -> (Vec<(f64, f64)>, Option<&'static str>) {
    let Some(timeline) = timeline else {
        return (Vec::new(), Some(NO_TIMELINE));
    };
    let Some(model) = ctx.model else {
        return (Vec::new(), Some(NO_MODEL));
    };
    let points = curve_points(model, game, timeline, me.team_id, (ctx.draft)(game, roles));
    let note = points.is_empty().then_some(NO_CURVE);
    (points, note)
}

/// Le titre de la page : la revue, ou la partie consultée avec sa date.
fn kicker(review: bool, ended: i64, now_s: i64) -> String {
    if review {
        format!("Revue de partie · {}", ago(ended, now_s))
    } else {
        format!("Partie du {} · {}", date_fr(ended), ago(ended, now_s))
    }
}

/// La page d'une partie capturée ; `None` si son brut est illisible. `ctx.review` : la revue qui suit la
/// partie (`/postgame`), au lieu de la partie consultée plus tard (`game_page`).
#[must_use]
pub fn game_page(
    record: &CapturedGame,
    reads: &PageReads,
    ctx: &PageContext<'_>,
) -> Option<GamePage> {
    let game: Game = serde_json::from_str(&record.game).ok()?;
    let timeline: Option<Timeline> = record
        .timeline
        .as_deref()
        .filter(|text| !text.is_empty())
        .and_then(|text| serde_json::from_str(text).ok());
    let pid = record.participant_id?;
    let me = players_of(&game).get(&pid).copied()?;
    let win = me.stats.win?;
    let (ended, champions) = (ended_s(record, &game), ctx.champions);
    let roles = roles_map(&reads.roles);
    let (points, curve_note) = curve_part(&game, timeline.as_ref(), me, &roles, ctx);
    let mut page = GamePage {
        game_id: record.id,
        review: ctx.review,
        kicker: kicker(ctx.review, ended, ctx.now_s),
        win,
        title: if win { "Victoire" } else { "Défaite" }.to_owned(),
        champion: champions.name(me.champion_id),
        role: role_label(reads.roles.get(&pid).map(String::as_str)),
        opponent: opponent_of(&game, &reads.roles, pid).map(|p| champions.name(p.champion_id)),
        duration: clock(duration_of(record, &game)),
        queue: queue_name(record.queue_id),
        date: date_fr(ended),
        ago: ago(ended, ctx.now_s),
        predicted: reads.prediction.as_ref().map(|(probability, version)| {
            format!("{} % · modèle {version}", fr(probability * 100.0, 1))
        }),
        curve: None,
        curve_note: curve_note.map(str::to_owned),
        impact_note: None,
        impact: GameImpact {
            available: false,
            stack: Vec::new(),
            costly: Vec::new(),
            profitable: Vec::new(),
            attributed: None,
            residual: None,
        },
        deaths: None,
        ranking: None,
        lp: lp_view(reads.rank.as_ref(), remake(me)),
        axes: axes_of(&reads.verdicts),
        findings: findings_of(&reads.findings),
    };
    if let Some(timeline) = &timeline {
        page.deaths = Some(deaths_of(
            &game,
            timeline,
            pid,
            role_of(&reads.roles, pid),
            &reads.rows,
            champions,
        ));
        let events = if reads.rows.is_empty() {
            Vec::new()
        } else {
            events_of(&reads.rows, timeline, &game, pid, champions)
        };
        if events.is_empty() {
            page.impact_note = Some(NO_IMPACT.to_owned());
        } else {
            let data = Data {
                game: &game,
                timeline,
                me,
                pid,
                reads,
            };
            page.impact = impact_part(&events, ctx, &data);
            page.ranking = ranking(&reads.rows, &game, &reads.roles, pid, champions)
                .map(|teams| ranking_view(&teams));
        }
        if !points.is_empty() {
            page.curve = Some(curve_chart(&points, &events));
        }
    }
    Some(page)
}
