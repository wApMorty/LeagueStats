//! Ressources et configuration de Tauri.

fn main() {
    // `generate_context!` refuse un `frontendDist` absent : sans `trunk build`, un dossier vide suffit à
    // compiler et à tester l'application.
    if let Err(error) = std::fs::create_dir_all("../ls-ui/dist") {
        println!("cargo::warning=dist de ls-ui non créé : {error}");
    }
    println!("cargo::rerun-if-changed=../ls-ui/dist");
    tauri_build::build();
}
