//! Écran de draft (`draft.html`, `draft.js`, `champions.js`) : la scène que l'application construit
//! (`StageView`), dessinée avec les mêmes éléments, classes et attributs `data-*` que les gabarits
//! Python, pour que `style.css` et `motion.js` s'appliquent sans retouche.
//!
//! Synchronisation : chaque bloc de la scène a sa clé et son empreinte (`data-key`, `data-sig`). Un
//! bloc dont l'empreinte n'a pas bougé n'est pas touché, un bloc modifié est recréé et rejoue ses
//! animations d'entrée, comme `sync()` de `draft.js`. Les listes passent par `<For>` à clé
//! `(clé, empreinte)`, le reste par des mémos qui ne notifient que sur un changement.
//!
//! Local à l'écran : chrono entre deux instantanés, jauge, échelle (1 920 × 950), sélection retenue
//! quelques secondes après un clic, bandeaux de refus. La colonne loadout (`loadout`, `runes`, `plan`),
//! les skins et les échanges sont chacun dans leur module.
#![allow(
    clippy::large_types_passed_by_value,
    reason = "`Local` réunit des poignées de signaux `Copy` (168 octets en WASM) : Leptos les passe par valeur"
)]

mod actions;
mod grimoire;
mod loadout;
mod plan;
mod runes;
mod skins;
mod swaps;
mod view;

use std::time::Duration;

use leptos::html::{Div, Main};
use leptos::leptos_dom::helpers::{
    request_animation_frame, set_interval_with_handle, window_event_listener,
};
use leptos::prelude::*;
use ls_domain::config::client::{DRAFT_STAGE_SIZE, DRAFT_TICK_MS};
use ls_domain::view::{GrimoireView, StageState, StageView};
use web_sys::Element;

use super::{ErrorPage, ScrapeFeed, replay};
use crate::api;

/// Bandeau pendant une mise à jour des données lancée avant la draft.
const UPDATING: &str = "Données en cours de mise à jour : recommandations sur une base incomplète";

/// La dernière scène de draft reçue : la racine écoute l'événement `draft` une seule fois pour la vie de
/// la page, l'écran lit ce signal.
#[derive(Clone, Copy)]
pub(crate) struct DraftFeed(pub(crate) RwSignal<Option<StageView>>);

/// La dernière alerte du Live Coach, fermée à la main ou à la draft suivante : la racine l'écoute.
#[derive(Clone, Copy)]
pub(crate) struct AlertFeed(pub(crate) RwSignal<Option<String>>);

/// L'application vient d'ouvrir l'écran de draft elle-même (partie trouvée) : l'écran le lit à son
/// ouverture et l'efface.
#[derive(Clone, Copy)]
pub(crate) struct AutoOpened(pub(crate) StoredValue<bool>);

/// L'accusé d'affichage, envoyé une fois par draft. Il ne mesure quelque chose que si l'écran était déjà
/// ouvert quand la draft a commencé, ou si l'application l'a ouvert : une draft que je viens voir plus
/// tard n'est pas comptée (critère 7 de SPEC-67).
#[derive(Debug, Clone, Copy)]
struct Ack {
    counted: bool,
    drawn: bool,
}

impl Ack {
    fn new(auto_opened: bool) -> Self {
        Self {
            counted: auto_opened,
            drawn: false,
        }
    }

    /// La scène change (`running` : une draft est en cours) ; vrai s'il faut envoyer l'accusé.
    fn next(&mut self, running: bool) -> bool {
        if !running {
            // L'écran est ouvert hors draft : la prochaine compte.
            *self = Self::new(true);
            return false;
        }
        !std::mem::replace(&mut self.drawn, true) && self.counted
    }
}

/// Aperçu du pick survolé : il remplace le nom et le portrait de mon emplacement jusqu'à la prochaine
/// scène (`hoverPick`).
#[derive(Clone, PartialEq)]
struct Preview {
    name: String,
    image: Option<String>,
}

