//! Page d'une partie (`partie.html`, `partials/lp_gain.html`) et revue du post-game : le même gabarit,
//! `/parties/:id` pour une partie consultée, `/postgame` pour la dernière partie capturée.
//!
//! Mêmes éléments, mêmes classes et mêmes attributs `data-*` que le gabarit Python. La courbe de win chance
//! est un `SVG` construit par la commande, posé tel quel.

use crate::theme_logic::themed;
use leptos::html::{Div, Main};
use leptos::prelude::*;
use leptos_router::hooks::use_params_map;
use ls_domain::view::{
    DeathRow, GameAxis, GameDeaths, GameFinding, GamePage, GameRanking, LpGain, RankPlayer,
    RankTeam, StackEvent, TopEvent,
};

use super::review::{RankFeed, reloads_lp};
use super::{ErrorPage, replay};
use crate::{api, transition};

/// Le texte de la revue sans partie.
const NO_GAME: &str =
    "Aucune partie capturée pour l'instant : la revue apparaît ici après chaque partie classée.";
/// Le dessin du sceau (victoire ou défaite) : disque, anneau, étoile.
const SEAL_STAR: &str = "M0,-38 L22.3,30.7 L-36.1,-11.7 L36.1,-11.7 L-22.3,30.7 Z";
/// La couronne du MVP et de l'ACE.
const CROWN: &str = "M2 14 L1 3 L7 8 L12 1 L17 8 L23 3 L22 14 Z";

/// Retard d'entrée d'un joueur du classement : base et pas, en ms.
const RANK_BASE_MS: usize = 600;
const RANK_STEP_MS: usize = 70;
/// Retard d'entrée des cartes des plus coûteux et des plus rentables : base et pas, en ms.
const TOP_BASE_MS: usize = 900;
const TOP_STEP_MS: usize = 100;
/// Retard d'entrée des écarts à la norme : base et pas, en ms.
const GAP_BASE_MS: usize = 1800;
const GAP_STEP_MS: usize = 60;

/// L'encart LP de la revue : son contenu, et le nœud que `rank_captured` rejoue à la relecture.
#[derive(Clone, Copy)]
struct Lp {
    gain: RwSignal<Option<LpGain>>,
    slot: NodeRef<Div>,
}

/// Le contenu de l'encart LP (`lp_gain.html`) ; rien sans variation connue.
fn lp_gain(lp: LpGain) -> Option<impl IntoView> {
    lp.delta.as_ref()?;
    let amount = if lp.tone == "flat" {
        view! { "0" }.into_any()
    } else {
        let sign = if lp.tone == "gain" { "+" } else { "−" };
        view! {
            {sign}
            <span data-count=lp.value.to_string() data-delay="700">
                {lp.value}
            </span>
        }
        .into_any()
    };
    let note = lp.note.map(|note| format!(" · {note}")).unwrap_or_default();
    Some(view! {
        <div class=format!("lp-gain {}", lp.tone) data-rise="1" data-delay="600">
            <b>{amount}" LP"</b>
            <span>{lp.rank}{note}</span>
        </div>
    })
}

/// L'encart LP de la revue : posé même vide, relu seul à l'événement `rank_captured`.
#[component]
fn LpSlot(game_id: i64, lp: Lp) -> impl IntoView {
    view! {
        <div id="lp-slot" data-game=game_id.to_string() node_ref=lp.slot>
            {move || lp.gain.get().and_then(lp_gain)}
        </div>
    }
}

/// Les pastilles des axes jugés sur la partie.
fn axes(axes: Vec<GameAxis>) -> Option<impl IntoView> {
    (!axes.is_empty()).then(|| {
        let pills = axes
            .into_iter()
            .map(|axis| {
                let class = if axis.held {
                    "axis-pill held"
                } else {
                    "axis-pill miss"
                };
                view! {
                    <span class=class>
                        <i></i>
                        {axis.text}
                    </span>
                }
            })
            .collect_view();
        view! {
            <div class="axis-pills" data-rise="1" data-delay="500">
                {pills}
            </div>
        }
    })
}

