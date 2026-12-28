//! `cargo xtask shots` (SPEC-67 §4.3) : les écrans de `ls-ui` en mode `demo`, capturés aux deux tailles
//! par un navigateur headless et rangés dans `index.html`.
//!
//! `--theme` choisit le thème (SPEC-70) ; les scènes de draft sont contrôlées : deux éléments qui se
//! recouvrent échouent en Cercle et s'affichent en `[INFO]` en Alchimie.
//!
//! Le front se sert par `trunk serve --features demo`. Jamais de fenêtre visible, jamais le vrai client.
//! Seuls les processus lancés ici sont arrêtés, même en cas d'erreur (`kill_on_drop`, puis arrêt
//! explicite).

use std::fmt::Write as _;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::dom::Rgba;
use chromiumoxide::cdp::browser_protocol::emulation::{
    SetDefaultBackgroundColorOverrideParams, SetDeviceMetricsOverrideParams,
};
use chromiumoxide::cdp::browser_protocol::page::{
    AddScriptToEvaluateOnNewDocumentParams, CaptureScreenshotFormat,
};
use chromiumoxide::page::{Page, ScreenshotParams};
use futures::StreamExt;
use ls_domain::config::client::{THEME_KEY, THEMES};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};

/// Tailles de capture, en pixels : la fenêtre réelle sous Komorebi, puis la taille d'ouverture.
const SIZES: [(u32, u32); 2] = [(1906, 972), (1280, 800)];
/// Compilation WASM de `trunk serve` : au plus ce délai avant que son port ne réponde.
const BUILD_TIMEOUT: Duration = Duration::from_mins(20);
/// Arrêt d'un processus que la commande a lancé : délai avant de le tuer.
const STOP_GRACE: Duration = Duration::from_secs(15);
/// Pas entre deux lectures de l'état de la page.
const SETTLE_POLL: Duration = Duration::from_millis(250);
/// Lectures identiques de suite (page chargée, polices et images prêtes) avant la capture.
const SETTLE_STABLE_POLLS: u32 = 3;
/// Au-delà, la capture est prise telle quelle, avec une alerte.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(45);
/// Écrans, images et index : dossier par défaut, depuis la racine du dépôt.
const DEFAULT_OUT: &str = "docs/migration/shots";

/// Une scène de `demo/` : l'écran qu'elle montre et la route où la page la dessine.
struct Scene {
    screen: &'static str,
    name: &'static str,
    route: &'static str,
    /// Sélecteur cliqué une fois la page en place, pour ouvrir un calque.
    click: Option<&'static str>,
}

