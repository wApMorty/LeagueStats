//! L'écran « En partie » : état, horloge, win chance, courbe, build suivi, face-à-face de la draft et
//! plan de jeu (`en_partie_view` et tout ce qu'il appelle, `src/client/en_partie.py`).
//!
//! Fonctions pures : la partie, l'analyse de fin de draft, les objets de Data Dragon, les champions et
//! la forme des joueurs entrent, la vue de [`ls_domain::view`] sort (sonde de parité `client_ingame`).
//! L'éclaireur est lu par nom de champion : aucun identifiant de joueur ne sort.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use ls_domain::config::client::{
    GAME_COST_COLOR, GAME_CURVE_MARGIN, GAME_CURVE_STOPS, GAME_CURVE_X_STEP_MIN, GAME_MARK_KINDS,
    GAME_MARKS, INGAME_CURVE_SIZE, REALITY_NAMED_MAX, SCOUT_BADGE_WINDOW, SCOUT_IMPACT_QUARTILES,
    SCOUT_MIN_IMPACT_GAMES,
};
use ls_domain::config::draft::DUEL_ARROW_THRESHOLDS;
use ls_domain::config::lcu::INGAME_LATE_START_S;
use ls_domain::config::winprob::SCOUT_WINDOWS;
use ls_domain::view::{
    AnalysisView, BuildBlock, BuildItem, BuildMissing, BuildPlan, BuildSkills, BuildSub, BuildView,
    CurveView, FaceDuel, FaceRow, FaceScore, FormPill, IngameIdle, IngameLive, IngameView,
    NextItem, RealityLine,
};
use ls_draft::final_analysis::{FinalAnalysis, PlanReport, ScoreLine};
use ls_live::{InGame, LiveState, PlayerForm, ScoutReport};
use ls_model::winprob::form::Form;
use serde_json::Value;

pub use crate::assets::{ItemInfo, Items};

use super::Champions;
use super::charts::{Band, Chart, Mark, Series, Tick, line_chart};
use super::plan::{GamePlan, duel_from_value, plan_view};
use super::queue::truthy;

/// Commande qui entraîne le modèle de win chance (`TRAIN_COMMAND`).
const TRAIN_COMMAND: &str = "python -m src.winprob.retrain --force";

/// Temps de jeu en `m:ss` (`clock`).
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn clock(seconds: f64) -> String {
    let total = seconds as i64;
    format!("{}:{:02}", total.div_euclid(60), total.rem_euclid(60))
}

/// `f"{value:+.1f}"` (`_points`).
fn points(value: f64) -> String {
    format!("{value:+.1}")
}

/// `round(valeur)` : l'égalité exacte va au pair.
#[allow(clippy::cast_possible_truncation)]
fn round(value: f64) -> i64 {
    value.round_ties_even() as i64
}

/// « 1 partie », « 5 parties » (`_window_label`).
fn window_label(count: usize) -> String {
    if count == 1 {
        "1 partie".to_owned()
    } else {
        format!("{count} parties")
    }
}

/// Une ligne de l'infobulle : parties, V %, KDA, CS/min, sur ce champion, ΔP (`_form_line`).
fn form_line(form: &Form) -> String {
    let mut parts = vec![
        format!(
            "{} : {} % V",
            window_label(form.n),
            round(form.win_rate.unwrap_or(0.0) * 100.0)
        ),
        format!("KDA {:.1}", form.kda.unwrap_or(0.0)),
    ];
    if let Some(cs_min) = form.cs_min {
        parts.push(format!("{cs_min:.1} CS/min"));
    }
    parts.push(format!("{} sur ce champion", form.on_champion));
    if let Some(impact) = form.impact {
        parts.push(format!(
            "ΔP {} ({})",
            points(impact),
            window_label(form.impact_n)
        ));
    }
    parts.join(" · ")
}