/// L'état local de l'écran, copiable : des signaux et des valeurs retenues.
#[derive(Clone, Copy)]
struct Local {
    /// La scène dessinée.
    stage: RwSignal<Option<StageView>>,
    /// Son état, qui ne notifie que s'il change.
    state: Memo<Option<StageState>>,
    /// Le pick sélectionné.
    sel: RwSignal<Option<u32>>,
    /// Le ban visé.
    ban_sel: RwSignal<Option<u32>>,
    /// Nom du ban visé.
    ban_name: RwSignal<Option<String>>,
    /// Nom du pick survolé.
    pick_name: RwSignal<Option<String>>,
    /// Jusqu'à cet instant (ms), mon survol prime sur ce que le client annonçait.
    hover_until: StoredValue<f64>,
    /// Instant de la dernière scène reçue, ms.
    received: RwSignal<f64>,
    /// Horloge du chrono, ms.
    now: RwSignal<f64>,
    /// Probabilité écrite sur la jauge.
    shown: RwSignal<Option<f64>>,
    /// Dernière probabilité tracée sur la jauge.
    fill: RwSignal<Option<f64>>,
    /// Génération de la glissade de la jauge en cours.
    pulse: StoredValue<u32>,
    /// Transformation de l'échelle de l'écran.
    transform: RwSignal<String>,
    /// Bandeaux de refus.
    toasts: RwSignal<Vec<(u32, String)>>,
    /// Numéro du dernier bandeau.
    toast_seq: StoredValue<u32>,
    /// Le grimoire ouvert.
    grid: RwSignal<Option<GrimoireView>>,
    /// Aperçu du pick survolé.
    preview: RwSignal<Option<Preview>>,
    /// Les adversaires arrivent après les bans : leur entrée prend le décalage de la révélation.
    reveal: StoredValue<bool>,
    /// Rang du prochain adversaire à entrer pendant la révélation.
    reveal_index: StoredValue<u32>,
    /// La page a joué ses animations d'entrée : un bloc qui arrive ensuite s'anime seul.
    ready: StoredValue<bool>,
    /// Mon dernier clic sur un skin, tenu quelques secondes.
    skin_pick: RwSignal<Option<skins::Pick>>,
    /// La colonne loadout : copie de travail, éditeur, pages `OneTricks`, plan de jeu.
    loadout: loadout::Model,
}

impl Local {
    fn new() -> Self {
        let stage = RwSignal::new(None::<StageView>);
        Self {
            stage,
            state: Memo::new(move |_| {
                stage.with(|view| {
                    view.as_ref()
                        .and_then(StageView::stage)
                        .map(|s| s.state.clone())
                })
            }),
            sel: RwSignal::new(None),
            ban_sel: RwSignal::new(None),
            ban_name: RwSignal::new(None),
            pick_name: RwSignal::new(None),
            hover_until: StoredValue::new(0.0),
            received: RwSignal::new(now_ms()),
            now: RwSignal::new(now_ms()),
            shown: RwSignal::new(None),
            fill: RwSignal::new(None),
            pulse: StoredValue::new(0),
            transform: RwSignal::new(String::new()),
            toasts: RwSignal::new(Vec::new()),
            toast_seq: StoredValue::new(0),
            grid: RwSignal::new(None),
            preview: RwSignal::new(None),
            reveal: StoredValue::new(false),
            reveal_index: StoredValue::new(0),
            ready: StoredValue::new(false),
            skin_pick: RwSignal::new(None),
            loadout: loadout::Model::new(),
        }
    }

    /// L'écran est-il encore là ? Un rappel différé (image suivante, réponse d'une commande) peut arriver
    /// après son départ : lire alors un signal libéré ferait tomber toute l'interface.
    fn alive(self) -> bool {
        !self.stage.is_disposed()
    }

    /// Une scène arrive : l'état local la suit (`readState`, `paintRow`), puis elle se dessine.
    fn apply(self, view: StageView) {
        let previous = self.state.get_untracked();
        if let Some(state) = view.stage().map(|stage| &stage.state) {
            self.received.set(now_ms());
            // Un survol que je viens de lancer prime quelques secondes sur ce que le client annonçait.
            let holding = self.hover_until.get_value() > now_ms();
            if state.locked_id != 0 {
                self.sel.set(Some(state.locked_id));
            } else if self.skin_pick.get_untracked().is_some() {
                self.skin_pick.set(None);
            }
            let sel = self.sel.get_untracked().filter(|sel| *sel != 0);
            if state.locked_id == 0 {
                // Avant le verrouillage la sélection ne vient que de mes clics.
            } else if state.hover_id != 0 && !(holding && sel.is_some()) {
                self.sel.set(Some(state.hover_id));
            } else if sel.is_none() {
                self.sel.set(state.recs.first().copied().flatten());
            }
            if state.kind.as_deref() == Some("ban") {
                let clicked = self.ban_sel.get_untracked();
                self.ban_sel
                    .set(crate::ban_logic::target(state.into(), clicked));
            } else {
                self.ban_sel.set(None);
            }
            let was_banning = previous
                .as_ref()
                .is_some_and(|known| known.kind.as_deref() == Some("ban"));
            self.reveal
                .set_value(was_banning && state.kind.as_deref() != Some("ban"));
            self.reveal_index.set_value(0);
            if previous.as_ref().is_some_and(|known| known.locked_id == 0) && state.locked_id != 0 {
                request_animation_frame(actions::seal_moment);
            }
            actions::render_balance(self, state);
        }
        self.stage.set(Some(view));
        let local = self;
        request_animation_frame(move || local.reveal.set_value(false));
    }
}

