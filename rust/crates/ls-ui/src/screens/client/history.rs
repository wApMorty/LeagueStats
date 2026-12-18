//! Écrans Historique (`historique.html`) et détail d'une partie (`historique_partie.html`) : les parties du
//! compte lues dans le client, et les deux équipes d'une partie.

use leptos::prelude::*;
use leptos_router::hooks::use_params_map;
use ls_domain::view::{
    HistoryBan, HistoryGame as GameView, HistoryPlayer, HistoryRow, HistoryTeam, HistoryView,
    Screen,
};

use super::{head, kicker, message, screen};
use crate::{api, transition};

/// Retard d'entrée d'une ligne par rang, et son plafond, en ms (comme le gabarit).
const ROW_STEP_MS: usize = 30;
const ROW_DELAY_MAX_MS: usize = 600;
const EMPTY: &str = "Le client LoL ne liste aucune partie pour l'instant.";
const NOTE: &str = "Le client LoL sert ses 20 dernières parties au plus. Une partie « capturée » a aussi été enregistrée par le Live Coach : sa page d'analyse (win chance, impact) est liée depuis son détail.";

/// Un portrait de champion ; vide si Data Dragon ne le connaît pas.
fn portrait(class: String, src: Option<String>, alt: &'static str) -> impl IntoView {
    view! {
        <span class=class>
            {src.map(|src| view! { <img src=api::image_url(&src) alt=alt /> })}
        </span>
    }
}

/// Une ligne de la liste.
fn row(row: HistoryRow, index: usize) -> impl IntoView {
    let side = if row.win { "win" } else { "loss" };
    let delay = (index * ROW_STEP_MS).min(ROW_DELAY_MAX_MS);
    let outcome = if row.win { "Victoire" } else { "Défaite" };
    let badge = if row.captured {
        view! { <span class="badge">"Capturée"</span> }.into_any()
    } else {
        "—".into_any()
    };
    let href = row.href;
    view! {
        <a
            class="game-row game-link"
            href=href.clone()
            on:click=transition::on_click(href)
            role="row"
            data-row="1"
            data-delay=delay.to_string()
        >
            <span class="game-who" role="cell">
                {portrait(format!("portrait {side}"), row.portrait, "")}
                <span>
                    <b>{row.champion}</b>
                    <i>{format!("{} · {}", row.date, row.ago)}</i>
                </span>
            </span>
            <span class=format!("game-result {side}") role="cell">
                {outcome}
            </span>
            <span class="tab" role="cell">
                {row.kda}
            </span>
            <span class="tab" role="cell">
                {row.cs}
            </span>
            <span class="tab" role="cell">
                {row.duration}
            </span>
            <span role="cell">{row.queue}</span>
            <span class="r" role="cell">
                {badge}
            </span>
        </a>
    }
}

/// La table des parties et sa note.
fn table(rows: Vec<HistoryRow>) -> impl IntoView {
    let rows = rows
        .into_iter()
        .enumerate()
        .map(|(index, r)| row(r, index))
        .collect_view();
    view! {
        <div class="games history" role="table" aria-label="Historique des parties">
            <div class="game-row game-head" role="row">
                <span role="columnheader">"Partie"</span>
                <span role="columnheader">"Résultat"</span>
                <span role="columnheader">"KDA"</span>
                <span role="columnheader">"Sbires"</span>
                <span role="columnheader">"Durée"</span>
                <span role="columnheader">"File"</span>
                <span class="r" role="columnheader">
                    "Analyse"
                </span>
            </div>
            {rows}
        </div>
        <p class="fine" data-rise="1" data-delay="400">
            {NOTE}
        </p>
    }
}

fn history_body(read: Screen<HistoryView>) -> AnyView {
    match read {
        Screen::State { state } => view! {
            {head(kicker(None), "Historique".to_owned(), ())}
            {message(state)}
        }
        .into_any(),
        Screen::Ready(v) => {
            let content = if v.empty {
                view! { <p class="empty">{EMPTY}</p> }.into_any()
            } else {
                table(v.rows).into_any()
            };
            view! {
                {head(kicker(Some(v.summary)), "Historique".to_owned(), ())}
                {content}
            }
            .into_any()
        }
    }
}

/// L'écran Historique.
#[component]
pub(crate) fn History() -> impl IntoView {
    screen(
        "Historique",
        "page page-client page-historique",
        || (),
        |()| api::history(),
        history_body,
    )
}

/// Un joueur de la partie.
fn player(p: HistoryPlayer, side: &'static str) -> impl IntoView {
    let tag = if p.tag.is_empty() {
        String::new()
    } else {
        format!("#{}", p.tag)
    };
    let items = p
        .build
        .into_iter()
        .map(
            |item| view! { <img src=api::image_url(&format!("/assets/item/{item}.png")) alt="" /> },
        )
        .collect_view();
    view! {
        <div class=if p.mine { "player mine" } else { "player" } role="row">
            <span class="game-who" role="cell">
                {portrait(format!("portrait {side}"), p.portrait, "")}
                <span>
                    <b>{p.champion}</b>
                    <i>{format!("{}{tag} · niv. {}", p.name, p.level)}</i>
                </span>
            </span>
            <span class="tab" role="cell">
                {p.kda}
            </span>
            <span class="tab" role="cell">
                {p.cs} " " <i class="muted-2">{format!("({}/min)", p.cs_min)}</i>
            </span>
            <span class="tab" role="cell">
                {format!("{} or", p.gold)}
            </span>
            <span class="dmg" role="cell">
                <i style=format!("width: {}%", p.damage_percent)></i>
                <b class="tab">{p.damage}</b>
            </span>
            <span class="items" role="cell">
                {items}
            </span>
        </div>
    }
}