/// L'en-tête : le sceau, le titre, le contexte, les axes, les LP et le retour à la liste.
fn hero(g: &GamePage, lp: Lp) -> impl IntoView + use<> {
    let tone = if g.win { "win" } else { "loss" };
    let role = g
        .role
        .as_ref()
        .map(|role| format!(" · {role}"))
        .unwrap_or_default();
    let against = g
        .opponent
        .as_ref()
        .map(|opponent| format!(" contre {opponent}"))
        .unwrap_or_default();
    let context = format!(
        "{}{role}{against} · {} · {}",
        g.champion, g.duration, g.queue
    );
    view! {
        <header class="page-head game-hero" data-rise="1">
            <div class="game-lead">
                <div class="game-seal" aria-hidden="true">
                    <div class="shock" data-shock="1"></div>
                    <div class="shock b" data-shock="1"></div>
                    <svg class=format!("seal {tone}") data-seal="1" viewBox="-52 -52 104 104">
                        <circle class="seal-disc" r="50" />
                        <circle class="seal-ring" r="44" />
                        <path class="seal-star" d=SEAL_STAR />
                    </svg>
                </div>
                <div class="page-titles">
                    <div class="kicker" data-rise="1" data-delay="200">
                        {g.kicker.clone()}
                    </div>
                    <h1
                        class=format!("game-title {tone}")
                        data-rise="1"
                        data-spell="1"
                        data-delay="300"
                    >
                        {g.title.clone()}
                    </h1>
                    <div class="game-context" data-rise="1" data-delay="400">
                        {context}
                    </div>
                </div>
            </div>
            <div class="game-side">
                {axes(g.axes.clone())} <LpSlot game_id=g.game_id lp=lp />
                <a href="/parties" on:click=transition::on_click("/parties".to_owned())>
                    "‹ Toutes les parties"
                </a>
            </div>
        </header>
    }
}

/// Le panneau de la courbe de win chance, ou la raison pour laquelle elle manque.
fn curve(g: &GamePage) -> impl IntoView + use<> {
    let predicted = g
        .predicted
        .as_ref()
        .map(|text| view! { <span class="muted">{format!("Prédite en draft : {text}")}</span> });
    let body = match &g.curve {
        // Le SVG est posé tel quel ; `display: contents` : l'enveloppe n'a pas de boîte.
        Some(svg) => {
            view! { <div style="display: contents" inner_html=themed(svg)></div> }.into_any()
        }
        None => view! { <p class="empty">{g.curve_note.clone()}</p> }.into_any(),
    };
    view! {
        <section class="panel panel-chart game-curve" data-fade="1" data-delay="100">
            <div class="game-curve-head">
                <h2>"Chance de victoire"</h2>
                {predicted}
            </div>
            {body}
        </section>
    }
}

/// Une ligne du classement : rang, portrait, nom, poste et KDA, barre d'impact.
fn rank_row(player: RankPlayer, index: usize) -> impl IntoView {
    let class = format!(
        "rank-row {}{}",
        player.tone,
        if player.me { " is-me" } else { "" }
    );
    let portrait = match player.portrait {
        Some(src) => view! {
            <img
                class="rank-champ"
                src=api::image_url(&src)
                alt=player.champion.clone()
                width="40"
                height="40"
            />
        }
        .into_any(),
        None => view! { <span class="rank-champ"></span> }.into_any(),
    };
    let me = player.me.then(|| view! { <em>"toi"</em> });
    let badge = player.badge.map(|badge| {
        let (class, label) = (
            format!("rank-badge {}", badge.to_lowercase()),
            format!("{badge} de la partie"),
        );
        view! {
            <span class=class aria-label=label>
                <svg viewBox="0 0 24 16" width="16" height="11" aria-hidden="true">
                    <path d=CROWN />
                </svg>
                {badge}
            </span>
        }
    });
    let role = player
        .role
        .map(|role| format!("{role} · "))
        .unwrap_or_default();
    view! {
        <div
            class=class
            data-rise="1"
            data-delay=(RANK_BASE_MS + index * RANK_STEP_MS).to_string()
        >
            <span class="rank-n tab muted-2">{player.rank}</span>
            {portrait}
            <span class="rank-who">
                <span class="rank-name">
                    <b>{player.champion}{me}</b>
                    {badge}
                </span>
                <i>{format!("{role}{}", player.kda)}</i>
            </span>
            <span class="diverge">
                <i
                    class="diverge-bar"
                    style=format!("left: {}%; width: {}%", player.left, player.width)
                ></i>
            </span>
            <b class="rank-pts tab">{player.impact_text}</b>
        </div>
    }
}