/// La pastille de forme d'un champion (`_form`) : le ΔP moyen à la fenêtre `SCOUT_BADGE_WINDOW` quand il
/// y a assez d'impacts, sinon le taux de victoire ; `tone` situe ce ΔP par rapport aux quartiles mesurés.
fn form_pill(player: Option<&PlayerForm>) -> Option<FormPill> {
    let player = player?;
    let pending = player.pending;
    let neutral = |label: &str, detail: Vec<String>| FormPill {
        label: label.to_owned(),
        tone: "neutral".to_owned(),
        n: 0,
        short: false,
        detail,
        pending,
    };
    if !player.ready {
        return Some(neutral("…", Vec::new()));
    }
    if player.failed {
        return Some(neutral("—", vec!["Historique indisponible".to_owned()]));
    }
    let none = Form {
        n: 0,
        win_rate: None,
        kda: None,
        cs_min: None,
        on_champion: 0,
        impact: None,
        impact_n: 0,
    };
    let badge = player.windows.get(&SCOUT_BADGE_WINDOW).unwrap_or(&none);
    let n = badge.n;
    let mut detail: Vec<String> = SCOUT_WINDOWS
        .iter()
        .filter_map(|window| player.windows.get(window))
        .filter(|form| form.n > 0)
        .map(form_line)
        .collect();
    let (mut tone, mut label) = ("neutral", "—".to_owned());
    if n == 0 {
        detail = vec!["Aucune partie classée récente".to_owned()];
    } else if let (true, Some(impact)) = (badge.impact_n >= SCOUT_MIN_IMPACT_GAMES, badge.impact) {
        let (low, high) = SCOUT_IMPACT_QUARTILES;
        label = points(impact);
        tone = if impact <= low {
            "low"
        } else if impact >= high {
            "high"
        } else {
            "mid"
        };
    } else {
        label = format!("{} % V", round(badge.win_rate.unwrap_or(0.0) * 100.0));
    }
    if pending > 0 {
        detail.push(format!("impacts en cours : {}", window_label(pending)));
    }
    Some(FormPill {
        label,
        tone: tone.to_owned(),
        n,
        short: n < SCOUT_BADGE_WINDOW,
        detail,
        pending,
    })
}

/// Un champion du face-à-face (`_score`) ; `thin` quand ses données sont trop minces pour être chiffrées.
/// Portrait et nom de Data Dragon quand `champions` reconnaît le champion.
fn score(
    line: Option<&ScoreLine>,
    champions: Option<&Champions>,
    corrected: &HashSet<String>,
    by_name: Option<&HashMap<String, &PlayerForm>>,
) -> Option<FaceScore> {
    let line = line?;
    let thin = line.matchup.is_none();
    let known = champions.and_then(|champions| champions.by_name(&line.name));
    let form = match (&known, by_name) {
        (Some((name, _)), Some(by_name)) => form_pill(by_name.get(*name).copied()),
        _ => None,
    };
    let matchup = line.matchup.map(points);
    let synergy = points(line.synergy);
    let shown = |text: String| (!thin).then_some(text);
    Some(FaceScore {
        name: known
            .as_ref()
            .map_or_else(|| line.name.clone(), |(name, _)| (*name).to_owned()),
        img: known.as_ref().map(|(_, img)| img.clone()),
        thin,
        detail: shown(format!(
            "Matchups {} · Synergies {synergy}",
            matchup.as_deref().unwrap_or_default()
        )),
        matchup: matchup.filter(|_| !thin),
        synergy: shown(synergy),
        total: shown(points(line.total)),
        corrected: corrected.contains(&line.name),
        form,
    })
}

/// Le duel direct : camp avantagé et nombre de chevrons (`_duel`).
fn duel(value: Option<f64>) -> FaceDuel {
    let Some(value) = value else {
        return FaceDuel {
            side: "none".to_owned(),
            chevrons: 0,
            text: "?".to_owned(),
        };
    };
    let chevrons = DUEL_ARROW_THRESHOLDS
        .iter()
        .filter(|step| value.abs() >= **step)
        .count();
    let side = match chevrons {
        0 => "even",
        _ if value > 0.0 => "ally",
        _ => "enemy",
    };
    FaceDuel {
        side: side.to_owned(),
        chevrons,
        text: points(value),
    }
}