/// Les bannissements d'une équipe.
fn bans(bans: Vec<HistoryBan>) -> impl IntoView {
    let bans = bans
        .into_iter()
        .map(|ban| {
            view! {
                <span class="portrait loss" title=ban.name.clone()>
                    {ban
                        .portrait
                        .map(|src| {
                            view! { <img src=api::image_url(&src) alt=ban.name.clone() /> }
                        })}
                </span>
            }
        })
        .collect_view();
    view! {
        <div class="team-bans">
            <span class="muted">"Bannissements"</span>
            {bans}
        </div>
    }
}

/// Une équipe : ses objectifs, ses joueurs, ses bannissements.
fn team(team: HistoryTeam, index: usize) -> impl IntoView {
    let side = if team.win { "win" } else { "loss" };
    let objectives = team
        .objectives
        .iter()
        .map(|(count, label)| format!("{count} {label}"))
        .collect::<Vec<_>>()
        .join(" · ");
    let title = format!(
        "{} · {}",
        team.name,
        if team.win { "victoire" } else { "défaite" }
    );
    let players = team
        .players
        .into_iter()
        .map(|p| player(p, side))
        .collect_view();
    let bans = (!team.bans.is_empty()).then(|| bans(team.bans));
    view! {
        <section
            class=format!("panel team {side}")
            data-rise="1"
            data-delay=(100 + index * 150).to_string()
        >
            <div class="panel-head">
                <h2>{title}</h2>
                <span class="muted">{objectives}</span>
            </div>
            <div class="players" role="table" aria-label=team.name>
                {players}
            </div>
            {bans}
        </section>
    }
}

/// L'en-tête de la page d'une partie : le lien vers l'historique, le résultat, le bouton d'analyse.
fn game_head(game: Option<&GameView>) -> impl IntoView + use<> {
    let link = view! {
        <a href="/historique" on:click=transition::on_click("/historique".to_owned())>
            "Historique"
        </a>
    };
    let detail = game
        .filter(|game| !game.queue.is_empty())
        .map(|game| format!(" · {} · {} · {}", game.queue, game.duration, game.date));
    let title = game
        .and_then(|game| game.result.clone())
        .unwrap_or_else(|| "Partie".to_owned());
    let analysis = game.filter(|game| game.captured).map(|game| {
        let href = format!("/parties/{}", game.game_id);
        view! {
            <a class="btn-ghost" href=href.clone() on:click=transition::on_click(href)>
                "Voir l'analyse du Live Coach"
            </a>
        }
    });
    head(view! { {link} {detail} }, title, analysis)
}

fn game_body(read: Screen<GameView>) -> AnyView {
    match read {
        Screen::State { state } => view! {
            {game_head(None)}
            {message(state)}
        }
        .into_any(),
        Screen::Ready(game) => {
            let header = game_head(Some(&game));
            let teams = game
                .teams
                .into_iter()
                .enumerate()
                .map(|(index, t)| team(t, index))
                .collect_view();
            view! {
                {header}
                <div class="teams">{teams}</div>
            }
            .into_any()
        }
    }
}

/// Le détail d'une partie de l'historique ; une adresse qui n'est pas un nombre n'est aucune partie lue.
#[component]
pub(crate) fn HistoryGame() -> impl IntoView {
    let params = use_params_map();
    screen(
        "Partie",
        "page page-client page-historique",
        move || params.with(|params| params.get("id").unwrap_or_default()),
        |wanted: String| async move {
            match wanted.parse::<i64>() {
                Ok(game_id) => api::history_game(game_id).await,
                Err(_) => Ok(Screen::unavailable()),
            }
        },
        game_body,
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn les_scenes_de_demo_donnent_a_l_ecran_ce_qu_il_lit() {
        let scene: Value =
            serde_json::from_str(include_str!("../../../demo/historique.json")).unwrap();
        let Screen::Ready(list): Screen<HistoryView> =
            serde_json::from_value(scene["commands"]["history"].clone()).unwrap()
        else {
            panic!("historique attendu");
        };
        assert!(!list.empty && list.captured > 0);
        let scene: Value =
            serde_json::from_str(include_str!("../../../demo/historique-partie.json")).unwrap();
        let Screen::Ready(game): Screen<GameView> =
            serde_json::from_value(scene["commands"]["history_game"].clone()).unwrap()
        else {
            panic!("partie attendue");
        };
        assert!(game.captured && game.teams.len() == 2);
        assert!(game.teams.iter().all(|team| team.players.len() == 5));
    }
}