/// Une équipe du classement.
fn rank_team(team: RankTeam) -> impl IntoView {
    let tone = if team.win { "win" } else { "loss" };
    let name = if team.mine {
        "Ton équipe"
    } else {
        "Équipe adverse"
    };
    let outcome = if team.win { "Victoire" } else { "Défaite" };
    let players = team
        .players
        .into_iter()
        .enumerate()
        .map(|(index, player)| rank_row(player, index))
        .collect_view();
    view! {
        <div class=format!("rank-team {tone}")>
            <div class="queue-name">{format!("{name} · {outcome}")}</div>
            {players}
        </div>
    }
}

/// Le classement de la partie par impact sur la win chance.
fn ranking(ranking: GameRanking) -> impl IntoView {
    let teams = ranking.teams.into_iter().map(rank_team).collect_view();
    view! {
        <section class="panel ranking" data-fade="1" data-delay="400">
            <div class="ranking-head">
                <h2>"Classement de la partie"</h2>
                <span class="muted-2">"impact sur la win chance, pts"</span>
            </div>
            <div class="ranking-teams">{teams}</div>
        </section>
    }
}

/// Une carte des plus coûteux ou des plus rentables.
fn top_card(
    title: &'static str,
    tone: &'static str,
    rows: Vec<TopEvent>,
    index: usize,
) -> impl IntoView {
    let rows = if rows.is_empty() {
        view! { <p class="muted">"Aucun événement."</p> }.into_any()
    } else {
        rows.into_iter()
            .map(|event| {
                let who = (!event.who.is_empty()).then(|| view! { <i>{event.who.clone()}</i> });
                view! {
                    <div class="top-row">
                        <span class="tab muted">{event.time}</span>
                        <span>
                            <b>{event.label}</b>
                            {who}
                        </span>
                        <span class="top-delta tab" style=format!("color: {}", event.color)>
                            {event.delta_text}
                        </span>
                    </div>
                }
            })
            .collect_view()
            .into_any()
    };
    view! {
        <section
            class=format!("top-card top-{tone}")
            data-rise="1"
            data-tilt="1"
            data-delay=(TOP_BASE_MS + index * TOP_STEP_MS).to_string()
        >
            <div class="queue-name">{title}</div>
            {rows}
        </section>
    }
}

/// Une mort avant la minute de lane : heure, tueur, échange, ΔP.
fn death_row(death: DeathRow) -> impl IntoView {
    let solo = death.solo.then(|| view! { <em>"solo"</em> });
    let traded = match death.traded {
        Some(traded) => {
            view! { <span class="death-traded">{format!("Échangée : {traded}")}</span> }.into_any()
        }
        None => view! { <span class="death-untraded">"Sans contrepartie"</span> }.into_any(),
    };
    view! {
        <div class="top-row death-row">
            <span class="tab muted">{death.time}</span>
            <span>
                <b>{death.killer}{solo}</b>
            </span>
            {traded}
            <span class="top-delta tab">{death.delta_text}</span>
        </div>
    }
}

/// Les morts du joueur avant 14 min.
fn deaths(deaths: GameDeaths) -> impl IntoView {
    let rows = if deaths.rows.is_empty() {
        view! { <p class="muted">"Aucune mort avant 14 min."</p> }.into_any()
    } else {
        deaths
            .rows
            .into_iter()
            .map(death_row)
            .collect_view()
            .into_any()
    };
    let rates = deaths
        .rates
        .map(|rates| view! { <p class="fine">{rates}</p> });
    view! {
        <section class="panel deaths" data-fade="1" data-delay="1100">
            <div class="ranking-head">
                <h2>"Tes morts avant 14 min"</h2>
                <span class="muted-2">{format!("{} sans contrepartie", deaths.untraded)}</span>
            </div>
            {rows}
            {rates}
        </section>
    }
}

/// Une ligne de l'impact par événement.
fn stack_row(event: StackEvent) -> impl IntoView {
    let me = event.mine.then(|| view! { <em>"toi"</em> });
    let origin = if event.delta >= 0.0 { "left" } else { "right" };
    let bar = format!(
        "left: {}%; width: {}%; background: {color}; transform-origin: {origin} center",
        event.left,
        event.width,
        color = event.color,
    );
    view! {
        <div class="impact-row" data-stack="1" data-delay=event.delay.to_string()>
            <span class="tab muted-2">{event.time}</span>
            <span class="impact-label">{event.label}{me}</span>
            <span class="diverge">
                <i class="diverge-bar" data-bar="x" data-delay=event.delay.to_string() style=bar></i>
            </span>
            <b class="tab" style=format!("color: {}", event.color)>
                {event.delta_text}
            </b>
        </div>
    }
}