/// Le texte d'un champ de la charge `reality`, tel que Python l'écrirait.
fn text_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

/// La ligne d'état des postes selon `reality.state` ; `None` sans charge (`_reality_line`).
fn reality_line(reality: Option<&Value>) -> Option<RealityLine> {
    let reality = reality.filter(|reality| truthy(reality))?;
    let state = reality.get("state").and_then(Value::as_str)?;
    let text = match state {
        "ok" => {
            let checked = reality.get("checked").and_then(Value::as_i64).unwrap_or(0);
            format!("Postes vérifiés en partie : {checked} sur {checked} conformes")
        }
        "corrected" => {
            let mismatches = mismatches_of(reality);
            let mut names = mismatches
                .iter()
                .take(REALITY_NAMED_MAX)
                .map(|m| {
                    format!(
                        "{} ({}, prédit {})",
                        text_of(m.get("champion")),
                        text_of(m.get("real")),
                        text_of(m.get("predicted"))
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            if mismatches.len() > REALITY_NAMED_MAX {
                let _ = write!(names, " et {} autres", mismatches.len() - REALITY_NAMED_MAX);
            }
            let done = if reality.get("build").is_none_or(truthy) {
                "Face-à-face et build recalculés"
            } else {
                "Face-à-face recalculé, build conservée"
            };
            format!("Postes corrigés en partie : {names}. {done}")
        }
        "partial" => "Postes adverses non lus en partie : analyse de la draft conservée".to_owned(),
        _ => return None,
    };
    Some(RealityLine {
        state: state.to_owned(),
        text,
    })
}

/// Les écarts de poste de la charge `reality`.
fn mismatches_of(reality: &Value) -> Vec<&Value> {
    reality
        .get("mismatches")
        .and_then(Value::as_array)
        .map(|list| list.iter().collect())
        .unwrap_or_default()
}

/// Le face-à-face de la draft tel que `FinalAnalysis` le porte (`analysis_view`). `players` : la forme
/// des joueurs ; sans elle, aucune pastille.
fn analysis_view(
    analysis: &FinalAnalysis,
    champions: Option<&Champions>,
    players: Option<&ScoutReport>,
) -> AnalysisView {
    let reality = analysis.reality.as_ref();
    let corrected: HashSet<String> = reality
        .map(mismatches_of)
        .unwrap_or_default()
        .iter()
        .filter_map(|m| Some(m.get("champion")?.as_str()?.to_owned()))
        .collect();
    let by_name: Option<HashMap<String, &PlayerForm>> = match (champions, players) {
        (Some(champions), Some(players)) if !players.is_empty() => Some(
            players
                .values()
                .map(|player| {
                    let name = player
                        .champion_id
                        .map_or_else(|| "Champion None".to_owned(), |id| champions.name(id));
                    (name, player)
                })
                .collect(),
        ),
        _ => None,
    };
    let rows = analysis
        .lines
        .iter()
        .map(|line| FaceRow {
            ally: score(line.ally.as_ref(), champions, &corrected, by_name.as_ref()),
            enemy: score(line.enemy.as_ref(), champions, &corrected, by_name.as_ref()),
            duel: duel(line.duel),
        })
        .collect();
    AnalysisView {
        rows,
        // `round(x, 1)` : le décimal le plus proche, l'égalité exacte au pair.
        probability: format!("{:.1}", analysis.win_probability * 100.0)
            .parse()
            .unwrap_or_default(),
        diff: points(analysis.draft_diff),
        evaluation: analysis.evaluation.clone(),
        reality: reality_line(reality),
    }
}

/// Win chance (0 à 100) de la série à `minute`, par interpolation entre deux points (`_curve_at`).
fn curve_at(series: &[(f64, f64)], minute: f64) -> f64 {
    if minute <= series[0].0 {
        return series[0].1;
    }
    for pair in series.windows(2) {
        let ((m0, p0), (m1, p1)) = (pair[0], pair[1]);
        if (m0..=m1).contains(&minute) {
            let span = if m1 - m0 == 0.0 { 1.0 } else { m1 - m0 };
            return p0 + (p1 - p0) * ((minute - m0) / span);
        }
    }
    series[series.len() - 1].1
}

/// La courbe de win chance en direct : le tracé (`None` sous deux points) et ce qu'il faut en dire
/// (`curve_view`).
#[allow(
    clippy::too_many_lines,
    reason = "un seul tracé : bandes, marques, repères et note"
)]
fn curve_view(game: &InGame) -> CurveView {
    let series = &game.series;
    if series.len() < 2 {
        return CurveView {
            chart: None,
            note: Some("La courbe apparaît après quelques secondes de partie.".to_owned()),
        };
    }
    let points: Vec<(f64, f64)> = series.iter().map(|(t, p)| (t / 60.0, p * 100.0)).collect();
    let (first, last) = (points[0], points[points.len() - 1]);
    let mine = game
        .me
        .as_ref()
        .and_then(|me| me.get("team"))
        .filter(|team| truthy(team))
        .and_then(Value::as_str)
        .unwrap_or("ORDER");
    let from = game.objectives.len().saturating_sub(GAME_MARKS);
    let marks: Vec<Mark> = game.objectives[from..]
        .iter()
        .filter_map(|objective| {
            let minute = objective.t / 60.0;
            if !(first.0..=last.0).contains(&minute) {
                return None; // avant le premier point : le client s'est ouvert en cours de partie
            }
            let (_, color, label) = GAME_MARK_KINDS
                .iter()
                .find(|(kind, ..)| *kind == objective.kind)?;
            let ours = objective.team.as_deref() == Some(mine);
            Some(Mark {
                x: minute,
                y: curve_at(&points, minute),
                color: (if ours { *color } else { GAME_COST_COLOR }).to_owned(),
                label: if ours {
                    (*label).to_owned()
                } else {
                    format!("{label} adverse")
                },
                above: ours,
            })
        })
        .collect();
    let end = last.0.max(1.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let x_ticks = (0..=end as u32)
        .step_by(GAME_CURVE_X_STEP_MIN as usize)
        .map(|minute| Tick::new(f64::from(minute), format!("{minute} min")))
        .collect();
    let faint = "oklch(0.74 0.11 55 / 0.12)";
    let chart = line_chart(
        &[Series {
            points: &points,
            stops: &GAME_CURVE_STOPS,
            width: 3.0,
            area: true,
            dots: false,
            trace_ms: 1200,
            delay_ms: 200,
            end_label: format!("{:.0} %", last.1),
        }],
        &Chart {
            size: INGAME_CURVE_SIZE,
            margin: GAME_CURVE_MARGIN,
            x_domain: (0.0, end),
            y_domain: (0.0, 100.0),
            uid: "enpartie",
            title: "Chance de victoire en direct",
            desc: &format!(
                "Probabilité de victoire de ton équipe depuis {:.0} min, {:.0} % maintenant",
                first.0, last.1
            ),
            x_ticks,
            y_ticks: vec![
                Tick {
                    color: faint,
                    ..Tick::new(0.0, "0 %")
                },
                Tick {
                    color: "oklch(0.74 0.11 55 / 0.45)",
                    dash: "4 5",
                    ..Tick::new(50.0, "50 %")
                },
                Tick {
                    color: faint,
                    ..Tick::new(100.0, "100 %")
                },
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
        },
    );
    let started_late = series[0].0 > INGAME_LATE_START_S;
    CurveView {
        chart: Some(chart),
        note: started_late.then(|| {
            format!(
                "Courbe tracée depuis {} : le client s'est ouvert en cours de partie, le début \
                 n'est pas tracé.",
                clock(series[0].0)
            )
        }),
    }
}

/// Or qu'il reste à payer pour `item` : son coût d'assemblage plus celui des composants non possédés
/// (`_remaining_cost`).
fn remaining_cost(item: i64, owned: &mut HashMap<i64, i64>, items: &Items) -> Option<i64> {
    let info = items.get(&item)?;
    let mut cost = info.base;
    for part in &info.parts {
        match owned.get_mut(part) {
            Some(count) if *count > 0 => *count -= 1,
            _ => cost += remaining_cost(*part, owned, items).unwrap_or(0),
        }
    }
    Some(cost)
}

/// Les identifiants d'une liste JSON.
fn ids_of(value: Option<&Value>) -> Vec<i64> {
    value
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default()
}

/// Les mots d'une liste JSON, joints par `glue`.
fn joined(value: Option<&Value>, glue: &str) -> String {
    let words = value.and_then(Value::as_array).into_iter().flatten();
    words
        .map(|word| text_of(Some(word)))
        .collect::<Vec<_>>()
        .join(glue)
}

/// Plan d'objets de la draft, suivi des achats (objets possédés, prochain objet, or) et ordre des
/// compétences (`build_view`).
#[allow(
    clippy::too_many_lines,
    reason = "un seul plan : blocs, suivi des achats, compétences"
)]
fn build_view(analysis: Option<&FinalAnalysis>, game: &InGame, items: &Items) -> BuildView {
    let Some(loadout) = analysis
        .and_then(|analysis| analysis.loadout.as_ref())
        .filter(|loadout| truthy(loadout))
    else {
        return BuildView::Missing(BuildMissing { available: false });
    };
    let names = loadout.get("item_names");
    let me = game.me.as_ref();
    let mine = me.and_then(|me| me.get("items")).and_then(Value::as_array);
    let mut owned: HashMap<i64, i64> = HashMap::new();
    for item in mine.into_iter().flatten() {
        if let Some(id) = item.get("id").and_then(Value::as_i64) {
            let count = item.get("count").filter(|count| truthy(count));
            *owned.entry(id).or_insert(0) += count.and_then(Value::as_i64).unwrap_or(1);
        }
    }
    let entry = |id: i64| BuildItem {
        id,
        name: items
            .get(&id)
            .map(|info| info.name.clone())
            .filter(|name| !name.is_empty())
            .or_else(|| {
                let name = names?.get(id.to_string())?.as_str()?;
                Some(name.to_owned())
            })
            .unwrap_or_else(|| id.to_string()),
        img: format!("/assets/item/{id}.png"),
        owned: owned.get(&id).is_some_and(|count| *count > 0),
    };
    let blocks: Vec<BuildBlock> = loadout
        .get("item_blocks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|block| {
            let ids = ids_of(block.get("items"));
            (!ids.is_empty()).then(|| BuildBlock {
                title: text_of(block.get("title")),
                items: ids.into_iter().map(entry).collect(),
            })
        })
        .collect();
    let mut next = None;
    if me.is_some() && mine.is_some() {
        let boots = ids_of(loadout.get("boots"));
        // une alternative prise compte pour la paire du core
        let has_boots = boots
            .iter()
            .any(|boot| owned.get(boot).is_some_and(|count| *count > 0));
        let mut targets: Vec<&BuildItem> = Vec::new();
        for block in &blocks {
            let base = block.title.split(" (").next().unwrap_or_default();
            if base == "Core" {
                targets.extend(
                    block
                        .items
                        .iter()
                        .filter(|item| !(has_boots && boots.contains(&item.id))),
                );
            } else if base == "Bottes" && !block.items.iter().any(|item| item.owned) {
                targets.extend(block.items.first()); // les suivantes sont des alternatives
            }
        }
        if let Some(target) = targets.into_iter().find(|item| !item.owned) {
            let cost = remaining_cost(target.id, &mut owned.clone(), items);
            #[allow(clippy::cast_possible_truncation)]
            let gold = me
                .and_then(|me| me.get("gold"))
                .and_then(Value::as_f64)
                .map(|gold| gold as i64);
            next = Some(NextItem {
                id: target.id,
                name: target.name.clone(),
                img: target.img.clone(),
                owned: target.owned,
                cost,
                gold,
                missing: cost.zip(gold).map(|(cost, gold)| (cost - gold).max(0)),
            });
        }
    }
    let skills = loadout
        .get("skills")
        .filter(|skills| truthy(skills))
        .map(|skills| {
            let abilities = me.and_then(|me| me.get("abilities"));
            // La charge n'a pas l'ordre d'insertion du Python : les touches vont de Q à R.
            let current = ["Q", "W", "E", "R"]
                .iter()
                .filter_map(|key| {
                    let level = abilities?.get(key).filter(|level| truthy(level))?;
                    Some(format!("{key} {}", text_of(Some(level))))
                })
                .collect::<Vec<_>>()
                .join(" ");
            BuildSkills {
                max_order: joined(skills.get("max_order"), " > "),
                levels: joined(skills.get("levels"), " "),
                playrate: round(
                    skills
                        .get("playrate")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0)
                        * 100.0,
                ),
                current,
            }
        });
    let substitutions = loadout
        .get("substitutions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|sub| BuildSub {
            category: text_of(sub.get("category")),
            old: sub.get("old").and_then(Value::as_str).map(str::to_owned),
            new: text_of(sub.get("new")),
            reason: text_of(sub.get("reason")),
        })
        .collect();
    BuildView::Plan(Box::new(BuildPlan {
        available: true,
        label: loadout
            .get("label")
            .and_then(Value::as_str)
            .map(str::to_owned),
        blocks,
        substitutions,
        tracking: mine.is_some(),
        complete: mine.is_some() && next.is_none(),
        next,
        skills,
    }))
}