/// Les écrans, dans l'ordre de l'index. `file` se montre dans la barre de titre de l'accueil.
const SCENES: [Scene; 40] = [
    Scene {
        screen: "home",
        name: "accueil",
        route: "/",
        click: None,
    },
    Scene {
        screen: "queue",
        name: "file",
        route: "/",
        click: None,
    },
    Scene {
        screen: "found",
        name: "trouvee",
        route: "/",
        click: None,
    },
    Scene {
        screen: "draft",
        name: "draft-bans",
        route: "/draft",
        click: None,
    },
    Scene {
        screen: "draft",
        name: "draft-pick",
        route: "/draft",
        click: None,
    },
    Scene {
        screen: "draft",
        name: "draft-lock",
        route: "/draft",
        click: None,
    },
    Scene {
        screen: "draft",
        name: "draft-jungle",
        route: "/draft",
        click: None,
    },
    Scene {
        screen: "draft",
        name: "draft-mid",
        route: "/draft",
        click: None,
    },
    Scene {
        screen: "draft",
        name: "draft-bot",
        route: "/draft",
        click: None,
    },
    Scene {
        screen: "draft",
        name: "draft-support",
        route: "/draft",
        click: None,
    },
    Scene {
        screen: "draft",
        name: "draft-bans-cartes",
        route: "/draft",
        click: None,
    },
    Scene {
        screen: "draft",
        name: "draft-demandes",
        route: "/draft",
        click: None,
    },
    Scene {
        screen: "draft",
        name: "draft-skins",
        route: "/draft",
        click: None,
    },
    Scene {
        screen: "draft",
        name: "draft-vide",
        route: "/draft",
        click: None,
    },
    Scene {
        screen: "draft",
        name: "grimoire",
        route: "/draft",
        click: Some("[data-open-grid]"),
    },
    Scene {
        screen: "draft",
        name: "editeur-runes",
        route: "/draft",
        click: Some(".lo-page"),
    },
    Scene {
        screen: "ingame",
        name: "chargement",
        route: "/en-partie",
        click: None,
    },
    Scene {
        screen: "ingame",
        name: "en-partie",
        route: "/en-partie",
        click: None,
    },
    Scene {
        screen: "ingame",
        name: "fin",
        route: "/en-partie",
        click: None,
    },
    // Côté Rust seulement : le Python n'a qu'une fenêtre `tkinter`.
    Scene {
        screen: "overlay",
        name: "overlay",
        route: "/overlay",
        click: None,
    },
    Scene {
        screen: "data",
        name: "donnees",
        route: "/donnees",
        click: None,
    },
    Scene {
        screen: "data",
        name: "donnees-en-cours",
        route: "/donnees",
        click: None,
    },
    Scene {
        screen: "pool",
        name: "pool",
        route: "/pool",
        click: None,
    },
    Scene {
        screen: "meta",
        name: "meta",
        route: "/meta",
        click: None,
    },
    Scene {
        screen: "plans",
        name: "plans",
        route: "/plans",
        click: None,
    },
    Scene {
        screen: "strategies",
        name: "strategies",
        route: "/strategies",
        click: None,
    },
    Scene {
        screen: "games",
        name: "parties",
        route: "/parties",
        click: None,
    },
    // La page de la dernière partie de la démo.
    Scene {
        screen: "game",
        name: "partie",
        route: "/parties/8072516393",
        click: None,
    },
    Scene {
        screen: "game",
        name: "postgame",
        route: "/postgame",
        click: None,
    },
    Scene {
        screen: "rank",
        name: "rang",
        route: "/rang",
        click: None,
    },
    Scene {
        screen: "progression",
        name: "progression",
        route: "/progression",
        click: None,
    },
    // `calibration.json` est ignoré par git : la scène s'appelle `calibrage`.
    Scene {
        screen: "calibration",
        name: "calibrage",
        route: "/calibration",
        click: None,
    },
    // La page d'une partie de l'historique.
    Scene {
        screen: "profile",
        name: "profil",
        route: "/profil",
        click: None,
    },
    Scene {
        screen: "history",
        name: "historique",
        route: "/historique",
        click: None,
    },
    Scene {
        screen: "history_game",
        name: "historique-partie",
        route: "/historique/8004676222",
        click: None,
    },
    Scene {
        screen: "collection",
        name: "collection",
        route: "/collection",
        click: None,
    },
    Scene {
        screen: "social",
        name: "social",
        route: "/social",
        click: None,
    },
    // Le lobby en file (scène `file` du faux client), puis hors lobby ; le banc n'a pas de données.
    Scene {
        screen: "lobby",
        name: "lobby",
        route: "/lobby",
        click: None,
    },
    Scene {
        screen: "lobby",
        name: "lobby-choix",
        route: "/lobby",
        click: None,
    },
    Scene {
        screen: "motion_bench",
        name: "banc-motion",
        route: "/_motion",
        click: None,
    },
];

/// Fond derrière l'overlay, dont la page est transparente : sans lui, du texte blanc sur du blanc.
const OVERLAY_BACKDROP: (u8, u8, u8) = (40, 50, 60);

/// Demande de l'utilisateur.
#[derive(Debug, PartialEq, Eq)]
struct Options {
    screens: Vec<String>,
    out: PathBuf,
    /// Thème posé avant l'ouverture de la page ; sans, celui de l'application.
    theme: Option<String>,
}