/// La colonne latérale : l'impact par événement (ou sa note), puis les écarts à la norme.
fn side(g: &GamePage) -> impl IntoView + use<> {
    let impact = if g.impact.available {
        let rows = g.impact.stack.iter().cloned().map(stack_row).collect_view();
        let residual = g
            .impact
            .residual
            .as_ref()
            .filter(|text| !text.is_empty())
            .map(|text| view! { <span class="muted-2">{format!("Résidu non attribué {text}")}</span> });
        let attributed = format!("{} pt", g.impact.attributed.clone().unwrap_or_default());
        view! {
            <section class="impact">
                <div class="impact-head" data-rise="1" data-delay="300">
                    <h2>"Impact par événement"</h2>
                    <span class="muted-2">"ΔP équipe, pts"</span>
                </div>
                {rows}
                <div class="impact-foot" data-rise="1" data-delay="1600">
                    <span>"Ton impact attribué " <b>{attributed}</b></span>
                    {residual}
                </div>
            </section>
        }
        .into_any()
    } else {
        g.impact_note
            .clone()
            .map(|note| view! { <p class="fine">{note}</p> })
            .into_any()
    };
    view! { {impact} {gaps(g.findings.clone())} }
}

/// Les écarts à la norme et à l'objectif.
fn gaps(findings: Vec<GameFinding>) -> Option<impl IntoView> {
    (!findings.is_empty()).then(|| {
        let rows = findings
            .into_iter()
            .enumerate()
            .map(|(index, finding)| {
                let tone = if finding.good { "tab ok" } else { "tab ko" };
                view! {
                    <div
                        class="gap-row"
                        data-rise="1"
                        data-delay=(GAP_BASE_MS + index * GAP_STEP_MS).to_string()
                    >
                        <span>{finding.label}</span>
                        <b class=tone>{finding.value}</b>
                        <span class="muted-2 r">{finding.reference}</span>
                    </div>
                }
            })
            .collect_view();
        view! {
            <section class="gaps">
                <h2 data-rise="1" data-delay="1700">
                    "Écarts à la norme et à l'objectif"
                </h2>
                {rows}
            </section>
        }
    })
}

/// La partie : son en-tête puis ses deux colonnes.
fn body(g: GamePage, lp: Lp) -> impl IntoView {
    let header = hero(&g, lp);
    let curve = curve(&g);
    let side = side(&g);
    let costly = g.impact.available.then(|| {
        view! {
            <div class="tops">
                {top_card("Les plus coûteux", "cost", g.impact.costly.clone(), 0)}
                {top_card("Les plus rentables", "gain", g.impact.profitable.clone(), 1)}
            </div>
        }
    });
    view! {
        {header}
        <div class="cols">
            <div class="main">
                {curve} {g.ranking.map(ranking)} {costly} {g.deaths.map(deaths)}
            </div>
            <aside class="side">{side}</aside>
        </div>
    }
}

/// La revue sans partie capturée.
fn nothing() -> impl IntoView {
    view! {
        <header class="page-head" data-rise="1">
            <div class="page-titles">
                <div class="kicker">"Revue de partie"</div>
                <h1 data-spell="1">"Post-game"</h1>
            </div>
        </header>
        <p class="empty">{NO_GAME}</p>
    }
}

/// Relit l'encart LP quand la photo de rang de la partie `shown` arrive après l'ouverture de la revue : la
/// page ne bouge pas et sa mise en scène ne se rejoue pas, seul l'encart entre de nouveau.
fn reload_lp_on_rank(lp: Lp, shown: StoredValue<Option<i64>>) {
    let Some(RankFeed(rank)) = use_context::<RankFeed>() else {
        return;
    };
    Effect::new(move |seen: Option<()>| {
        let event = rank.get();
        // Un événement d'avant l'ouverture de l'écran n'est pas le sien.
        let (Some(()), Some(event)) = (seen, event) else {
            return;
        };
        if !reloads_lp(shown.get_value(), event) {
            return;
        }
        leptos::task::spawn_local(async move {
            let Ok(read) = api::game_lp(event).await else {
                return;
            };
            // Réponse tardive : l'écran montre-t-il encore cette partie ?
            if lp.gain.is_disposed() || shown.try_get_value() != Some(Some(event)) {
                return;
            }
            lp.gain.set(read);
            replay(lp.slot);
        });
    });
}

