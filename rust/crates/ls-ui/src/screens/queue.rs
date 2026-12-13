//! La file d'attente dans la barre de titre (`file.js`) : « Lancer la file » quand le lobby le permet, puis
//! la recherche en cours (temps écoulé, estimation du client `LoL`) avec « Annuler ». L'état est relu à
//! chaque changement du lobby, de la file ou de la phase du client (événement `lcu`) et toutes les 4 s en
//! secours ; le temps s'écoule dans la page entre deux lectures. Un refus s'écrit dans l'infobulle du bouton
//! pendant trois secondes.

use std::time::Duration;

use leptos::leptos_dom::helpers::{IntervalHandle, set_interval_with_handle, set_timeout};
use leptos::prelude::*;
use ls_domain::config::client::QUEUE_POLL_MS;
use ls_domain::view::{QueueState, Refusal};

use super::LcuFeed;
use crate::api;

/// Durée de la marque « refusé » d'un bouton, en ms.
const REFUSED_MS: u64 = 3000;
/// Pas de l'horloge de la recherche, en ms.
const TICK_MS: u64 = 1000;

/// `m:ss` d'une durée en secondes (`clock` de `file.js`).
fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0).floor();
    format!("{}:{:02}", (total / 60.0).floor(), total % 60.0)
}

/// Texte de la recherche : « En file 0:47 · estimée 3:10 » (`tick`).
fn search_text(elapsed: f64, estimated: f64) -> String {
    let text = format!("En file {}", clock(elapsed));
    if estimated > 0.0 {
        return format!("{text} · estimée {}", clock(estimated));
    }
    text
}

/// Ce que la pastille garde entre deux lectures. Les lectures ne se chevauchent pas : celle qui arrive
/// pendant une autre est perdue, la suivante la remplace (`busy` de `file.js`).
#[derive(Clone, Copy)]
struct Local {
    state: RwSignal<QueueState>,
    /// Instant (ms) où la recherche a commencé, déduit du temps écoulé que le client dit.
    since: RwSignal<f64>,
    now: RwSignal<f64>,
    busy: StoredValue<bool>,
    /// Le message du dernier refus de chaque bouton : `[lancer, annuler]`.
    refused: [RwSignal<Option<String>>; 2],
    pending: RwSignal<bool>,
}

impl Local {
    fn alive(self) -> bool {
        !self.state.is_disposed()
    }

    /// Relit l'état de la file.
    fn refresh(self) {
        if !self.alive() || self.busy.get_value() {
            return;
        }
        self.busy.set_value(true);
        leptos::task::spawn_local(async move {
            let read = api::queue_state().await;
            if !self.alive() {
                return;
            }
            self.busy.set_value(false);
            if let Ok(state) = read {
                self.apply(state);
            }
        });
    }

    fn apply(self, state: QueueState) {
        let now = js_sys::Date::now();
        if state.searching {
            self.since.set(now - state.elapsed * 1000.0);
            self.now.set(now);
        }
        self.state.set(state);
    }

    /// Lance ou annule : le bouton est inactif le temps de l'appel, un refus s'écrit dans son infobulle.
    fn act(self, index: usize, call: impl Future<Output = Result<(), Refusal>> + 'static) {
        self.pending.set(true);
        leptos::task::spawn_local(async move {
            let result = call.await;
            if !self.alive() {
                return;
            }
            self.pending.set(false);
            if let Err(refusal) = result {
                let mark = self.refused[index];
                mark.set(Some(refusal.message));
                set_timeout(
                    move || {
                        mark.try_set(None);
                    },
                    Duration::from_millis(REFUSED_MS),
                );
            }
            self.refresh();
        });
    }
}

/// Les pastilles « Lancer la file » et « En file » de la barre de titre.
#[component]
pub(crate) fn QueueChips() -> impl IntoView {
    let lcu = expect_context::<LcuFeed>().0;
    let local = Local {
        state: RwSignal::new(QueueState::default()),
        since: RwSignal::new(0.0),
        now: RwSignal::new(0.0),
        busy: StoredValue::new(false),
        refused: [RwSignal::new(None), RwSignal::new(None)],
        pending: RwSignal::new(false),
    };

    // Un événement du lobby, de la file ou de la phase du client : relecture.
    Effect::new(move |first: Option<()>| {
        let uri = lcu.get();
        let concerned = ["lobby", "matchmaking", "gameflow"]
            .iter()
            .any(|word| uri.contains(word));
        if first.is_some() && concerned {
            local.refresh();
        }
    });
    local.refresh();
    let handles: Vec<_> = [
        set_interval_with_handle(
            move || local.refresh(),
            Duration::from_millis(u64::from(QUEUE_POLL_MS)),
        ),
        set_interval_with_handle(
            move || {
                if local.alive() && local.state.with_untracked(|state| state.searching) {
                    local.now.set(js_sys::Date::now());
                }
            },
            Duration::from_millis(TICK_MS),
        ),
    ]
    .into_iter()
    .filter_map(Result::ok)
    .collect();
    on_cleanup(move || handles.iter().for_each(IntervalHandle::clear));
    let start_default = move || {
        local.state.with(|state| match &state.queue {
            Some(queue) => format!("Lancer la recherche : {queue}"),
            None => "Lancer la recherche de partie du lobby".to_owned(),
        })
    };
    let search_default = move || {
        if local.state.with(|state| state.auto_accept) {
            "Auto-accept du Live Coach actif : la partie trouvée sera acceptée sans clic"
        } else {
            "Recherche de partie en cours"
        }
    };
    view! {
        <button
            type="button"
            class="chip chip-ok tb-pill"
            class:is-refused=move || local.refused[0].with(Option::is_some)
            id="tb-file-start"
            hidden=move || !local.state.with(|state| state.can_start)
            disabled=move || local.pending.get()
            title=move || local.refused[0].get().unwrap_or_else(start_default)
            on:click=move |_| local.act(0, api::queue_start())
        >
            "Lancer la file"
        </button>
        <span
            class="chip chip-ok tb-pill tb-search"
            id="tb-file-search"
            hidden=move || !local.state.with(|state| state.searching)
            title=search_default
        >
            <span class="dot"></span>
            <span id="tb-file-text">
                {move || {
                    let estimated = local.state.with(|state| state.estimated);
                    search_text((local.now.get() - local.since.get()) / 1000.0, estimated)
                }}
            </span>
            <button
                type="button"
                class="tb-cancel"
                class:is-refused=move || local.refused[1].with(Option::is_some)
                id="tb-file-cancel"
                disabled=move || local.pending.get()
                title=move || local.refused[1].get().unwrap_or_default()
                on:click=move |_| local.act(1, api::queue_cancel())
            >
                "Annuler"
            </button>
        </span>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_temps_s_ecrit_en_minutes_et_secondes_sans_zero_de_tete() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(47.9), "0:47");
        assert_eq!(clock(190.0), "3:10");
        assert_eq!(clock(3605.0), "60:05");
        assert_eq!(clock(-4.0), "0:00");
    }

    #[test]
    fn la_recherche_dit_l_estimation_seulement_si_le_client_en_donne_une() {
        assert_eq!(search_text(47.5, 190.0), "En file 0:47 · estimée 3:10");
        assert_eq!(search_text(3.0, 0.0), "En file 0:03");
    }
}