/// Lit `--screens a,b`, `--out dossier` et `--theme nom` ; tous les écrans et `docs/migration/shots` par défaut.
fn parse(args: &[String], root: &Path) -> Result<Options> {
    let mut options = Options {
        screens: Vec::new(),
        out: root.join(DEFAULT_OUT),
        theme: None,
    };
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--screens" => {
                let list = it.next().context("--screens sans valeur")?;
                options.screens = list.split(',').map(str::to_owned).collect();
            }
            "--out" => options.out = it.next().context("--out sans valeur")?.into(),
            "--theme" => {
                let theme = it.next().context("--theme sans valeur")?;
                if !THEMES.iter().any(|(key, _)| key == theme) {
                    let known = THEMES.map(|(key, _)| key).join(", ");
                    bail!("thème inconnu : {theme} (thèmes : {known})");
                }
                options.theme = Some(theme.clone());
            }
            other => bail!("argument inconnu : {other}"),
        }
    }
    let known: Vec<&str> = screens();
    if options.screens.is_empty() {
        options.screens = known.iter().map(|s| (*s).to_owned()).collect();
    }
    if let Some(unknown) = options
        .screens
        .iter()
        .find(|s| !known.contains(&s.as_str()))
    {
        bail!("écran inconnu : {unknown} (écrans : {})", known.join(", "));
    }
    Ok(options)
}

/// Les noms d'écran, sans doublon, dans l'ordre.
fn screens() -> Vec<&'static str> {
    let mut list: Vec<&str> = Vec::new();
    for scene in &SCENES {
        if !list.contains(&scene.screen) {
            list.push(scene.screen);
        }
    }
    list
}

/// Nom du fichier d'une capture.
fn file_name(scene: &str, (width, height): (u32, u32)) -> String {
    format!("{scene}-{width}x{height}.png")
}

/// La racine du dépôt (le workspace Rust est `rust/`).
fn repo_root() -> Result<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .map(Path::to_path_buf)
        .context("racine du dépôt introuvable")
}

/// Un port libre de la boucle locale.
fn free_port() -> Result<u16> {
    Ok(TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port())
}

/// Arrête un processus lancé par la commande : laisse `STOP_GRACE` pour sortir seul, puis le tue.
async fn stop(child: &mut Child) {
    drop(child.stdin.take());
    if tokio::time::timeout(STOP_GRACE, child.wait())
        .await
        .is_err()
    {
        child.kill().await.ok();
    }
}

/// `trunk serve --features demo` : rend la main quand son port répond (la compilation est faite).
async fn serve_front(root: &Path, port: u16) -> Result<Child> {
    let dist = root.join("rust").join("target").join("shots-dist");
    let mut trunk = Command::new("trunk")
        .args([
            "serve",
            "--features",
            "demo",
            "--no-autoreload",
            "--address",
            "127.0.0.1",
        ])
        .args(["--port", &port.to_string(), "--dist"])
        .arg(&dist)
        .current_dir(root.join("rust").join("crates").join("ls-ui"))
        .kill_on_drop(true)
        .spawn()
        .context("lancement de `trunk` (cargo install --locked trunk@0.22.2)")?;
    let wait = async {
        loop {
            if let Some(status) = trunk.try_wait()? {
                bail!("`trunk serve` s'est arrêté ({status})");
            }
            if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    };
    match tokio::time::timeout(BUILD_TIMEOUT, wait).await {
        Ok(Ok(())) => Ok(trunk),
        Ok(Err(error)) => Err(error),
        Err(_) => Err(anyhow!(
            "`trunk serve` ne répond pas après {BUILD_TIMEOUT:?}"
        )),
    }
}

/// Lit l'état de la page : chargée, images en attente, nombre d'éléments, barre de titre (ou ligne de
/// l'overlay) dessinée.
const STATE_JS: &str = r"async () => {
  await document.fonts.ready;
  const images = [...document.images];
  for (const image of images) image.loading = 'eager'; // une image « lazy » hors écran n'arriverait jamais
  const waiting = images.filter(image => !image.complete).length;
  const ready = document.readyState === 'complete' && (document.querySelector('.titlebar') ?? document.getElementById('overlay-text')) !== null;
  return [ready, waiting, images.length, document.getElementsByTagName('*').length].join(':');
}";