/// Ce que l'écran a lu : rien encore, ou la partie (`None` : elle n'existe pas).
type Feed = RwSignal<Option<Option<GamePage>>>;

/// L'écran : lit la partie à chaque adresse (la revue de la dernière avec `review`), ignore une réponse
/// arrivée après une autre adresse.
#[component]
fn Detail(review: bool) -> impl IntoView {
    let params = use_params_map();
    let feed: Feed = RwSignal::new(None);
    let failure = RwSignal::new(None::<String>);
    let page = NodeRef::<Main>::new();
    let asked = StoredValue::new(0_u32);
    let lp = Lp {
        gain: RwSignal::new(None),
        slot: NodeRef::new(),
    };
    // La partie affichée : seule sa photo de rang relit l'encart LP.
    let shown = StoredValue::new(None::<i64>);
    reload_lp_on_rank(lp, shown);
    let id = move || params.with(|params| params.get("id").unwrap_or_default());
    Effect::new(move |_| {
        transition::track_revisits();
        let wanted = id();
        let ticket = asked.get_value() + 1;
        asked.set_value(ticket);
        leptos::task::spawn_local(async move {
            let reply = match (review, wanted.parse::<i64>()) {
                (true, _) => api::postgame().await,
                (false, Ok(game_id)) => api::game_page(game_id).await,
                // Une adresse qui n'est pas un nombre n'est aucune partie capturée.
                (false, Err(_)) => Ok(None),
            };
            if feed.is_disposed() || asked.try_get_value() != Some(ticket) {
                return;
            }
            match reply {
                Ok(read) => {
                    if failure.with_untracked(Option::is_some) {
                        failure.set(None);
                    }
                    shown.set_value(read.as_ref().map(|game| game.game_id));
                    lp.gain.set(read.as_ref().and_then(|game| game.lp.clone()));
                    feed.set(Some(read));
                    // Le contenu arrive après la première image : il joue ses animations d'entrée.
                    replay(page);
                }
                Err(refusal) => {
                    shown.set_value(None);
                    failure.set(Some(refusal.message));
                }
            }
        });
    });

    move || match (failure.get(), feed.get()) {
        (Some(detail), _) => {
            let title = if review { "Post-game" } else { "Partie" };
            view! { <ErrorPage title=title detail=detail /> }.into_any()
        }
        (None, Some(None)) if !review => {
            let detail = format!("La partie {} n'est pas dans les parties capturées.", id());
            view! { <ErrorPage title="Partie introuvable" detail=detail /> }.into_any()
        }
        (None, loaded) => view! {
            <main class="page page-coaching page-game" node_ref=page>
                {loaded
                    .map(|loaded| match loaded {
                        Some(game) => body(game, lp).into_any(),
                        None => nothing().into_any(),
                    })}
            </main>
        }
        .into_any(),
    }
}

/// `/parties/:id` : une partie capturée.
#[component]
pub(crate) fn Game() -> impl IntoView {
    view! { <Detail review=false /> }
}

/// `/postgame` : la revue de la dernière partie capturée.
#[component]
pub(crate) fn Postgame() -> impl IntoView {
    view! { <Detail review=true /> }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn les_scenes_de_demo_donnent_a_l_ecran_ce_qu_il_lit() {
        let partie: Value =
            serde_json::from_str(include_str!("../../../demo/partie.json")).unwrap();
        let game: GamePage =
            serde_json::from_value(partie["commands"]["game_page"].clone()).unwrap();
        assert!(!game.review && game.curve.is_some() && game.impact.available);
        assert!(game.ranking.is_some() && game.deaths.is_some() && !game.findings.is_empty());
        assert!(game.lp.is_some_and(|lp| lp.delta.is_some()));
        let revue: Value =
            serde_json::from_str(include_str!("../../../demo/postgame.json")).unwrap();
        let review: GamePage =
            serde_json::from_value(revue["commands"]["postgame"].clone()).unwrap();
        assert!(review.review && review.kicker.starts_with("Revue de partie"));
    }
}