/// L'instant, en ms depuis l'époque Unix.
fn now_ms() -> f64 {
    js_sys::Date::now()
}

/// Le premier élément de la page qui répond à `selector`.
fn query(selector: &str) -> Option<Element> {
    web_sys::window()?
        .document()?
        .query_selector(selector)
        .ok()
        .flatten()
}

/// Mise à l'échelle : la scène de 1 920 × 950 rétrécit pour tenir dans la page, centrée (`fit`).
fn fit(local: Local, root: &Element) {
    let (width, height) = DRAFT_STAGE_SIZE;
    let (width, height) = (f64::from(width), f64::from(height));
    let (available_w, available_h) = (
        f64::from(root.client_width()),
        f64::from(root.client_height()),
    );
    let k = (available_w / width).min(available_h / height).min(1.0);
    let x = (available_w - width * k) / 2.0;
    let y = (available_h - height * k) / 2.0;
    local
        .transform
        .set(format!("translate({x}px, {y}px) scale({k})"));
}

/// Chrono et mise à l'échelle : l'horloge de l'écran, et la mise à l'échelle à l'ouverture et au
/// redimensionnement de la fenêtre.
fn clock(local: Local, root: NodeRef<Div>) {
    if let Ok(handle) = set_interval_with_handle(
        move || local.now.set(now_ms()),
        Duration::from_millis(u64::from(DRAFT_TICK_MS)),
    ) {
        on_cleanup(move || handle.clear());
    }
    Effect::new(move |_| {
        if let Some(root) = root.get() {
            request_animation_frame(move || fit(local, &root));
        }
    });
    let resized = window_event_listener(leptos::ev::resize, move |_| {
        if let Some(root) = root.get_untracked() {
            fit(local, &root);
        }
    });
    on_cleanup(move || resized.remove());
}

/// La dernière alerte du Live Coach, refermable.
#[component]
fn AlertBanner() -> impl IntoView {
    let alert = expect_context::<AlertFeed>().0;
    move || {
        alert.get().map(|message| {
            view! {
                <p class="draft-updating draft-alert" role="alert">
                    {message}
                    <button
                        type="button"
                        aria-label="Fermer l'alerte"
                        on:click=move |_| alert.set(None)
                    >
                        "✕"
                    </button>
                </p>
            }
        })
    }
}