/// Attend la fin du chargement : page prête, polices et images arrivées, DOM qui ne bouge plus.
async fn settle(page: &Page, url: &str) -> Result<()> {
    let started = tokio::time::Instant::now();
    let (mut last, mut stable) = (String::new(), 0);
    while started.elapsed() < SETTLE_TIMEOUT {
        let state: String = page.evaluate_function(STATE_JS).await?.into_value()?;
        let ready = state.starts_with("true:") && state.split(':').nth(1) == Some("0");
        stable = if ready && state == last {
            stable + 1
        } else {
            0
        };
        if stable >= SETTLE_STABLE_POLLS {
            return Ok(());
        }
        last = state;
        tokio::time::sleep(SETTLE_POLL).await;
    }
    eprintln!(
        "[ALERTE] {url} : chargement non terminé après {SETTLE_TIMEOUT:?}, capture telle quelle"
    );
    Ok(())
}

/// Les éléments de la draft qui ne doivent pas se recouvrir : rend le thème de la page puis une ligne
/// par paire qui se recouvre de plus de 1 px (un élément qui contient l'autre ne compte pas).
const OVERLAPS_JS: &str = r"() => {
  const selector = '.d-portrait,.d-name,.d-sub,.d-swap,.d-pick-advice,.d-swap-banner,.draft-alert,.d-title,.d-tick,.d-head-bans,.d-balance,.d-row';
  const seen = [...document.querySelectorAll(selector)]
    .filter(e => e.checkVisibility({ opacityProperty: true, visibilityProperty: true }))
    .map(e => ({ e, r: e.getBoundingClientRect() }))
    .filter(({ r }) => r.width > 0 && r.height > 0);
  const name = e => `.${e.classList[0]} « ${e.textContent.trim().slice(0, 30)} »`;
  const out = [document.documentElement.dataset.theme ?? ''];
  seen.forEach((a, i) => seen.slice(i + 1).forEach(b => {
    if (a.e.contains(b.e) || b.e.contains(a.e)) return;
    const w = Math.min(a.r.right, b.r.right) - Math.max(a.r.left, b.r.left);
    const h = Math.min(a.r.bottom, b.r.bottom) - Math.max(a.r.top, b.r.top);
    if (w > 1 && h > 1) out.push(`${name(a.e)} / ${name(b.e)} : ${Math.round(w)}×${Math.round(h)} px`);
  }));
  return out;
}";

/// Contrôle des chevauchements d'une scène de draft : un échec en Cercle, une information sinon.
async fn check_overlaps(page: &Page, label: &str) -> Result<()> {
    let report: Vec<String> = page.evaluate_function(OVERLAPS_JS).await?.into_value()?;
    let Some((theme, pairs)) = report.split_first() else {
        return Ok(());
    };
    if pairs.is_empty() {
        return Ok(());
    }
    if theme == "cercle" {
        bail!("{label} : chevauchements\n  {}", pairs.join("\n  "));
    }
    for pair in pairs {
        println!("[INFO] {label} : chevauchement {pair}");
    }
    Ok(())
}

