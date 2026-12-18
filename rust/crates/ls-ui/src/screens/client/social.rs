//! Écran Social (`social.html`), en lecture seule : amis par état, profil de chat, conversations.

use leptos::prelude::*;
use ls_domain::view::{Conversation, Friend, Screen, SocialMe, SocialView};

use super::{head, kicker, message, screen};
use crate::api;

const NO_ONE_IN_GAME: &str = "Aucun ami en partie.";
const NO_ONE_ONLINE: &str = "Aucun autre ami connecté.";
const NO_CONVERSATION: &str = "Aucune conversation ouverte.";
const NO_MESSAGE: &str = "Aucun message";
const READ_ONLY: &str =
    "Lecture seule : ni message, ni invitation, ni gestion d'amis depuis le client.";

/// L'icône de profil et la pastille de présence.
fn icon(src: Option<String>, kind: &str, status: &str) -> impl IntoView + use<> {
    view! {
        <span class="friend-icon">
            {src.map(|src| view! { <img src=api::image_url(&src) alt="" /> })}
            <i class=format!("presence presence-{kind}") title=status.to_owned()></i>
        </span>
    }
}

/// « nom#tag » : le mot-clic en retrait.
fn name_tag(name: String, tag: &str) -> impl IntoView + use<> {
    view! {
        <b>{name} {(!tag.is_empty()).then(|| view! { <i class="muted-2">{format!("#{tag}")}</i> })}</b>
    }
}

/// Un ami.
fn friend(f: Friend) -> impl IntoView {
    let line = if f.activity.is_empty() {
        f.status.clone()
    } else {
        format!("{} · {}", f.status, f.activity)
    };
    view! {
        <div class="friend" role="listitem">
            {icon(f.icon, &f.kind, &f.status)}
            <span class="friend-text">{name_tag(f.name, &f.tag)} <span class="muted">{line}</span></span>
            {f.rank.map(|rank| view! { <span class="badge badge-off">{rank}</span> })}
        </div>
    }
}

/// Une liste d'amis, ou `empty` quand elle l'est.
fn friends(list: Vec<Friend>, empty: Option<&'static str>) -> impl IntoView {
    if list.is_empty() {
        return empty.map(|text| view! { <p class="muted">{text}</p> }.into_any());
    }
    Some(list.into_iter().map(friend).collect_view().into_any())
}

/// Le profil de chat du joueur.
fn me(me: SocialMe) -> impl IntoView {
    let line = match me.rank {
        Some(rank) => format!("{} · {rank}", me.status),
        None => me.status.clone(),
    };
    let message =
        (!me.message.is_empty()).then(|| view! { <p class="goal-quote">{me.message}</p> });
    view! {
        <section class="panel me" data-rise="1" data-delay="150">
            <div class="friend">
                {icon(me.icon, &me.kind, &me.status)}
                <span class="friend-text">{name_tag(me.name, &me.tag)} <span class="muted">{line}</span></span>
            </div>
            {message}
        </section>
    }
}

/// Les conversations ouvertes.
fn conversations(list: Vec<Conversation>, unread: i64) -> impl IntoView {
    let rows = if list.is_empty() {
        view! { <p class="muted">{NO_CONVERSATION}</p> }.into_any()
    } else {
        list.into_iter()
            .map(|c| {
                let latest = if c.last.is_empty() {
                    NO_MESSAGE.to_owned()
                } else {
                    c.last
                };
                view! {
                    <div class="kv conv">
                        <span>
                            <b>{c.name}</b>
                            {c.muted.then(|| view! { " " <i class="muted-2">"(muet)"</i> })}
                            <br />
                            <span class="muted">{latest}</span>
                        </span>
                        {(c.unread != 0)
                            .then(|| view! { <span class="badge badge-warn">{c.unread}</span> })}
                    </div>
                }
            })
            .collect_view()
            .into_any()
    };
    view! {
        <section class="panel" data-rise="1" data-delay="250">
            <div class="panel-head">
                <h2>"Conversations"</h2>
                <span class="muted">
                    {format!("{unread} non lu{}", if unread > 1 { "s" } else { "" })}
                </span>
            </div>
            {rows}
            <p class="fine">{READ_ONLY}</p>
        </section>
    }
}

fn body(read: Screen<SocialView>) -> AnyView {
    match read {
        Screen::State { state } => view! {
            {head(kicker(None), "Social".to_owned(), ())}
            {message(state)}
        }
        .into_any(),
        Screen::Ready(v) => {
            let (playing, online, offline) = (v.in_game.len(), v.online.len(), v.offline.len());
            view! {
                {head(kicker(Some(v.summary)), "Social".to_owned(), ())}
                <div class="cols">
                    <div class="main">
                        <section class="panel" data-fade="1" data-delay="100">
                            <div class="panel-head">
                                <h2>"Amis en partie"</h2>
                                <span class="muted">{playing}</span>
                            </div>
                            <div role="list">{friends(v.in_game, Some(NO_ONE_IN_GAME))}</div>
                        </section>
                        <section class="panel" data-rise="1" data-delay="200">
                            <div class="panel-head">
                                <h2>"Amis connectés"</h2>
                                <span class="muted">{online}</span>
                            </div>
                            <div role="list">{friends(v.online, Some(NO_ONE_ONLINE))}</div>
                        </section>
                        <section class="panel" data-rise="1" data-delay="300">
                            <details>
                                <summary class="panel-head">
                                    <h2>"Hors ligne"</h2>
                                    <span class="muted">{offline}</span>
                                </summary>
                                <div role="list">{friends(v.offline, None)}</div>
                            </details>
                        </section>
                    </div>
                    <aside class="side">{me(v.me)} {conversations(v.conversations, v.unread)}</aside>
                </div>
            }
            .into_any()
        }
    }
}

/// L'écran Social.
#[component]
pub(crate) fn Social() -> impl IntoView {
    screen(
        "Social",
        "page page-client page-social",
        || (),
        |()| api::social(),
        body,
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn la_scene_de_demo_donne_a_l_ecran_ce_qu_il_lit() {
        let scene: Value = serde_json::from_str(include_str!("../../../demo/social.json")).unwrap();
        let Screen::Ready(view): Screen<SocialView> =
            serde_json::from_value(scene["commands"]["social"].clone()).unwrap()
        else {
            panic!("social attendu");
        };
        assert!(!view.in_game.is_empty() && !view.conversations.is_empty());
        assert_eq!(view.unread, 2);
    }
}
