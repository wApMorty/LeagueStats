//! `cargo xtask shots` (SPEC-67 §4.3) : les écrans de `ls-ui` en mode `demo` et ceux du client Python,
//! capturés aux deux tailles par un navigateur headless, côte à côte dans `index.html`.
//!
//! Le front se sert par `trunk serve --features demo` ; le client Python par `demo_views.py --serve`
//! (faux LCU, base de test). Jamais de fenêtre visible, jamais le vrai client. Seuls les processus
//! lancés ici sont arrêtés, même en cas d'erreur (`kill_on_drop`, puis arrêt explicite).

use std::fmt::Write as _;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::dom::Rgba;
use chromiumoxide::cdp::browser_protocol::emulation::{
    SetDefaultBackgroundColorOverrideParams, SetDeviceMetricsOverrideParams,
};
use chromiumoxide::cdp::browser_protocol::page::CaptureScreenshotFormat;
use chromiumoxide::page::{Page, ScreenshotParams};
use futures::StreamExt;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::oneshot;

/// Tailles de capture, en pixels : la fenêtre réelle sous Komorebi, puis la taille d'ouverture.
const SIZES: [(u32, u32); 2] = [(1906, 972), (1280, 800)];
/// Compilation WASM de `trunk serve` : au plus ce délai avant que son port ne réponde.
const BUILD_TIMEOUT: Duration = Duration::from_mins(20);
/// Démarrage d'une scène du client Python : au plus ce délai avant son URL.
const PYTHON_TIMEOUT: Duration = Duration::from_mins(3);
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
/// Interpréteur du client Python, sauf variable d'environnement `PYTHON`.
const DEFAULT_PYTHON: &str = "python";

/// Une scène de `demo/` : l'écran qu'elle montre et la route où la page la dessine.
struct Scene {
    screen: &'static str,
    name: &'static str,
    route: &'static str,
}

/// Les écrans, dans l'ordre de l'index ; `route` est celle du scénario de `scripts/demo/`, sauf `file` :
/// la file se montre dans la barre de titre de l'accueil (`ROUTES` de `demo_views.py`). Les scènes des écrans
/// de la phase 6b sont celles de `SCREENS` de `demo_views.py`, avec leur route.
const SCENES: [Scene; 30] = [
    Scene {
        screen: "home",
        name: "accueil",
        route: "/",
    },
    Scene {
        screen: "queue",
        name: "file",
        route: "/",
    },
    Scene {
        screen: "found",
        name: "trouvee",
        route: "/",
    },
    Scene {
        screen: "draft",
        name: "draft-bans",
        route: "/draft",
    },
    Scene {
        screen: "draft",
        name: "draft-pick",
        route: "/draft",
    },
    Scene {
        screen: "draft",
        name: "draft-lock",
        route: "/draft",
    },
    Scene {
        screen: "ingame",
        name: "chargement",
        route: "/en-partie",
    },
    Scene {
        screen: "ingame",
        name: "en-partie",
        route: "/en-partie",
    },
    Scene {
        screen: "ingame",
        name: "fin",
        route: "/en-partie",
    },
    // Côté Rust seulement : le Python n'a qu'une fenêtre `tkinter`.
    Scene {
        screen: "overlay",
        name: "overlay",
        route: "/overlay",
    },
    Scene {
        screen: "data",
        name: "donnees",
        route: "/donnees",
    },
    Scene {
        screen: "data",
        name: "donnees-en-cours",
        route: "/donnees",
    },
    Scene {
        screen: "pool",
        name: "pool",
        route: "/pool",
    },
    Scene {
        screen: "meta",
        name: "meta",
        route: "/meta",
    },
    Scene {
        screen: "plans",
        name: "plans",
        route: "/plans",
    },
    Scene {
        screen: "strategies",
        name: "strategies",
        route: "/strategies",
    },
    Scene {
        screen: "games",
        name: "parties",
        route: "/parties",
    },
    // La page de la dernière partie de la démo (`DEMO_GAME` de `scripts/parity/client_games.py`).
    Scene {
        screen: "game",
        name: "partie",
        route: "/parties/8072516393",
    },
    Scene {
        screen: "game",
        name: "postgame",
        route: "/postgame",
    },
    Scene {
        screen: "rank",
        name: "rang",
        route: "/rang",
    },
    Scene {
        screen: "progression",
        name: "progression",
        route: "/progression",
    },
    // `calibration.json` est ignoré par git : la scène s'appelle `calibrage`.
    Scene {
        screen: "calibration",
        name: "calibrage",
        route: "/calibration",
    },
    // La page d'une partie de l'historique : `DEMO_GAME` de `scripts/parity/client_lol.py`.
    Scene {
        screen: "profile",
        name: "profil",
        route: "/profil",
    },
    Scene {
        screen: "history",
        name: "historique",
        route: "/historique",
    },
    Scene {
        screen: "history_game",
        name: "historique-partie",
        route: "/historique/8004676222",
    },
    Scene {
        screen: "collection",
        name: "collection",
        route: "/collection",
    },
    Scene {
        screen: "social",
        name: "social",
        route: "/social",
    },
    // Le lobby en file (scène `file` du faux client), puis hors lobby ; le banc n'a pas de données.
    Scene {
        screen: "lobby",
        name: "lobby",
        route: "/lobby",
    },
    Scene {
        screen: "lobby",
        name: "lobby-choix",
        route: "/lobby",
    },
    Scene {
        screen: "motion_bench",
        name: "banc-motion",
        route: "/_motion",
    },
];