/// Capture `url` à chaque taille, en `<out>/<scene>-<l>x<h>.png`.
async fn capture(browser: &Browser, url: &str, options: &Options, scene: &Scene) -> Result<()> {
    let mut failures = Vec::new();
    for size in SIZES {
        let page = browser.new_page("about:blank").await?;
        let metrics =
            SetDeviceMetricsOverrideParams::new(i64::from(size.0), i64::from(size.1), 1.0, false);
        page.execute(metrics).await?;
        if let Some(theme) = &options.theme {
            // `theme.js` le lit avant le premier affichage.
            let source = format!("localStorage.setItem('{THEME_KEY}', '{theme}')");
            page.evaluate_on_new_document(AddScriptToEvaluateOnNewDocumentParams::new(source))
                .await?;
        }
        if scene.name == "overlay" {
            let (r, g, b) = OVERLAY_BACKDROP;
            let color = Rgba::new(r, g, b);
            page.execute(
                SetDefaultBackgroundColorOverrideParams::builder()
                    .color(color)
                    .build(),
            )
            .await?;
        }
        page.goto(url).await?;
        settle(&page, url).await?;
        if let Some(selector) = scene.click {
            let click = format!(
                "() => {{ const e = document.querySelector('{selector}'); e?.click(); return !!e; }}"
            );
            if !page.evaluate_function(click).await?.into_value::<bool>()? {
                bail!("« {selector} » absent de la page");
            }
            settle(&page, url).await?;
        }
        let params = ScreenshotParams::builder()
            .format(CaptureScreenshotFormat::Png)
            .build();
        let file = file_name(scene.name, size);
        page.save_screenshot(params, options.out.join(&file))
            .await?;
        if scene.screen == "draft"
            && let Err(error) = check_overlaps(&page, &file).await
        {
            failures.push(error.to_string());
        }
        page.close().await?;
    }
    if !failures.is_empty() {
        bail!("{}", failures.join("\n"));
    }
    println!("[OK] {}", scene.name);
    Ok(())
}

