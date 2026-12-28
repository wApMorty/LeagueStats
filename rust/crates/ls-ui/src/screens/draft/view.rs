//! La scène de draft (`draft_stage.html` et `draft_row*.html`) : mêmes éléments, mêmes classes, mêmes
//! attributs `data-*` que les gabarits, pour que `style.css` et `motion.js` s'appliquent tels quels.
//!
//! Chaque bloc de la scène est un `<For>` à une entrée, clé `(clé, empreinte de son contenu)` : tant que
//! son contenu ne change pas, le nœud n'est pas touché et ses animations continuent ; un contenu modifié
//! recrée le nœud, qui rejoue ses animations d'entrée (`sync` de `draft.js`).

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::fmt::Debug;
use std::hash::{Hash, Hasher};
use std::time::Duration;

use leptos::html::{Div, ElementType, P};
use leptos::leptos_dom::helpers::{request_animation_frame, set_timeout};
use leptos::prelude::*;
use ls_domain::config::client::DRAFT_TICK_RING;
use ls_domain::view::{
    BanCard, BanSlot, Me, Member, RecCard, SkinCard, SkinRow, Stage, StageView, StrategyChoice,
};
use serde_json::json;
use wasm_bindgen::JsCast;
use web_sys::Element;

use super::actions::{self, countdown};
use super::{Local, grimoire, loadout, skins, swaps};
use crate::ban_logic;
use crate::slot_logic::slots;
use crate::{api, motion, transition};

/// Les runes des anneaux (`ᚠ ᚢ ᚦ …`), allié puis adverse (sens inverse).
const RUNES_ALLY: &str = "ᚠ ᚢ ᚦ ᚨ ᚱ ᚲ ᚷ ᚹ ᚺ ᚾ ᛁ ᛃ ᛇ ᛈ ᛉ ᛊ ᛏ ᛒ ᛖ ᛗ ᛚ ᛜ ᛞ ᛟ ᚠ ᚢ ᚦ ᚨ ᚱ ᚲ ᚷ ᚹ ᚺ ᚾ ᛁ ᛃ ᛇ ᛈ ᛉ ᛊ ᛏ ᛒ ᛖ ᛗ ᛚ ᛜ ᛞ ᛟ";
const RUNES_FOE: &str = "ᛟ ᛞ ᛜ ᛚ ᛗ ᛖ ᛒ ᛏ ᛊ ᛉ ᛈ ᛇ ᛃ ᛁ ᚾ ᚺ ᚹ ᚷ ᚲ ᚱ ᚨ ᚦ ᚢ ᚠ ᛟ ᛞ ᛜ ᛚ ᛗ ᛖ ᛒ ᛏ ᛊ ᛉ ᛈ ᛇ ᛃ ᛁ ᚾ ᚺ ᚹ ᚷ ᚲ ᚱ ᚨ ᚦ ᚢ ᚠ";

/// L'étoile du pentacle.
const STAR: &str = "M0,-190 L111.7,153.7 L-180.7,-58.7 L180.7,-58.7 L-111.7,153.7 Z";

thread_local! {
    /// Les nœuds arrivés pendant cette image, animés ensemble à la suivante.
    static FRESH: RefCell<Vec<Element>> = const { RefCell::new(Vec::new()) };
}

/// Empreinte d'un contenu : deux contenus égaux ont la même, un contenu modifié une autre.
fn sig<T: Debug>(item: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    format!("{item:?}").hash(&mut hasher);
    hasher.finish()
}

/// Un nombre à `digits` décimales, comme `toFixed` de JS (l'arrondi des cas limites en dépend).
fn fixed(value: f64, digits: u8) -> String {
    js_sys::Number::from(value)
        .to_fixed(digits)
        .map(String::from)
        .unwrap_or_default()
}

/// Un nombre à une décimale, virgule française (`fr` de `draft.js`).
fn fr(value: f64) -> String {
    fixed(value, 1).replace('.', ",")
}

/// Anime un nœud arrivé quand la page a déjà joué ses animations d'entrée ; les nœuds qui en
/// contiennent d'autres arrivés avec eux (un bloc neuf et ses enfants) ne sont animés qu'une fois.
fn queue(element: Element) {
    let first = FRESH.with_borrow_mut(|nodes| {
        nodes.push(element);
        nodes.len() == 1
    });
    if first {
        request_animation_frame(|| {
            let nodes = FRESH.take();
            for node in &nodes {
                let inside = nodes.iter().any(|other| {
                    other != node && AsRef::<web_sys::Node>::as_ref(other).contains(Some(node))
                });
                if !inside && node.is_connected() {
                    motion::animate_node(node);
                }
            }
        });
    }
}

/// La référence d'un nœud qui s'anime à son arrivée, une fois la page installée.
pub(super) fn fresh<E>(local: Local) -> NodeRef<E>
where
    E: ElementType + 'static,
    E::Output: JsCast + Clone + 'static,
{
    let node = NodeRef::<E>::new();
    node.on_load(move |element| {
        if local.ready.get_value() {
            queue(element.unchecked_into());
        }
    });
    node
}