/// L'écran de draft.
#[component]
pub(crate) fn Draft() -> impl IntoView {
    let feed = expect_context::<DraftFeed>().0;
    let local = Local::new();
    let failure = RwSignal::new(None::<String>);
    let page = NodeRef::<Main>::new();
    let root = NodeRef::<Div>::new();

    // Les scènes publiées pendant que l'écran est ouvert ; celle d'avant l'ouverture est lue par commande.
    let heard = StoredValue::new(false);
    Effect::new(move |first: Option<()>| {
        let latest = feed.get();
        if first.is_some() {
            heard.set_value(true);
            if let Some(view) = latest {
                local.apply(view);
            }
        }
    });
    leptos::task::spawn_local(async move {
        let latest = api::draft_view().await;
        if !local.alive() {
            return;
        }
        match latest {
            Ok(view) if !heard.get_value() => local.apply(view),
            Ok(_) => {}
            Err(refusal) => failure.set(Some(refusal.message)),
        }
    });

    Effect::new(move |_| loadout::watch(local));
    // Le contenu arrive après la première image : il joue ses animations d'entrée à son tour, puis les
    // blocs qui arrivent ensuite s'animent un par un.
    let started = StoredValue::new(false);
    Effect::new(move |_| {
        if local.stage.get().is_some() && !started.get_value() {
            started.set_value(true);
            replay(page);
            request_animation_frame(move || local.ready.set_value(true));
        }
    });

    // L'accusé `rendered` : une draft en cours est dessinée, une fois par draft.
    let auto = expect_context::<AutoOpened>().0;
    let mut ack = Ack::new(auto.get_value());
    auto.set_value(false);
    Effect::new(move |_| {
        let running = local
            .stage
            .with(|view| view.as_ref().map(|view| view.stage().is_some()));
        if running.is_some_and(|running| ack.next(running)) {
            request_animation_frame(|| {
                leptos::task::spawn_local(async {
                    if let Err(refusal) = api::rendered().await {
                        leptos::logging::warn!("{}", refusal.message);
                    }
                });
            });
        }
    });

    clock(local, root);

    // Texte du client Python ; ici le référentiel reste entier jusqu'à la fin du run (une transaction).
    let scrape = expect_context::<ScrapeFeed>().0;
    let updating = move || scrape.with(|view| view.as_ref().is_some_and(|view| view.running));

    let (width, height) = DRAFT_STAGE_SIZE;
    move || match failure.get() {
        Some(detail) => view! { <ErrorPage title="Draft" detail=detail /> }.into_any(),
        None => view! {
            <main class="page page-draft" node_ref=page>
                <div
                    class="draft"
                    id="draft"
                    data-stage-w=width.to_string()
                    data-stage-h=height.to_string()
                    node_ref=root
                >
                    <div
                        class="draft-stage"
                        id="draft-stage"
                        data-quake=""
                        style:transform=move || local.transform.get()
                    >
                        <div id="d-sync" data-sync="">
                            <Show when=updating>
                                <p class="draft-updating" role="status">
                                    {UPDATING}
                                </p>
                            </Show>
                            <AlertBanner />
                            <view::Content local=local />
                        </div>
                        <div id="d-overlays">
                            <view::Toasts local=local />
                            <grimoire::Overlay local=local />
                            <runes::Editor local=local />
                            <runes::PagesOverlay local=local />
                        </div>
                    </div>
                </div>
            </main>
        }
        .into_any(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn l_accuse_part_une_fois_par_draft_et_jamais_pour_une_draft_ouverte_apres_coup() {
        // Écran déjà ouvert quand la draft commence, puis draft suivante.
        let mut ack = Ack::new(false);
        let scenes = [false, true, true, false, true];
        assert_eq!(
            scenes.map(|running| ack.next(running)),
            [false, true, false, false, true]
        );
        // Ouvert par l'application en pleine draft : compté une fois.
        let mut ack = Ack::new(true);
        assert_eq!([ack.next(true), ack.next(true)], [true, false]);
        // Ouvert par moi en pleine draft : cette draft ne compte pas, la suivante oui.
        let mut ack = Ack::new(false);
        assert_eq!(
            [true, true, false, true].map(|running| ack.next(running)),
            [false, false, false, true]
        );
    }

    /// Les commandes d'une scène de démo, lues dans les types que l'écran dessine.
    fn read(scene: &str) -> (StageView, GrimoireView) {
        let scene: Value = serde_json::from_str(scene).unwrap();
        let commands = &scene["commands"];
        (
            serde_json::from_value(commands["draft_view"].clone()).unwrap(),
            serde_json::from_value(commands["draft_grimoire"].clone()).unwrap(),
        )
    }

    #[test]
    fn chaque_scene_de_draft_se_lit_dans_les_types_de_l_ecran() {
        let scenes = [
            (
                "draft-bans",
                include_str!("../../../demo/draft-bans.json"),
                "ban",
            ),
            (
                "draft-pick",
                include_str!("../../../demo/draft-pick.json"),
                "pick_turn",
            ),
            (
                "draft-lock",
                include_str!("../../../demo/draft-lock.json"),
                "final",
            ),
        ];
        for (name, text, phase) in scenes {
            let (stage, grimoire) = read(text);
            let stage = stage
                .stage()
                .unwrap_or_else(|| panic!("{name} : scène vide"));
            assert_eq!(stage.phase, phase, "{name}");
            assert!(matches!(grimoire, GrimoireView::Full(_)), "{name}");
        }
    }

    #[test]
    fn la_colonne_loadout_de_chaque_scene_se_lit_dans_les_types_de_l_ecran() {
        use ls_domain::view::{LoadoutPages, LoadoutPlan, PlanView, RunesPayload};

        let scenes = [
            include_str!("../../../demo/draft-bans.json"),
            include_str!("../../../demo/draft-pick.json"),
            include_str!("../../../demo/draft-lock.json"),
        ];
        let mut planned = 0;
        for text in scenes {
            let scene: Value = serde_json::from_str(text).unwrap();
            let commands = &scene["commands"];
            let read = |name: &str| commands[name].clone();
            let runes: RunesPayload = serde_json::from_value(read("draft_runes")).unwrap();
            assert_eq!(runes.styles.len(), 5);
            let _: LoadoutPlan = serde_json::from_value(read("draft_loadout")).unwrap();
            let _: LoadoutPages = serde_json::from_value(read("draft_loadout_pages")).unwrap();
            let plan: Option<PlanView> = serde_json::from_value(read("draft_plan")).unwrap();
            planned += usize::from(plan.is_some());
            assert!(read("draft_loadout_manual").is_null());
            // Envoyer, choisir un skin et échanger sont refusés en démo : absents de la scène.
            for absent in ["draft_loadout_send", "draft_skin", "draft_swap"] {
                assert!(commands.get(absent).is_none(), "{absent}");
            }
        }
        assert_eq!(
            planned, 1,
            "seule la scène du champion verrouillé a un plan"
        );
    }
}