/// Fond derrière l'overlay, dont la page est transparente : sans lui, du texte blanc sur du blanc.
const OVERLAY_BACKDROP: (u8, u8, u8) = (40, 50, 60);

/// Ce que dit l'index à la place de l'overlay Python.
const OVERLAY_PYTHON_NOTE: &str =
    "Fenêtre tkinter transparente : elle ne se capture pas en headless.";

/// Demande de l'utilisateur.
#[derive(Debug, PartialEq, Eq)]
struct Options {
    screens: Vec<String>,
    out: PathBuf,
    python: bool,
}

/// Lit `--screens a,b`, `--out dossier`, `--python` et `--all` (tous les écrans, les deux clients) ;
/// tous les écrans et `docs/migration/shots` par défaut.
fn parse(args: &[String], root: &Path) -> Result<Options> {
    let mut options = Options {
        screens: Vec::new(),
        out: root.join(DEFAULT_OUT),
        python: false,
    };
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--screens" => {
                let list = it.next().context("--screens sans valeur")?;
                options.screens = list.split(',').map(str::to_owned).collect();
            }
            "--out" => options.out = it.next().context("--out sans valeur")?.into(),
            "--python" => options.python = true,
            "--all" => {
                options.screens.clear();
                options.python = true;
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
fn file_name(scene: &str, (width, height): (u32, u32), side: &str) -> String {
    format!("{scene}-{width}x{height}-{side}.png")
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

/// Le client Python sur une scène (`demo_views.py --serve`) : le processus et l'URL de la scène.
async fn serve_python(root: &Path, scene: &str) -> Result<(Child, String)> {
    let python = std::env::var("PYTHON").unwrap_or_else(|_| DEFAULT_PYTHON.to_owned());
    let mut child = Command::new(python)
        .args(["-m", "scripts.parity.demo_views", "--serve", scene])
        .current_dir(root)
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("lancement de Python")?;
    let stdout = child.stdout.take().context("sortie de Python absente")?;
    let (send, receive) = oneshot::channel();
    // Lit jusqu'au bout : un tube plein bloquerait Python. La première ligne `http` est l'URL.
    tokio::spawn(async move {
        let mut send = Some(send);
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if line.starts_with("http")
                && let Some(send) = send.take()
            {
                send.send(line.trim().to_owned()).ok();
            }
        }
    });
    match tokio::time::timeout(PYTHON_TIMEOUT, receive).await {
        Ok(Ok(url)) => Ok((child, url)),
        other => {
            stop(&mut child).await;
            bail!("le client Python n'a pas donné d'URL pour « {scene} » ({other:?})")
        }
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

/// Capture `url` à chaque taille, en `<out>/<scene>-<l>x<h>-<side>.png`.
async fn capture(browser: &Browser, url: &str, out: &Path, scene: &str, side: &str) -> Result<()> {
    for size in SIZES {
        let page = browser.new_page("about:blank").await?;
        let metrics =
            SetDeviceMetricsOverrideParams::new(i64::from(size.0), i64::from(size.1), 1.0, false);
        page.execute(metrics).await?;
        if scene == "overlay" {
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
        let params = ScreenshotParams::builder()
            .format(CaptureScreenshotFormat::Png)
            .build();
        page.save_screenshot(params, out.join(file_name(scene, size, side)))
            .await?;
        page.close().await?;
    }
    println!("[OK] {scene} ({side})");
    Ok(())
}

/// Les scènes demandées, avec ce qu'il y a à dire de celles qu'on ne peut pas capturer.
fn selected(options: &Options, demo: &Path) -> Vec<&'static Scene> {
    SCENES
        .iter()
        .filter(|scene| options.screens.iter().any(|s| s == scene.screen))
        .filter(|scene| {
            let present = demo.join(format!("{}.json", scene.name)).exists();
            if !present {
                println!(
                    "[INFO] {} : pas de données demo/, côté Rust ignoré",
                    scene.name
                );
            }
            present
        })
        .collect()
}

/// Une cellule de l'index : l'image (son `alt` dit qu'elle manque si le PNG n'a pas été généré).
fn cell(scene: &str, dims: (u32, u32), side: &str) -> String {
    let name = file_name(scene, dims, side);
    format!(
        "<a href=\"{name}\"><img src=\"{name}\" alt=\"{scene} {side} : capture absente\" loading=\"lazy\"></a>"
    )
}

/// `index.html` : une ligne par écran, scène et taille, Rust à gauche, Python à droite. Il ne dépend
/// pas des PNG présents (ils ne sont pas commités) : le fichier est le même d'une exécution à l'autre.
fn index_html() -> String {
    let mut html = String::from(concat!(
        "<!doctype html>\n<html lang=\"fr\">\n<head>\n<meta charset=\"utf-8\">\n",
        "<title>Captures LeagueStats : Rust et Python</title>\n<style>\n",
        "body{background:#111;color:#ddd;font:14px sans-serif;margin:1rem}\n",
        "table{border-collapse:collapse;width:100%}\n",
        "th,td{border:1px solid #333;padding:.4rem;vertical-align:top;width:50%}\n",
        "img{max-width:100%;height:auto}\n.missing{color:#888;font-style:italic}\n",
        "</style>\n</head>\n<body>\n<h1>Captures LeagueStats : Rust et Python</h1>\n",
        "<p>Générées par <code>cargo xtask shots --python</code> (SPEC-67) dans ce dossier ; les PNG ",
        "ne sont pas commités. Écran absent d'un côté : l'image manque.</p>\n",
    ));
    for scene in &SCENES {
        for size in SIZES {
            let python = if scene.screen == "overlay" {
                format!("<p class=\"missing\">{OVERLAY_PYTHON_NOTE}</p>")
            } else {
                cell(scene.name, size, "python")
            };
            let _ = write!(
                html,
                "<h2>{} · {} · {}×{}</h2>\n<table>\n<tr><th>Rust</th><th>Python</th></tr>\n<tr><td>{}</td><td>{python}</td></tr>\n</table>\n",
                scene.screen,
                scene.name,
                size.0,
                size.1,
                cell(scene.name, size, "rust"),
            );
        }
    }
    html.push_str("</body>\n</html>\n");
    html
}

/// Lance le front, le navigateur et, avec `--python`, le client Python ; capture, puis arrête ce qui a
/// été lancé.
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
        if let Err(error) = capture(&browser, &url, &options.out, scene.name, "rust").await {
            failures.push(format!("{} (Rust) : {error:#}", scene.name));
        }
    }
    if options.python {
        for scene in SCENES.iter().filter(|s| s.screen != "overlay") {
            if !options.screens.iter().any(|s| s == scene.screen) {
                continue;
            }
            match serve_python(root, scene.name).await {
                Ok((mut child, url)) => {
                    if let Err(error) =
                        capture(&browser, &url, &options.out, scene.name, "python").await
                    {
                        failures.push(format!("{} (Python) : {error:#}", scene.name));
                    }
                    stop(&mut child).await;
                }
                Err(error) => failures.push(format!("{} (Python) : {error:#}", scene.name)),
            }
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
        assert!(!options.python);
    }

    #[test]
    fn les_options_se_lisent_et_un_ecran_inconnu_est_refuse() {
        let options = parse(
            &args(&["--screens", "home,draft", "--out", "x", "--python"]),
            Path::new("/"),
        )
        .unwrap();
        assert_eq!(options.screens, ["home", "draft"]);
        assert_eq!(options.out, Path::new("x"));
        assert!(options.python);
        assert!(parse(&args(&["--screens", "inconnu"]), Path::new("/")).is_err());
        assert!(parse(&args(&["--vite"]), Path::new("/")).is_err());
        assert!(parse(&args(&["--out"]), Path::new("/")).is_err());
        let all = parse(&args(&["--all"]), Path::new("/")).unwrap();
        assert!(all.python && all.screens.len() == screens().len());
    }

    #[test]
    fn chaque_scene_a_ses_donnees() {
        let demo = repo_root().unwrap().join("rust/crates/ls-ui/demo");
        for scene in &SCENES {
            assert!(
                demo.join(format!("{}.json", scene.name)).exists(),
                "{}",
                scene.name
            );
        }
    }

    #[test]
    fn l_index_range_les_paires_et_dit_l_overlay_python() {
        let html = index_html();
        assert!(html.contains("accueil-1906x972-rust.png"));
        assert!(html.contains("accueil-1906x972-python.png"));
        assert!(!html.contains("overlay-1906x972-python.png"));
        assert!(html.contains(OVERLAY_PYTHON_NOTE));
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