/// Un champ de la scène ; sa valeur par défaut tant qu'aucune scène n'est là. Le mémo ne notifie que
/// si la valeur change.
pub(super) fn field<T>(local: Local, get: impl Fn(&Stage) -> T + Send + Sync + 'static) -> Memo<T>
where
    T: Default + PartialEq + Send + Sync + 'static,
{
    Memo::new(move |_| {
        local.stage.with(|view| {
            view.as_ref()
                .and_then(StageView::stage)
                .map(&get)
                .unwrap_or_default()
        })
    })
}

/// Le premier affichage de l'écran se fait-il avec l'introduction (délais d'entrée) ?
fn intro(local: Local) -> bool {
    local.stage.with_untracked(|view| {
        view.as_ref()
            .and_then(StageView::stage)
            .is_some_and(|stage| stage.intro)
    })
}

/// Un bloc de la scène : son contenu se recrée quand son empreinte change, pas avant.
pub(super) fn block<T, V>(
    value: Memo<T>,
    children: impl Fn(T) -> V + Clone + Send + Sync + 'static,
) -> impl IntoView
where
    T: Debug + Clone + PartialEq + Send + Sync + 'static,
    V: IntoView + 'static,
{
    view! {
        <For
            each=move || vec![value.get()]
            key=|item| sig(item)
            children=move |item| children(item)
        />
    }
}

/// Le texte d'une image de la scène (`/assets/champion/…`), passé par l'application.
fn src(path: Option<&str>) -> Option<String> {
    path.map(api::image_url)
}

/// Les anneaux et le pentacle d'un camp (macro `rings`), tels que le gabarit les écrit.
fn rings_svg(ring_id: &str, spin: i32, delay: u32, runes: &str, foe: bool) -> String {
    let flash = if foe {
        String::new()
    } else {
        format!(r#"<path data-flash d="{STAR}" class="d-pent-flash"/>"#)
    };
    let pentacle = if foe { " d-pentacle-foe" } else { "" };
    format!(
        r##"<svg class="d-rings" data-spin="{spin}" viewBox="-260 -260 520 520" aria-hidden="true">
  <circle data-trace="1600" data-delay="{delay}" r="252" class="d-ring-a"/>
  <circle data-trace="1600" data-delay="{}" r="222" class="d-ring-b"/>
  <path id="{ring_id}" d="M0,-237 A237,237 0 1,1 0,237 A237,237 0 1,1 0,-237" fill="none"/>
  <text data-fade data-delay="{}" data-ring="1489" class="d-ring-text"><textPath href="#{ring_id}">{runes}</textPath></text>
</svg>
<svg class="d-pentacle{pentacle}" viewBox="-260 -260 520 520" aria-hidden="true">
  <circle r="200" class="d-pent-glow"/>
  {flash}
  <circle data-trace="1400" data-delay="{}" r="190" class="d-pent-circle"/>
  <path data-trace="2000" data-delay="{}" d="{STAR}" class="d-pent-star"/>
</svg>"##,
        delay + 150,
        delay + 500,
        delay + 400,
        delay + 600
    )
}

/// L'écran vide : pas de champ select en cours.
fn empty(local: Local) -> impl IntoView {
    let node = fresh::<Div>(local);
    view! {
        <div class="d-empty" node_ref=node>
            <svg viewBox="-60 -60 120 120" aria-hidden="true">
                <circle data-trace="1400" r="52" />
                <path
                    data-trace="1800"
                    d="M0,-48 L28.2,38.8 L-45.6,-14.8 L45.6,-14.8 L-28.2,38.8 Z"
                />
            </svg>
            <h1 data-spell="">"Pas de champ select en cours"</h1>
            <p class="muted">
                "L'écran s'ouvre dès que le client LoL entre en champ select, Live Coach lancé."
            </p>
            <a
                href="/"
                on:click=|event| {
                    event.prevent_default();
                    transition::go("/");
                }
            >
                "‹ Retour au coaching"
            </a>
        </div>
    }
}

/// Un emplacement de ban de la bande du haut (macro `ban_slot`) ; le mien ouvre le grimoire.
fn ban_slot(local: Local, slot: &BanSlot, side: &'static str, me: bool) -> impl IntoView + use<> {
    let title = slot.name.clone().unwrap_or_else(|| {
        if me {
            "Ton ban : ouvrir le grimoire".to_owned()
        } else {
            "Ban caché".to_owned()
        }
    });
    let class = format!(
        "d-ban d-ban-{side} d-ban-{}{}",
        slot.state,
        if me { " d-ban-me" } else { "" }
    );
    let img = src(slot.img.as_deref()).map(|src| view! { <img src=src alt="" /> });
    let strike = (slot.state == "done").then(|| view! { <span class="d-ban-strike"></span> });
    let rune = matches!(slot.state.as_str(), "hidden" | "open").then(|| {
        view! {
            <span class="d-ban-rune rune" data-glow="2200" aria-hidden="true">
                "ᛜ"
            </span>
        }
    });
    view! {
        <div
            class=class
            data-ban-me=me.then_some("")
            title=title
            on:click=move |_| {
                let open = local
                    .state
                    .get_untracked()
                    .is_some_and(|state| {
                        me && state.kind.as_deref() == Some("ban") && state.my_ban_id == 0
                    });
                if open {
                    grimoire::open(local);
                }
            }
        >
            {img}
            {strike}
            {rune}
        </div>
    }
}

/// Le haut de l'écran : titre, bans des deux camps, chrono (`d-head`).
fn head(local: Local) -> impl IntoView {
    let node = fresh::<Div>(local);
    let title = field(local, |stage| (stage.title.clone(), stage.phase.clone()));
    let strips = field(local, |stage| (stage.strips.clone(), stage.phase == "ban"));
    let left = block(title, move |(title, _)| {
        let node = fresh::<Div>(local);
        view! {
            <div class="d-head-left" node_ref=node>
                <div class="d-crumb">
                    <a
                        href="/"
                        on:click=|event| {
                            event.prevent_default();
                            transition::go("/");
                        }
                    >
                        <span aria-hidden="true">"‹"</span>
                        "Coaching"
                    </a>
                    <span class="d-diamond" aria-hidden="true"></span>
                    <span>"Champ select · Classée solo/duo"</span>
                </div>
                <div class="d-title" data-spell="">
                    {title}
                </div>
            </div>
        }
    });
    let bans = block(strips, move |(strips, banning)| {
        let node = fresh::<Div>(local);
        node.on_load(move |element| {
            if local.reveal.get_value() {
                reveal_bans(&element);
            }
        });
        let (ally_label, foe_label) = if banning {
            ("Bans alliés · ton ban", "Bans adverses · cachés")
        } else {
            ("Bans alliés", "Bans adverses")
        };
        let allies = strips
            .allies
            .iter()
            .map(|slot| ban_slot(local, slot, "ally", false))
            .collect_view();
        let foes = strips
            .foes
            .iter()
            .map(|slot| ban_slot(local, slot, "foe", false))
            .collect_view();
        let mine = ban_slot(local, &strips.me, "ally", true);
        view! {
            <div class="d-head-bans" node_ref=node>
                <div class="d-bans-group">
                    <div class="d-bans-label d-ally-ink">{ally_label}</div>
                    <div class="d-bans">{mine} {allies}</div>
                </div>
                <div class="d-bans-group">
                    <div class="d-bans-label d-foe-ink">{foe_label}</div>
                    <div class="d-bans">{foes}</div>
                </div>
            </div>
        }
    });
    view! {
        <div class="d-head" node_ref=node>
            {left}
            {bans}
            {tick(local)}
        </div>
    }
}

/// Les bans adverses se révèlent en cascade de 120 ms, chacun avec sa gerbe (`revealBans`).
fn reveal_bans(root: &Element) {
    if motion::reduced() {
        return;
    }
    let Ok(slots) = root.query_selector_all(".d-ban-foe.d-ban-done") else {
        return;
    };
    for index in 0..slots.length() {
        let Some(slot) = slots
            .item(index)
            .and_then(|node| node.dyn_into::<Element>().ok())
        else {
            continue;
        };
        let delay = index * 120;
        let frames = json!([
            {"opacity": 0, "transform": "scale(.2) rotate(-60deg)"},
            {"opacity": 1, "transform": "scale(1.15)", "offset": 0.7},
            {"opacity": 1, "transform": "none"},
        ]);
        let options = json!({
            "duration": 520,
            "delay": delay,
            "easing": motion::ease("ressort"),
            "fill": "backwards",
        });
        motion::animate(&slot, &frames.to_string(), &options.to_string());
        set_timeout(
            move || {
                let (x, y) = motion::center(&slot);
                let options = json!({
                    "n": 22,
                    "speed": 5,
                    "ringR": 46,
                    "ringW": 3,
                    "colors": [motion::color("rose"), motion::color("violet")],
                });
                motion::burst(x, y, &options.to_string());
            },
            Duration::from_millis(u64::from(delay) + 260),
        );
    }
}

/// Le chrono : secondes restantes dans l'anneau (`tick`).
fn tick(local: Local) -> impl IntoView {
    let count = Memo::new(move |_| {
        local
            .state
            .get()
            .and_then(|state| countdown(&state, local.received.get(), local.now.get()))
    });
    view! {
        <div class="d-tick">
            <svg viewBox="-32 -32 64 64" aria-hidden="true">
                <circle r="28" class="d-tick-bg" />
                <circle
                    r="28"
                    class="d-tick-fg"
                    id="d-tick-ring"
                    style:stroke-dashoffset=move || {
                        fixed(
                            count.get().map_or(DRAFT_TICK_RING, |(_, offset)| DRAFT_TICK_RING * offset),
                            2,
                        )
                    }
                />
            </svg>
            <div class="d-tick-n" id="d-tick-n">
                {move || count.get().map_or_else(|| "–".to_owned(), |(seconds, _)| format!("{seconds}"))}
            </div>
        </div>
    }
}

/// Un coéquipier ou un adversaire (macro `member`). `slot` est sa place autour du grand cercle.
fn member(local: Local, m: &Member, slot: Signal<Option<usize>>) -> impl IntoView + use<> {
    let node = fresh::<Div>(local);
    // Les adversaires arrivent après les bans : 700 ms puis 150 ms d'écart entre chacun.
    let delay = if m.team == "enemy" && local.reveal.get_value() && !motion::reduced() {
        let rank = local.reveal_index.get_value();
        local.reveal_index.set_value(rank + 1);
        700 + 150 * rank
    } else {
        m.delay
    };
    let class = format!(
        "d-member d-member-{}{}",
        m.team,
        if m.acting { " d-acting" } else { "" }
    );
    let style = format!("--l: {}px; --t: {}px", m.left, m.top);
    let champion = if m.champion_id == 0 {
        String::new()
    } else {
        m.champion_id.to_string()
    };
    let portrait = if m.pending {
        view! {
            <div class="d-portrait d-pending" data-glow="2600">
                <span class="rune" aria-hidden="true">
                    "ᛃ"
                </span>
            </div>
        }
        .into_any()
    } else {
        let img = src(m.img.as_deref()).map(|src| view! { <img src=src alt="" /> });
        view! {
            <div class=if m.hovering { "d-portrait d-hover" } else { "d-portrait" }>{img}</div>
        }
        .into_any()
    };
    let ring = m.hovering.then(|| {
        view! {
            <svg class="d-dashring" data-spin="10" viewBox="0 0 112 112" aria-hidden="true">
                <circle cx="56" cy="56" r="54" />
            </svg>
        }
    });
    let order = m.order.map(|order| {
        view! {
            <span class="d-order" title=format!("Pick n° {order}")>
                {order}
            </span>
        }
    });
    let swaps = (!m.swap.is_empty()).then(|| swaps::buttons(local, m.cell_id, &m.swap));
    view! {
        <div
            class=class
            data-pop=""
            data-delay=delay.to_string()
            style=style
            data-champion=champion
            data-slot=slot
            node_ref=node
        >
            {portrait}
            {ring}
            {order}
            <div class="d-caption">
                <div class="d-name">{m.name.clone()}</div>
                <div class="d-sub">{format!("{} · {}", m.role, m.status)}</div>
                {swaps}
            </div>
        </div>
    }
}

/// Mon emplacement (`d-me`) : l'aperçu du pick survolé remplace mon nom et mon portrait.
fn me(local: Local, me: &Me, with_intro: bool, places: Memo<Places>) -> impl IntoView + use<> {
    let node = fresh::<Div>(local);
    let own_name = me.name.clone();
    let own_img = me.img.clone();
    let opacity = me.opacity;
    let locked = me.locked;
    let name = move || {
        local
            .preview
            .get()
            .map_or_else(|| own_name.clone(), |preview| preview.name)
    };
    let image = move || {
        local
            .preview
            .get()
            .and_then(|preview| preview.image)
            .or_else(|| own_img.clone())
            .map(|path| api::image_url(&path))
    };
    let ring = (!locked).then(|| {
        view! {
            <svg class="d-dashring d-dashring-me" data-spin="8" viewBox="0 0 128 128" aria-hidden="true">
                <circle cx="64" cy="64" r="62" />
            </svg>
        }
    });
    let seal = locked.then(|| {
        view! {
            <svg class="d-lock" data-seal="" viewBox="-20 -20 40 40" aria-hidden="true">
                <circle r="18" />
                <path d="M0,-11 L6.47,8.9 L-10.46,-3.4 L10.46,-3.4 L-6.47,8.9 Z" />
            </svg>
        }
    });
    let order = me.order.map(|order| {
        view! {
            <span class="d-order" title=format!("Pick n° {order}")>
                {order}
            </span>
        }
    });
    view! {
        <div
            class=if me.acting { "d-me d-acting" } else { "d-me" }
            title=me.name.clone()
            data-slot=move || places.with(|(mine, _)| *mine)
            node_ref=node
            on:click=move |_| {
                if local.state.get_untracked().is_some_and(|state| state.locked_id == 0) {
                    grimoire::open(local);
                }
            }
        >
            <div class="d-shock" data-shock=""></div>
            <div class="d-shock d-shock-b" data-shock=""></div>
            <div
                class="d-portrait d-portrait-me"
                data-pop=with_intro.then_some("")
                data-delay=with_intro.then_some("1000")
            >
                <img
                    data-me=""
                    src=image
                    alt=""
                    style:opacity=move || {
                        if local.preview.get().is_some() { "0.6".to_owned() } else { opacity.to_string() }
                    }
                />
            </div>
            {ring}
            {seal}
            {order}
            <div class="d-me-caption">
                <div class="d-kicker">{format!("Toi · {}", me.role)}</div>
                <div class="d-name d-name-me">{name}</div>
                <div class="d-sub">{me.state.clone()}</div>
            </div>
        </div>
    }
}

/// Les places d'un camp : la mienne (camp allié seulement), puis celles des membres.
type Places = (Option<usize>, Vec<usize>);

/// Un camp : ses anneaux et ses membres ; le camp allié porte aussi mon emplacement.
fn seal(local: Local, foe: bool) -> impl IntoView {
    let node = fresh::<Div>(local);
    let members = field(local, move |stage| {
        let side = if foe {
            &stage.seals.foes
        } else {
            &stage.seals.allies
        };
        side.clone()
    });
    let mine = field(local, |stage| stage.seals.me.clone());
    // Un mémo à part : un échange de postes déplace un joueur sans recréer les autres.
    let places = field(local, move |stage| {
        let (me, side) = if foe {
            (None, &stage.seals.foes)
        } else {
            (stage.seals.me.as_ref(), &stage.seals.allies)
        };
        // « Moi » d'abord : ma place reste la mienne quand un autre annonce mon poste.
        let roles: Vec<&str> = me
            .map(|me| me.role.as_str())
            .into_iter()
            .chain(side.iter().map(|member| member.role.as_str()))
            .collect();
        let mut places = slots(&roles).into_iter();
        let mine = me.and_then(|_| places.next());
        (mine, places.collect::<Vec<_>>())
    });
    let rings = fresh::<Div>(local);
    let svg = if foe {
        rings_svg("dRing2", -160, 100, RUNES_FOE, true)
    } else {
        rings_svg("dRing1", 160, 0, RUNES_ALLY, false)
    };
    let (class, only_foe) = if foe {
        ("d-seal d-seal-foe", true)
    } else {
        ("d-seal d-seal-ally", false)
    };
    view! {
        <div class=class node_ref=node>
            <div class="d-seal-fx" inner_html=svg node_ref=rings></div>
            <For
                each=move || {
                    members
                        .get()
                        .into_iter()
                        .enumerate()
                        .map(|(index, item)| (index, sig(&item), item))
                        .collect::<Vec<_>>()
                }
                key=|(index, hash, _)| (*index, *hash)
                children=move |(index, _, item)| {
                    let slot = Signal::derive(move || places.with(|(_, side)| side.get(index).copied()));
                    member(local, &item, slot)
                }
            />
            {(!only_foe)
                .then(|| {
                    block(
                        mine,
                        move |me_view| {
                            // Une nouvelle version de mon emplacement efface l'aperçu du survol.
                            local.preview.set(None);
                            me_view.map(|value| me(local, &value, intro(local), places))
                        },
                    )
                })}
        </div>
    }
}

/// L'indication de pick (`d-pick-advice`).
fn pick_advice(local: Local) -> impl IntoView {
    let advice = field(local, |stage| {
        stage.pick_advice.as_ref().map(|advice| advice.text.clone())
    });
    block(advice, move |text| {
        text.map(|text| {
            let node = fresh::<P>(local);
            view! {
                <p class="d-pick-advice" role="status" node_ref=node>
                    {text}
                </p>
            }
        })
    })
}

/// La jauge de victoire prédite, tenue par la sélection (`renderBalance`, `paintBalance`).
fn balance(local: Local) -> impl IntoView {
    let node = fresh::<Div>(local);
    let delay = if intro(local) { "1200" } else { "0" };
    let caption = Memo::new(move |_| {
        let Some(state) = local.state.get() else {
            return String::new();
        };
        let sel = local.sel.get();
        let key = sel.map(|sel| sel.to_string()).unwrap_or_default();
        let name = state.names.get(&key).filter(|name| !name.is_empty());
        if state.locked_id != 0 {
            "fin de draft estimée".to_owned()
        } else if let (Some(name), true) = (name, state.win.contains_key(&key)) {
            format!("si {name} est verrouillé")
        } else {
            "position actuelle".to_owned()
        }
    });
    view! {
        <div
            class="d-balance"
            data-fade=""
            data-delay=delay
            style=("--p", move || local.fill.get().map(|p| fixed(p, 4)))
            node_ref=node
        >
            <div class="d-bal-foe d-foe-ink">
                "Eux · "
                <span id="d-bal-foe">
                    {move || {
                        local
                            .shown
                            .get()
                            .map_or_else(|| "–".to_owned(), |p| format!("{} %", fr(100.0 - p * 100.0)))
                    }}
                </span>
            </div>
            <div class="d-gauge">
                <div class="d-gauge-track">
                    <div
                        class="d-gauge-fill"
                        id="d-bal-fill"
                        style:transform=move || {
                            local.fill.get().map(|p| format!("scaleY({})", fixed(p, 4)))
                        }
                    ></div>
                </div>
                <div
                    class="d-gauge-cursor"
                    id="d-bal-cursor"
                    style:bottom=move || {
                        local.fill.get().map(|p| format!("{}%", fixed(p * 100.0, 2)))
                    }
                >
                    <span class="d-cursor-line"></span>
                    <span class="d-cursor-dot d-cursor-l"></span>
                    <span class="d-cursor-dot d-cursor-r"></span>
                </div>
            </div>
            <div class="d-bal-pct" id="d-bal-pct">
                {move || {
                    local
                        .shown
                        .get()
                        .map_or_else(|| "–".to_owned(), |p| format!("{} %", fr(p * 100.0)))
                }}
            </div>
            <div class="d-bal-label d-ally-ink">"Nous · victoire prédite"</div>
            <div class="d-bal-note" id="d-bal-note">
                {caption}
            </div>
        </div>
    }
}

/// Le coin d'une carte (quatre repères, une ligne).
fn card_frame() -> impl IntoView {
    view! {
        <span class="d-card-line" aria-hidden="true"></span>
        <span class="d-card-corner d-c1" aria-hidden="true"></span>
        <span class="d-card-corner d-c2" aria-hidden="true"></span>
        <span class="d-card-corner d-c3" aria-hidden="true"></span>
        <span class="d-card-corner d-c4" aria-hidden="true"></span>
    }
}

/// Les deux boutons « Tous les champions » et leur loupe.
fn open_grid(local: Local) -> impl IntoView {
    view! {
        <button type="button" class="d-ghost" data-open-grid="" on:click=move |_| grimoire::open(local)>
            <svg viewBox="0 0 16 16" aria-hidden="true">
                <circle cx="7" cy="7" r="5" />
                <path d="M11 11l3.5 3.5" />
            </svg>
            "Tous les champions"
        </button>
    }
}

/// Une carte de ban conseillé : viser, pas bannir.
fn ban_card(local: Local, c: &BanCard, with_intro: bool) -> impl IntoView + use<> {
    let id = c.champion_id.unwrap_or(0);
    let name = c.name.clone();
    let img = src(c.img.as_deref()).map(|src| view! { <img src=src alt="" /> });
    let state = move || {
        let Some(state) = local.state.get() else {
            return "Viser";
        };
        if id != 0 && id == state.my_ban_id {
            "Banni"
        } else if id != 0 && local.ban_sel.get() == Some(id) {
            "Visé"
        } else {
            "Viser"
        }
    };
    let suggested = move || {
        local.state.with(|state| {
            state
                .as_ref()
                .and_then(|state| ban_logic::suggestion(state.into(), local.ban_sel.get()))
        }) == Some(id)
            && id != 0
    };
    view! {
        <div
            class="d-card"
            class:is-sel=move || id != 0 && local.ban_sel.get() == Some(id)
            class:is-sugg=suggested
            data-rise=""
            data-tilt=""
            data-delay=(if with_intro { c.delay } else { 0 }).to_string()
            data-champ=if id == 0 { String::new() } else { id.to_string() }
            style=format!("--hc: {}", c.hue)
            role="button"
            tabindex="0"
            on:click=move |_| {
                if id != 0 {
                    actions::aim_ban(local, id, name.clone());
                }
            }
        >
            {card_frame()}
            <div class="d-card-top">
                <div class="d-card-portrait">{img}</div>
                <div class="d-card-id">
                    <div class="d-card-name">{c.name.clone()}</div>
                    <div class="d-card-sub">"Menace pour ton pool"</div>
                </div>
                <div class="d-card-score">
                    <div class="d-card-big">{c.gain.clone()}</div>
                    <div class="d-card-delta up">"pts si banni"</div>
                </div>
            </div>
            <div class="d-card-text">{c.line.clone()}</div>
            <div class="d-card-state" data-state="">
                {state}
            </div>
        </div>
    }
}

/// Une carte de pick recommandé : la survoler la sélectionne.
fn pick_card(local: Local, c: &RecCard, with_intro: bool) -> impl IntoView + use<> {
    let id = c.champion_id.unwrap_or(0);
    let name = c.name.clone();
    let path = c.img.clone();
    let img = src(c.img.as_deref()).map(|src| view! { <img src=src alt="" /> });
    let selected = move || id != 0 && local.sel.get() == Some(id);
    let state = move || {
        if !selected() {
            "Survoler"
        } else if local.state.get().is_some_and(|state| state.locked_id != 0) {
            "Scellé"
        } else {
            "Survolé"
        }
    };
    let delta = c.delta.clone().map(|delta| {
        view! { <div class=if c.up { "d-card-delta up" } else { "d-card-delta" }>{delta}</div> }
    });
    view! {
        <div
            class="d-card"
            class:is-sel=selected
            data-rise=""
            data-tilt=""
            data-delay=(if with_intro { c.delay } else { 0 }).to_string()
            data-champ=if id == 0 { String::new() } else { id.to_string() }
            style=format!("--hc: {}", c.hue)
            role="button"
            tabindex="0"
            on:click=move |_| {
                if id != 0 {
                    actions::hover_pick(local, id, name.clone(), path.clone());
                }
            }
        >
            {card_frame()}
            <div class="d-card-top">
                <div class="d-card-portrait">{img}</div>
                <div class="d-card-id">
                    <div class="d-card-name">{c.name.clone()}</div>
                    <div class="d-card-sub">{c.games.clone()}</div>
                </div>
                <div class="d-card-score">
                    <div class="d-card-big">{c.win.clone()}</div>
                    {delta}
                </div>
            </div>
            <div class="d-card-text">{c.line.clone()}</div>
            <div class="d-card-state" data-state="">
                {state}
            </div>
        </div>
    }
}

/// Le bouton « Bannir X » : libellé et cible posés d'après la sélection.
fn ban_button(local: Local) -> impl IntoView {
    let name = move || {
        local
            .state
            .with(|state| {
                let key = local.ban_sel.get().map(|id| id.to_string())?;
                state
                    .as_ref()
                    .and_then(|state| state.names.get(&key).cloned())
                    .filter(|name| !name.is_empty())
            })
            .or_else(|| local.ban_name.get())
    };
    view! {
        <button
            type="button"
            class="d-act d-act-ban"
            data-act="ban"
            disabled=move || local.ban_sel.get().is_none() || name().is_none()
            on:click=move |_| {
                leptos::task::spawn_local(async move {
                    actions::confirm_ban(local).await;
                });
            }
        >
            {move || name().map_or_else(|| "Bannir".to_owned(), |name| format!("Bannir {name}"))}
        </button>
    }
}

/// Le bouton « Verrouiller X » : libellé posé d'après la sélection, actif à mon tour seulement.
fn lock_button(local: Local) -> impl IntoView {
    let name = move || {
        local
            .state
            .with(|state| {
                let key = local.sel.get().map(|id| id.to_string())?;
                state
                    .as_ref()
                    .and_then(|state| state.names.get(&key).cloned())
                    .filter(|name| !name.is_empty())
            })
            .or_else(|| local.pick_name.get())
    };
    let my_turn = move || local.state.get().is_some_and(|state| state.my_turn);
    view! {
        <button
            type="button"
            class="d-act d-act-lock"
            data-act="lock"
            disabled=move || !my_turn() || local.sel.get().is_none_or(|sel| sel == 0) || name().is_none()
            title=move || if my_turn() { "" } else { "Ce n'est pas encore ton tour" }
            on:click=move |_| {
                leptos::task::spawn_local(async move {
                    actions::confirm_lock(local).await;
                });
            }
        >
            {move || name().map_or_else(|| "Verrouiller".to_owned(), |name| format!("Verrouiller {name}"))}
        </button>
    }
}

/// Les boutons de stratégie : choisir celle qui classe les recommandations.
fn strategies(local: Local, choices: &[StrategyChoice]) -> impl IntoView + use<> {
    (!choices.is_empty()).then(|| {
        let buttons = choices
            .iter()
            .map(|choice| {
                let name = choice.name.clone();
                view! {
                    <button
                        type="button"
                        data-strategy=choice.name.clone()
                        aria-pressed=choice.active.to_string()
                        on:click=move |_| {
                            let name = name.clone();
                            leptos::task::spawn_local(async move {
                                if let Err(refusal) = api::set_strategy(&name).await {
                                    actions::toast(local, refusal.message);
                                }
                            });
                        }
                    >
                        {choice.name.clone()}
                    </button>
                }
            })
            .collect_view();
        view! {
            <div class="seg d-strategies" role="group" aria-label="Stratégie">
                {buttons}
            </div>
        }
    })
}

/// Phase de bans : les bans conseillés pour la pool et le bouton « Bannir X ».
fn ban_row(local: Local) -> impl IntoView {
    let titles = field(local, |stage| {
        (
            stage.phase.clone(),
            stage.pool_name.clone(),
            stage.state.my_ban_id,
            stage.strips.me.name.clone(),
        )
    });
    let cards = field(local, |stage| stage.ban_cards.clone());
    let head = block(titles, move |(_, pool, my_ban_id, banned)| {
        let node = fresh::<Div>(local);
        let sub = format!(
            "{}gain de victoire estimé si le champion est banni",
            pool.map(|pool| format!("Pool {pool} · "))
                .unwrap_or_default()
        );
        let action = if my_ban_id == 0 {
            ban_button(local).into_any()
        } else {
            view! {
                <span class="d-done" data-banned="">
                    {format!("{} banni", banned.unwrap_or_default())}
                </span>
            }
            .into_any()
        };
        view! {
            <div class="d-row-head" node_ref=node>
                <div class="d-row-titles">
                    <span class="d-row-title">"Bans conseillés · menaces pour ton pool"</span>
                    <span class="d-row-sub">{sub}</span>
                </div>
                <div class="d-row-actions">{open_grid(local)} {action}</div>
            </div>
        }
    });
    let cards = block(cards, move |cards| {
        let node = fresh::<Div>(local);
        let with_intro = intro(local);
        let list = cards
            .iter()
            .map(|card| ban_card(local, card, with_intro))
            .collect_view();
        let empty_row = cards.is_empty().then(|| {
            view! {
                <div class="d-empty-row">
                    "Aucune menace identifiée pour ton pool : ouvre le grimoire pour choisir à la main."
                </div>
            }
        });
        view! {
            <div class="d-cards d-cards-ban" node_ref=node>
                {list}
                {empty_row}
            </div>
        }
    });
    view! {
        {head}
        {cards}
    }
}

/// Phase de picks : les recommandations du classement et « Verrouiller X ».
fn pick_row(local: Local) -> impl IntoView {
    let titles = field(local, |stage| {
        (
            stage.phase.clone(),
            stage.rec_title.clone(),
            stage.rec_sub.clone(),
            stage.strategies.clone(),
        )
    });
    let cards = field(local, |stage| (stage.recs.clone(), stage.rec_empty.clone()));
    let head = block(titles, move |(_, title, sub, choices)| {
        let node = fresh::<Div>(local);
        view! {
            <div class="d-row-head" node_ref=node>
                <div class="d-row-titles">
                    <span class="d-row-title">{title}</span>
                    <span class="d-row-sub">{sub}</span>
                </div>
                <div class="d-row-actions">
                    {strategies(local, &choices)} {open_grid(local)} {lock_button(local)}
                </div>
            </div>
        }
    });
    let cards = block(cards, move |(recs, none)| {
        let node = fresh::<Div>(local);
        let with_intro = intro(local);
        let list = recs
            .iter()
            .map(|card| pick_card(local, card, with_intro))
            .collect_view();
        let empty = recs
            .is_empty()
            .then(|| view! { <div class="d-empty-row">{none}</div> });
        view! {
            <div class="d-cards d-cards-pick" node_ref=node>
                {list}
                {empty}
            </div>
        }
    });
    view! {
        {head}
        {cards}
    }
}

/// Le sous-titre de la rangée de skins.
fn skin_sub(skin: &SkinRow) -> String {
    if skin.available && !skin.cards.is_empty() {
        let plural = if skin.owned > 1 { "s" } else { "" };
        format!(
            "{} skin{plural} possédé{plural} sur {} · la sélection part directement dans le client",
            skin.owned,
            skin.cards.len()
        )
    } else if skin.available {
        "Aucun skin listé pour ce champion".to_owned()
    } else {
        "Skins indisponibles : le client LoL ne répond pas".to_owned()
    }
}

/// Champion verrouillé : la rangée devient celle des skins.
fn locked_row(local: Local) -> impl IntoView {
    let titles = field(local, |stage| {
        (
            stage.phase.clone(),
            stage.seals.me.as_ref().map(|me| me.name.clone()),
            stage.skin.clone(),
        )
    });
    let cards = field(local, |stage| stage.skin.cards.clone());
    let chosen = skins::chosen(local);
    let head = block(titles, move |(_, _, skin)| {
        let node = fresh::<Div>(local);
        let sub = skin_sub(&skin);
        view! {
            <div class="d-row-head" node_ref=node>
                <div class="d-row-titles">
                    <span class="d-row-title" id="d-skin-title">
                        {move || skins::title(&skin, chosen.get())}
                    </span>
                    <span class="d-row-sub">{sub}</span>
                </div>
            </div>
        }
    });
    let list = block(cards, move |cards: Vec<SkinCard>| {
        (!cards.is_empty()).then(|| {
            let node = NodeRef::<Div>::new();
            node.on_load(move |element| {
                if local.ready.get_value() {
                    queue(element.clone().unchecked_into());
                }
                skins::reveal(&element);
            });
            let items = cards
                .iter()
                .map(|card| skins::card(local, card, chosen))
                .collect_view();
            view! {
                <div class="d-skins" node_ref=node>
                    {items}
                </div>
            }
        })
    });
    view! {
        {head}
        {list}
    }
}

/// La rangée basse : bans, picks ou skins selon la phase, puis la ligne de conseil.
fn row(local: Local) -> impl IntoView {
    let node = fresh::<Div>(local);
    let kind = field(local, |stage| match stage.phase.as_str() {
        "ban" => 1_u8,
        "pick_turn" | "pick_wait" => 2,
        _ => 3,
    });
    let advice = field(local, |stage| stage.advice.clone());
    let advice = block(advice, move |advice| {
        let node = fresh::<Div>(local);
        view! {
            <div class="d-advice" node_ref=node>
                <span>{format!("« {advice} »")}</span>
            </div>
        }
    });
    view! {
        <div class="d-row" node_ref=node>
            {move || match kind.get() {
                1 => ban_row(local).into_any(),
                2 => pick_row(local).into_any(),
                _ => locked_row(local).into_any(),
            }} {advice}
        </div>
    }
}

/// La scène entière d'une draft en cours.
fn full(local: Local) -> impl IntoView {
    let splash = field(local, |stage| stage.skin.splash.clone());
    let splash = block(splash, move |scene| {
        let node = fresh::<Div>(local);
        // Mon clic récent prime sur la scène ; le mémo ne notifie que si l'illustration change.
        let shown = Memo::new(move |_| skins::splash(local, scene.clone()));
        view! {
            <div class=move || if shown.get().is_some() { "d-splash on" } else { "d-splash" } node_ref=node>
                {move || {
                    shown
                        .get()
                        .and_then(|path| src(Some(&path)))
                        .map(|src| view! { <img data-splash="" src=src alt="" /> })
                }}
            </div>
        }
    });
    let role = field(local, |stage| stage.role.clone());
    let loadout = block(role, move |role| loadout::column(local, &role));
    view! {
        {splash}
        {head(local)}
        {pick_advice(local)}
        {seal(local, false)}
        {swaps::banner(local)}
        {balance(local)}
        {seal(local, true)}
        {row(local)}
        {loadout}
    }
}

/// Le contenu synchronisé de l'écran : la scène, l'écran vide, ou rien avant la première scène.
#[component]
pub(super) fn Content(local: Local) -> impl IntoView {
    let mode = Memo::new(move |_| {
        local.stage.with(|view| match view {
            None => 0_u8,
            Some(StageView::Full(stage)) if !stage.empty => 2,
            Some(_) => 1,
        })
    });
    move || match mode.get() {
        1 => empty(local).into_any(),
        2 => full(local).into_any(),
        _ => ().into_any(),
    }
}

/// Les bandeaux de refus (`toast`).
#[component]
pub(super) fn Toasts(local: Local) -> impl IntoView {
    view! {
        <For
            each=move || local.toasts.get()
            key=|(id, _)| *id
            children=move |(_, message)| {
                let node = NodeRef::<Div>::new();
                node.on_load(|element| {
                    if !motion::reduced() {
                        let frames = json!([
                            {"opacity": 0, "transform": "translate(-50%, 12px)"},
                            {"opacity": 1, "transform": "translate(-50%, 0)"},
                        ]);
                        let options = json!({"duration": 260, "easing": motion::ease("entree")});
                        motion::animate(&element, &frames.to_string(), &options.to_string());
                    }
                });
                view! {
                    <div class="d-toast" role="status" node_ref=node>
                        {message}
                    </div>
                }
            }
        />
    }
}