/// Le bloc « Plan de jeu » : `plan_view` de la charge `plan` de l'analyse ; `None` sans plan, ou si la
/// charge est illisible (`plan_block`).
fn plan_block(report: &PlanReport) -> Option<ls_domain::view::PlanView> {
    let sheet = report
        .plan
        .as_ref()
        .filter(|raw| truthy(raw))
        .map(GamePlan::from_value);
    let sheet = match sheet {
        Some(None) => return None,
        Some(Some(sheet)) => Some(sheet),
        None => None,
    };
    let names: HashMap<i64, String> = report
        .names
        .iter()
        .map(|(id, name)| Some((id.parse().ok()?, name.clone())))
        .collect::<Option<_>>()?;
    let duel = report.duel.as_ref().and_then(duel_from_value);
    let mut view = plan_view(
        sheet.as_ref(),
        &report.indices,
        &names,
        Some(i64::from(report.champion)),
        report.opponent.map(i64::from),
        duel.as_ref(),
    );
    // Sans fiche, `plan_view` ne connaît pas le poste (lien « l'écrire »).
    view.role = Some(report.role.to_string());
    Some(view)
}

/// L'écran : état (`idle`, `live`, `ended`), horloge, win chance, analyse de la draft. `players` : la
/// forme des joueurs de l'éclaireur, `None` hors partie ou sans éclairage.
#[must_use]
pub fn en_partie_view(
    game: Option<&InGame>,
    analysis: Option<&FinalAnalysis>,
    items: Option<&Items>,
    champions: Option<&Champions>,
    players: Option<&ScoutReport>,
) -> IngameView {
    let analysis_shown = analysis.map(|analysis| analysis_view(analysis, champions, players));
    let plan = analysis
        .and_then(|analysis| analysis.plan.as_ref())
        .and_then(plan_block);
    let Some(game) = game.filter(|game| game.state != LiveState::Idle) else {
        return IngameView::Idle(Box::new(IngameIdle {
            state: "idle".to_owned(),
            train_command: TRAIN_COMMAND.to_owned(),
            analysis: analysis_shown,
            plan,
        }));
    };
    let empty = Items::new();
    IngameView::Live(Box::new(IngameLive {
        state: match game.state {
            LiveState::Ended => "ended",
            _ => "live",
        }
        .to_owned(),
        train_command: TRAIN_COMMAND.to_owned(),
        clock: clock(game.game_time),
        p: game.p.map(|p| round(p * 100.0)),
        delta: game.delta.map(|delta| round(delta * 100.0)),
        model_missing: game.p.is_none(),
        points: game.series.len(),
        curve: curve_view(game),
        build: build_view(analysis, game, items.unwrap_or(&empty)),
        analysis: analysis_shown,
        plan,
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn items() -> Items {
        let part = |name: &str, base| ItemInfo {
            name: name.to_owned(),
            base,
            parts: Vec::new(),
        };
        Items::from([
            (
                3071,
                ItemInfo {
                    name: "Fendoir noir".to_owned(),
                    base: 850,
                    parts: vec![3133, 1037],
                },
            ),
            (3133, part("Marteau", 1100)),
            (1037, part("Pioche", 875)),
        ])
    }

    #[test]
    fn un_composant_possede_baisse_le_cout_restant() {
        let items = items();
        let mut owned = HashMap::from([(1037, 1)]);
        assert_eq!(remaining_cost(3071, &mut owned, &items), Some(850 + 1100));
        assert_eq!(owned[&1037], 0);
        assert_eq!(
            remaining_cost(3071, &mut HashMap::new(), &items),
            Some(850 + 1100 + 875)
        );
        assert_eq!(remaining_cost(1, &mut HashMap::new(), &items), None);
    }

    #[test]
    fn le_temps_de_jeu_et_les_pourcentages_arrondissent_comme_python() {
        assert_eq!(clock(754.0), "12:34");
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(3605.9), "60:05");
        assert_eq!(round(0.625 * 100.0), 62);
        assert_eq!(round(0.635 * 100.0), 64);
        assert_eq!(points(3.449), "+3.4");
        assert_eq!(points(-0.04), "-0.0");
    }

    #[test]
    fn la_ligne_des_postes_corriges_nomme_deux_champions_puis_compte_le_reste() {
        let mismatch = |name: &str| json!({"champion": name, "real": "TOP", "predicted": "MID"});
        let reality = json!({
            "state": "corrected",
            "mismatches": [mismatch("Ahri"), mismatch("Vi"), mismatch("Zed")],
            "build": false,
        });
        let line = reality_line(Some(&reality)).unwrap();
        assert_eq!(
            line.text,
            "Postes corrigés en partie : Ahri (TOP, prédit MID), Vi (TOP, prédit MID) et 1 autres. \
             Face-à-face recalculé, build conservée"
        );
        assert!(reality_line(Some(&json!({}))).is_none());
        assert!(reality_line(Some(&json!({"state": "?"}))).is_none());
    }

    #[test]
    fn sous_deux_points_la_courbe_n_est_pas_tracee() {
        let game = InGame {
            state: LiveState::Live,
            game_time: 10.0,
            p: Some(0.5),
            delta: None,
            series: vec![(5.0, 0.5)],
            objectives: Vec::new(),
            me: None,
            roster: Vec::new(),
        };
        let curve = curve_view(&game);
        assert!(curve.chart.is_none() && curve.note.is_some());
        assert!((curve_at(&[(0.0, 10.0), (2.0, 30.0)], 1.0) - 20.0).abs() < 1e-9);
        assert!((curve_at(&[(1.0, 10.0), (2.0, 30.0)], 0.0) - 10.0).abs() < 1e-9);
        assert!((curve_at(&[(1.0, 10.0), (2.0, 30.0)], 9.0) - 30.0).abs() < 1e-9);
    }
}