/// La scène a ses données : un fichier `demo/`, ou une variante de `demo/variantes.json`.
fn has_data(demo: &Path, name: &str) -> bool {
    let variant = std::fs::read_to_string(demo.join("variantes.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .is_some_and(|variants| variants.get(name).is_some());
    variant || demo.join(format!("{name}.json")).exists()
}

/// Les scènes demandées, avec ce qu'il y a à dire de celles qu'on ne peut pas capturer.
fn selected(options: &Options, demo: &Path) -> Vec<&'static Scene> {
    SCENES
        .iter()
        .filter(|scene| options.screens.iter().any(|s| s == scene.screen))
        .filter(|scene| {
            let present = has_data(demo, scene.name);
            if !present {
                println!("[INFO] {} : pas de données demo/, écran ignoré", scene.name);
            }
            present
        })
        .collect()
}

/// `index.html` : une image par écran, scène et taille. Il ne dépend pas des PNG présents (ils ne sont
/// pas commités) : le fichier est le même d'une exécution à l'autre.
fn index_html() -> String {
    let mut html = String::from(concat!(
        "<!doctype html>\n<html lang=\"fr\">\n<head>\n<meta charset=\"utf-8\">\n",
        "<title>Captures LeagueStats</title>\n<style>\n",
        "body{background:#111;color:#ddd;font:14px sans-serif;margin:1rem}\n",
        "img{max-width:100%;height:auto;border:1px solid #333}\n",
        "</style>\n</head>\n<body>\n<h1>Captures LeagueStats</h1>\n",
        "<p>Générées par <code>cargo xtask shots</code> (SPEC-67) dans ce dossier ; les PNG ",
        "ne sont pas commités.</p>\n",
    ));
    for scene in &SCENES {
        for size in SIZES {
            let name = file_name(scene.name, size);
            let _ = write!(
                html,
                "<h2>{} · {} · {}×{}</h2>\n<a href=\"{name}\"><img src=\"{name}\" alt=\"{} : capture absente\" loading=\"lazy\"></a>\n",
                scene.screen, scene.name, size.0, size.1, scene.name,
            );
        }
    }
    html.push_str("</body>\n</html>\n");
    html
}

/// Lance le front et le navigateur, capture, puis arrête ce qui a été lancé.
async fn shots(options: &Options, root: &Path) -> Result<()> {
    std::fs::create_dir_all(&options.out).context("création du dossier de sortie")?;
    let demo = root.join("rust").join("crates").join("ls-ui").join("demo");
    let scenes = selected(options, &demo);
    let profile = tempfile::tempdir()?;
    let port = free_port()?;
    let mut trunk = serve_front(root, port).await?;
    let config = BrowserConfig::builder()
        .new_headless_mode()
        .viewport(None)
        .user_data_dir(profile.path())
        .build()
        .map_err(|error| anyhow!(error))?;
    let launched = Browser::launch(config)
        .await
        .context("lancement du navigateur");
    let (mut browser, mut handler) = match launched {
        Ok(pair) => pair,
        Err(error) => {
            stop(&mut trunk).await;
            return Err(error);
        }
    };
    let driver = tokio::spawn(async move { while handler.next().await.is_some() {} });

    let mut failures = Vec::new();
    for scene in scenes {
        let url = format!(
            "http://127.0.0.1:{port}{}?scene={}",
            scene.route, scene.name
        );
        if let Err(error) = capture(&browser, &url, options, scene).await {
            failures.push(format!("{} : {error:#}", scene.name));
        }
    }

    browser.close().await.ok();
    tokio::time::timeout(STOP_GRACE, browser.wait()).await.ok();
    driver.abort();
    stop(&mut trunk).await;
    std::fs::write(options.out.join("index.html"), index_html())
        .context("écriture de index.html")?;
    println!("[OK] {}", options.out.join("index.html").display());
    if failures.is_empty() {
        Ok(())
    } else {
        for failure in &failures {
            eprintln!("[ERREUR] {failure}");
        }
        bail!("{} capture(s) en échec", failures.len())
    }
}

/// Point d'entrée de `cargo xtask shots`.
pub fn run(args: &[String]) -> Result<()> {
    let root = repo_root()?;
    let options = parse(args, &root)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(shots(&options, &root))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn par_defaut_tous_les_ecrans_et_le_dossier_des_captures() {
        let options = parse(&[], Path::new("/depot")).unwrap();
        assert_eq!(
            options.screens,
            [
                "home",
                "queue",
                "found",
                "draft",
                "ingame",
                "overlay",
                "data",
                "pool",
                "meta",
                "plans",
                "strategies",
                "games",
                "game",
                "rank",
                "progression",
                "calibration",
                "profile",
                "history",
                "history_game",
                "collection",
                "social",
                "lobby",
                "motion_bench"
            ]
        );
        assert_eq!(options.out, Path::new("/depot").join(DEFAULT_OUT));
    }

    #[test]
    fn les_options_se_lisent_et_un_ecran_inconnu_est_refuse() {
        let options = parse(
            &args(&["--screens", "home,draft", "--out", "x"]),
            Path::new("/"),
        )
        .unwrap();
        assert_eq!(options.screens, ["home", "draft"]);
        assert_eq!(options.out, Path::new("x"));
        assert!(parse(&args(&["--screens", "inconnu"]), Path::new("/")).is_err());
        assert!(parse(&args(&["--vite"]), Path::new("/")).is_err());
        assert!(parse(&args(&["--out"]), Path::new("/")).is_err());
        assert!(parse(&args(&["--python"]), Path::new("/")).is_err());
    }

    #[test]
    fn le_theme_se_lit_et_un_theme_inconnu_est_refuse() {
        assert_eq!(parse(&[], Path::new("/")).unwrap().theme, None);
        for (theme, _) in THEMES {
            let options = parse(&args(&["--theme", theme]), Path::new("/")).unwrap();
            assert_eq!(options.theme.as_deref(), Some(theme));
        }
        assert!(parse(&args(&["--theme", "sombre"]), Path::new("/")).is_err());
        assert!(parse(&args(&["--theme"]), Path::new("/")).is_err());
    }

    #[test]
    fn chaque_scene_a_ses_donnees() {
        let demo = repo_root().unwrap().join("rust/crates/ls-ui/demo");
        for scene in &SCENES {
            assert!(has_data(&demo, scene.name), "{}", scene.name);
        }
        assert!(!has_data(&demo, "absente"));
    }

    #[test]
    fn l_index_range_chaque_scene_aux_deux_tailles() {
        let html = index_html();
        assert!(html.contains("accueil-1906x972.png"));
        for scene in &SCENES {
            for size in SIZES {
                assert!(html.contains(&format!(
                    "{} · {} · {}×{}",
                    scene.screen, scene.name, size.0, size.1
                )));
            }
        }
    }
}
