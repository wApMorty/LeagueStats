//! Point d'entrée `WASM` : monte l'application dans la page.

fn main() {
    leptos::mount::mount_to_body(ls_ui::App);
}
