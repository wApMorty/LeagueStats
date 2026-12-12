//! L'application de bureau, par l'`IPC` de Tauri (`window.__TAURI__`).
//!
//! Les valeurs passent par du texte `JSON`, et non par une conversion directe des objets : mêmes règles
//! `serde` que le mode `demo` et les sondes de parité (clés entières des tables comprises).

use js_sys::JSON;
use ls_domain::view::Refusal;
use serde::Serialize;
use serde::de::DeserializeOwned;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{Backend, unreadable};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI__", "core"], js_name = invoke, catch)]
    async fn tauri_invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "__TAURI__", "event"], js_name = listen, catch)]
    async fn tauri_listen(event: &str, handler: &JsValue) -> Result<JsValue, JsValue>;
}

/// Les commandes et événements de `ls-app`.
pub struct TauriBackend;

/// Texte `JSON` d'une valeur ; `null` pour ce qui n'en a pas (`undefined`).
fn text(value: &JsValue) -> String {
    JSON::stringify(value)
        .ok()
        .and_then(|json| json.as_string())
        .unwrap_or_else(|| "null".to_owned())
}

/// Le refus porté par une erreur de l'`IPC` : celui de la commande, sinon l'erreur telle quelle.
fn refusal(error: &JsValue) -> Refusal {
    let json = text(error);
    serde_json::from_str(&json).unwrap_or_else(|_| Refusal::new(error.as_string().unwrap_or(json)))
}

impl Backend for TauriBackend {
    async fn invoke<T: DeserializeOwned>(cmd: &str, args: &impl Serialize) -> Result<T, Refusal> {
        let args = serde_json::to_string(args).map_err(|error| unreadable(cmd, &error))?;
        let args = match args.as_str() {
            "null" => JsValue::UNDEFINED,
            json => JSON::parse(json).map_err(|error| refusal(&error))?,
        };
        let reply = tauri_invoke(cmd, args).await;
        let reply = reply.map_err(|error| refusal(&error))?;
        serde_json::from_str(&text(&reply)).map_err(|error| unreadable(cmd, &error))
    }

    fn listen<T: DeserializeOwned + 'static>(event: &str, on: impl Fn(T) + 'static) {
        let name = event.to_owned();
        let handler = Closure::<dyn Fn(JsValue)>::new(move |event: JsValue| {
            let payload = js_sys::Reflect::get(&event, &"payload".into()).unwrap_or_default();
            match serde_json::from_str(&text(&payload)) {
                Ok(payload) => on(payload),
                Err(error) => leptos::logging::error!("{}", unreadable(&name, &error).message),
            }
        });
        let handler = handler.into_js_value(); // gardé par la page jusqu'à sa fermeture
        let event = event.to_owned();
        spawn_local(async move {
            if let Err(error) = tauri_listen(&event, &handler).await {
                leptos::logging::error!("Événement « {event} » : {}", refusal(&error).message);
            }
        });
    }
}
