//! Spike SPEC-61 §4.6 : les matchups Lolalytics passent-ils par un appel réseau réutilisable
//! (`reqwest` seul en phase 2) ou faut-il lire le DOM en headless ?
//!
//! Ouvre la page d'un champion dans Chrome headless (CDP), écoute le domaine `Network`, reproduit
//! le défilement du carrousel de `src/parser.py`, puis écrit `spike_lolalytics_<champion>.md` :
//! réponses réseau avec les matchups qu'elles contiennent, matchups lus dans le DOM, temps de la
//! page et, avec `--compare`, l'écart avec les matchups de `parity.db`.
//!
//! Avec `--team` : mesure de l'API des coéquipiers (`ep=build-team`) et de la page sans `lane`
//! (SPEC-63 §4.1) ; `--fixtures <dossier>` écrit les fixtures de `ls-scrape` (exige `--team`).
//!
//! ```text
//! spike-lolalytics --champion malphite --lane top [--headful] [--compare parity.db] [--out dir]
//!     [--team [--fixtures dossier]]
//! ```

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use chromiumoxide::Page;
use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::network::{
    EnableParams, EventResponseReceived, GetResponseBodyParams, RequestId, ResourceType,
};
use futures::StreamExt;
use ls_domain::champion_name::denormalize_from_url;
use serde_json::{Value, json};

/// Délais et pas repris de `src/config_constants.py` (`ScrapingConfig`) et de `src/parser.py`.
const PAGE_LOAD_DELAY: Duration = Duration::from_secs(2);
const SCROLL_DELAY: Duration = Duration::from_secs(2);
const MATCHUP_SCROLL_Y: u32 = 1700;
const CAROUSEL_SCROLL_X: u32 = 460;
const MIN_PICKRATE: f64 = 0.5;
const TIER: &str = "master_plus";
const PATCH: &str = "14";
const LANES: [&str; 5] = ["top", "jungle", "middle", "bottom", "support"];
/// `XPathConfig.MATCHUP_ROW_BASE` ; lignes 2 à 6 = une par poste adverse, dans l'ordre de `LANES`.
const ROW_BASE: &str = "/html/body/main/div[6]/div[1]/div[{index}]/div[2]/div";
/// Extrait conservé par réponse candidate dans le rapport.
const EXCERPT_CHARS: usize = 600;
/// `XPathConfig.SYNERGIES_BUTTON_XPATH` de `src/config_constants.py`.
const SYNERGIES_BUTTON_XPATH: &str = "//span[text()='Common Teammates']/..";
/// Lignes du carrousel des coéquipiers : 4 postes alliés, comme `range(2, 6)` du Python.
const TEAM_ROWS: std::ops::RangeInclusive<usize> = 2..=5;
/// Répétitions du rejeu `fetch` de l'URL `build-team`, pour la médiane.
const TEAM_REPLAYS: usize = 3;
/// Segment d'URL de l'API des coéquipiers.
const TEAM_EP: &str = "ep=build-team";
/// Nombre d'entrées `objs` différentes détaillées dans le rapport.
const DIFF_SAMPLE: usize = 10;
/// Longueur maximale d'un extrait d'entrée `objs` dans le rapport.
const DIFF_EXCERPT_CHARS: usize = 120;
const DDRAGON_VERSIONS_URL: &str = "https://ddragon.leagueoflegends.com/api/versions.json";
const DDRAGON_CHAMPION_URL: &str =
    "https://ddragon.leagueoflegends.com/cdn/{version}/data/en_US/champion.json";
/// Champions gardés dans `ddragon_champion.json` (`reduce_ddragon`).
const DDRAGON_CHAMPIONS: [&str; 3] = ["Malphite", "Jayce", "MonkeyKing"];

/// Clic sur l'onglet, par `XPath` passé en argument ; `false` si absent.
const CLICK_JS: &str = r"(xpath) => {
  const node = document.evaluate(xpath, document, null,
    XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue;
  if (!node) return false;
  node.click();
  return true;
}";

/// Rejeu de l'URL dans la page : statut et durée de chaque appel, en ms (`performance.now()`).
const REPLAY_JS: &str = r"async (url, times) => {
  const ms = [];
  let status = 0;
  for (let i = 0; i < times; i++) {
    const t0 = performance.now();
    const r = await fetch(url);
    status = r.status;
    await r.text();
    ms.push(performance.now() - t0);
  }
  return { status, ms };
}";

/// Bloc `<script type="qwik/json">` d'une page, renvoyé tel quel (ou `null`).
const QWIK_BLOCK_JS: &str = r#"async (url) => {
  const text = await (await fetch(url)).text();
  const m = text.match(/<script type="qwik\/json">([\s\S]*?)<\/script>/);
  return m ? m[1] : null;
}"#;

/// Parcourt une ligne du carrousel comme `Parser._extract_carousel_rows` : cases lues à chaque
/// passe, défilement du parent de la piste, arrêt sur pickrate bas ou passe sans nouveauté.
const WALK_ROW_JS: &str = r"async (rowBase, idx, stepX, minPick) => {
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  const path = rowBase.replace('{index}', idx);
  const container = document.evaluate(path, document, null,
    XPathResult.FIRST_ORDERED_NODE_TYPE, null).singleNodeValue;
  if (!container) return null;
  container.scrollIntoView({block: 'center'});
  await sleep(300);
  const out = [];
  const seen = new Set();
  let pick = Infinity;
  for (let pass = 0; pass < 200; pass++) {
    const before = seen.size;
    for (const cell of container.children) {
      try {
        const href = cell.querySelector('a').getAttribute('href');
        const my = cell.getElementsByClassName('my-1');
        if (my.length < 7) continue;
        const row = {
          href,
          winrate: parseFloat(cell.querySelector(':scope > div:nth-of-type(1) > span')
            .innerHTML.split('%')[0]),
          delta1: parseFloat(my[4].innerHTML),
          delta2: parseFloat(my[5].innerHTML),
          pickrate: parseFloat(my[6].innerHTML),
          games: parseInt(cell.getElementsByClassName('text-[9px]')[0].innerHTML
            .split(/\s+/).join('').replace(/,/g, ''), 10),
        };
        pick = row.pickrate;
        if (!seen.has(href)) { seen.add(href); out.push(row); }
      } catch (e) { /* case incomplète : ignorée, comme le Python */ }
    }
    if (pick < minPick || seen.size === before) break;
    container.parentElement.scrollLeft += stepX;
    await sleep(500);
  }
  return out;
}";

/// Statistiques d'un matchup en base : winrate, delta1, delta2, pickrate, parties.
type Stored = (f64, f64, f64, f64, i64);

/// Une case du carrousel.
#[derive(Debug, Clone, PartialEq)]
struct Matchup {
    /// Ligne du carrousel (2 à 6).
    row: usize,
    /// Segment d'URL de l'adversaire (`kaisa`, `wukong`).
    slug: String,
    winrate: f64,
    delta1: f64,
    delta2: f64,
    pickrate: f64,
    games: i64,
}

/// Réponse réseau observée pendant le chargement et le défilement.
struct Observed {
    request_id: RequestId,
    url: String,
    status: i64,
    kind: String,
    mime: String,
}

/// Réponse réseau et ce qu'elle contient des matchups lus dans le DOM.
struct Inspected {
    url: String,
    status: i64,
    kind: String,
    mime: String,
    size: usize,
    names: usize,
    games: usize,
    excerpt: String,
}

/// Arguments de la ligne de commande.
struct Args {
    champion: String,
    lane: String,
    headful: bool,
    compare: Option<PathBuf>,
    out: PathBuf,
    team: bool,
    fixtures: Option<PathBuf>,
}

fn parse_args() -> Result<Args> {
    let mut args = Args {
        champion: String::new(),
        lane: String::new(),
        headful: false,
        compare: None,
        out: PathBuf::from("."),
        team: false,
        fixtures: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--champion" => args.champion = it.next().context("--champion sans valeur")?,
            "--lane" => args.lane = it.next().context("--lane sans valeur")?,
            "--headful" => args.headful = true,
            "--compare" => args.compare = Some(it.next().context("--compare sans valeur")?.into()),
            "--out" => args.out = it.next().context("--out sans valeur")?.into(),
            "--team" => args.team = true,
            "--fixtures" => {
                args.fixtures = Some(it.next().context("--fixtures sans valeur")?.into());
            }
            other => bail!("argument inconnu : {other}"),
        }
    }
    if args.champion.is_empty() || !LANES.contains(&args.lane.as_str()) {
        bail!(
            "usage : spike-lolalytics --champion <slug> --lane <{}> [--headful] \
             [--compare parity.db] [--out dossier] [--team [--fixtures dossier]]",
            LANES.join("|")
        );
    }
    if args.fixtures.is_some() && !args.team {
        bail!("--fixtures demande --team");
    }
    Ok(args)
}

/// Segment d'URL de l'adversaire dans le lien d'une case (`/lol/malphite/vs/nasus/build/…`).
fn slug_from_href(href: &str) -> Option<&str> {
    href.split("vs/").nth(1)?.split('/').next()
}

/// Segment d'URL de l'allié dans le lien d'une case des coéquipiers (`/lol/jayce/build/…`) ;
/// un lien `vs/` n'est pas un coéquipier.
fn slug_from_team_href(href: &str) -> Option<&str> {
    if href.contains("vs/") {
        return None;
    }
    let (slug, tail) = href.strip_prefix("/lol/")?.split_once('/')?;
    tail.starts_with("build").then_some(slug)
}

/// Nombre d'aiguilles distinctes présentes dans `body` (insensible à la casse).
fn count_hits<'a>(body: &str, needles: impl IntoIterator<Item = &'a str>) -> usize {
    let body = body.to_lowercase();
    needles
        .into_iter()
        .collect::<HashSet<_>>()
        .into_iter()
        .filter(|needle| !needle.is_empty() && body.contains(&needle.to_lowercase()))
        .count()
}

/// Une ligne par adversaire, comme `_one_per_opponent` : la ligne du poste direct l'emporte,
/// sinon la plus jouée.
fn one_per_opponent(rows: &[Matchup], direct_row: usize) -> BTreeMap<String, Matchup> {
    let mut best: BTreeMap<String, Matchup> = BTreeMap::new();
    for m in rows.iter().filter(|m| m.row != direct_row) {
        if best.get(&m.slug).is_none_or(|b| m.games > b.games) {
            best.insert(m.slug.clone(), m.clone());
        }
    }
    for m in rows.iter().filter(|m| m.row == direct_row) {
        best.insert(m.slug.clone(), m.clone());
    }
    best
}

/// Médiane d'une série (vide : `None`).
fn median(mut values: Vec<f64>) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    Some(if values.len().is_multiple_of(2) {
        f64::midpoint(values[mid - 1], values[mid])
    } else {
        values[mid]
    })
}

fn to_matchups(row: usize, value: &Value, slug_of: fn(&str) -> Option<&str>) -> Vec<Matchup> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|cell| {
            Some(Matchup {
                row,
                slug: slug_of(cell["href"].as_str()?)?.to_owned(),
                winrate: cell["winrate"].as_f64()?,
                delta1: cell["delta1"].as_f64()?,
                delta2: cell["delta2"].as_f64()?,
                pickrate: cell["pickrate"].as_f64()?,
                games: cell["games"].as_i64()?,
            })
        })
        .collect()
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = parse_args()?;
    let url = format!(
        "https://lolalytics.com/lol/{}/build/?lane={}&tier={TIER}&patch={PATCH}",
        args.champion, args.lane
    );

    let mut config = BrowserConfig::builder()
        .window_size(1920, 1080)
        .viewport(None)
        .request_timeout(Duration::from_mins(2));
    config = if args.headful {
        config.with_head()
    } else {
        config.new_headless_mode()
    };
    let config = config.build().map_err(anyhow::Error::msg)?;
    let (mut browser, mut handler) = Browser::launch(config)
        .await
        .context("lancement de Chrome")?;
    let driver = tokio::spawn(async move { while handler.next().await.is_some() {} });

    let page = browser.new_page("about:blank").await?;
    page.execute(EnableParams::default()).await?;
    let observed: Arc<Mutex<Vec<Observed>>> = Arc::default();
    let mut events = page.event_listener::<EventResponseReceived>().await?;
    let sink = Arc::clone(&observed);
    let listener = tokio::spawn(async move {
        while let Some(event) = events.next().await {
            if matches!(
                event.r#type,
                ResourceType::Xhr
                    | ResourceType::Fetch
                    | ResourceType::Document
                    | ResourceType::Other
            ) && let Ok(mut list) = sink.lock()
            {
                list.push(Observed {
                    request_id: event.request_id.clone(),
                    url: event.response.url.clone(),
                    status: event.response.status,
                    kind: format!("{:?}", event.r#type),
                    mime: event.response.mime_type.clone(),
                });
            }
        }
    });

    println!("[INFO] {url}");
    let started = Instant::now();
    page.goto(url.as_str()).await.context("navigation")?;
    tokio::time::sleep(PAGE_LOAD_DELAY).await;
    page.evaluate(format!("window.scrollTo(0, {MATCHUP_SCROLL_Y})"))
        .await?;
    tokio::time::sleep(SCROLL_DELAY).await;

    let mut dom = Vec::new();
    for (offset, _) in LANES.iter().enumerate() {
        let row = offset + 2;
        let call = format!(
            "async () => ({WALK_ROW_JS})({}, {row}, {CAROUSEL_SCROLL_X}, {MIN_PICKRATE})",
            serde_json::to_string(ROW_BASE)?
        );
        let value = page
            .evaluate_function(call)
            .await?
            .value()
            .cloned()
            .unwrap_or(Value::Null);
        let cells = to_matchups(row, &value, slug_from_href);
        println!(
            "[DATA] ligne {row} ({}) : {} cases",
            LANES[offset],
            cells.len()
        );
        dom.extend(cells);
    }
    let page_time = started.elapsed();

    let responses: Vec<Observed> = observed
        .lock()
        .map(|mut list| std::mem::take(&mut *list))
        .unwrap_or_default();
    let inspected = inspect(&page, responses, &dom).await;
    let team = if args.team {
        Some(run_team(&page, &observed, &args, &url).await?)
    } else {
        None
    };

    browser.close().await.ok();
    listener.abort();
    driver.abort();

    let report = render(&args, &url, page_time, &dom, &inspected, team.as_ref())?;
    let path = args
        .out
        .join(format!("spike_lolalytics_{}.md", args.champion));
    std::fs::write(&path, report).with_context(|| format!("écriture de {}", path.display()))?;
    println!("[OK] rapport : {}", path.display());
    if let (Some(dir), Some(team)) = (&args.fixtures, &team) {
        write_fixtures(dir, &args, team)?;
    }
    Ok(())
}

/// Corps d'une réponse réseau ; un corps binaire ou indisponible est décrit en clair.
async fn read_body(page: &Page, request_id: RequestId) -> String {
    match page.execute(GetResponseBodyParams::new(request_id)).await {
        Ok(reply) if !reply.result.base64_encoded => reply.result.body.clone(),
        Ok(_) => String::from("(corps binaire)"),
        Err(err) => format!("(corps indisponible : {err})"),
    }
}

/// Corps de chaque réponse observée et ce qu'il contient des matchups lus dans le DOM.
async fn inspect(page: &Page, responses: Vec<Observed>, dom: &[Matchup]) -> Vec<Inspected> {
    let slugs: Vec<&str> = dom.iter().map(|m| m.slug.as_str()).collect();
    let games: Vec<String> = dom.iter().map(|m| m.games.to_string()).collect();
    let mut inspected = Vec::new();
    for response in responses {
        let body = read_body(page, response.request_id.clone()).await;
        inspected.push(Inspected {
            names: count_hits(&body, slugs.iter().copied()),
            games: count_hits(&body, games.iter().map(String::as_str)),
            size: body.len(),
            excerpt: body.chars().take(EXCERPT_CHARS).collect(),
            url: response.url,
            status: response.status,
            kind: response.kind,
            mime: response.mime,
        });
    }

    inspected
}

/// Une réponse `build-team` : corps complet et ce qu'il contient des coéquipiers lus dans le DOM.
struct TeamReply {
    url: String,
    status: i64,
    mime: String,
    body: String,
    names: usize,
    games: usize,
}

/// Rejeu `fetch` de la première réponse `build-team` : statut et médiane des durées.
struct Replay {
    status: i64,
    median_ms: Option<f64>,
}

/// Résultat de `--team` : coéquipiers, rejeu, page avec et sans `lane`, ddragon (fixtures).
struct TeamRun {
    dom: Vec<Matchup>,
    replies: Vec<TeamReply>,
    replay: Option<Replay>,
    without_lane: Value,
    with_lane: Value,
    with_lane_raw: String,
    ddragon: Option<Value>,
}

/// Écart entre les tableaux `objs` de deux blocs Qwik.
#[derive(Debug, PartialEq)]
struct ObjsDiff {
    len_a: usize,
    len_b: usize,
    /// Index où les entrées diffèrent (une entrée absente d'un côté compte comme différente).
    differing: Vec<usize>,
}

/// Exécute `function` dans la page, appelée avec `args` (sérialisés en JSON), et renvoie sa valeur.
async fn run_js(page: &Page, function: &str, args: &[Value]) -> Result<Value> {
    let args: Vec<String> = args.iter().map(Value::to_string).collect();
    let call = format!("async () => ({function})({})", args.join(", "));
    Ok(page
        .evaluate_function(call)
        .await?
        .value()
        .cloned()
        .unwrap_or(Value::Null))
}

/// Texte du `body` de la page courante (JSON servi nu par ddragon).
async fn page_text(page: &Page) -> Result<String> {
    run_js(page, "() => document.body.innerText", &[])
        .await?
        .as_str()
        .map(str::to_owned)
        .context("texte de la page absent")
}

/// Bloc `qwik/json` renvoyé par `QWIK_BLOCK_JS`, ou erreur s'il est absent.
fn qwik_block(value: &Value, label: &str) -> Result<String> {
    value
        .as_str()
        .map(str::to_owned)
        .with_context(|| format!("bloc qwik/json absent ({label})"))
}

/// Mesure de l'onglet des coéquipiers et de la page sans `lane` (`--team`).
async fn run_team(
    page: &Page,
    observed: &Mutex<Vec<Observed>>,
    args: &Args,
    url: &str,
) -> Result<TeamRun> {
    let clicked = run_js(page, CLICK_JS, &[json!(SYNERGIES_BUTTON_XPATH)]).await?;
    if clicked.as_bool() != Some(true) {
        bail!("onglet « Common Teammates » absent de la page");
    }
    tokio::time::sleep(SCROLL_DELAY).await;
    page.evaluate(format!("window.scrollTo(0, {MATCHUP_SCROLL_Y})"))
        .await?;
    tokio::time::sleep(SCROLL_DELAY).await;

    let mut dom = Vec::new();
    for row in TEAM_ROWS {
        let value = run_js(
            page,
            WALK_ROW_JS,
            &[
                json!(ROW_BASE),
                json!(row),
                json!(CAROUSEL_SCROLL_X),
                json!(MIN_PICKRATE),
            ],
        )
        .await?;
        let cells = to_matchups(row, &value, slug_from_team_href);
        println!(
            "[DATA] coéquipiers, ligne {row} ({}) : {} cases",
            LANES[row - 2],
            cells.len()
        );
        dom.extend(cells);
    }

    let responses: Vec<Observed> = observed
        .lock()
        .map(|mut list| std::mem::take(&mut *list))
        .unwrap_or_default();
    let team_slugs: Vec<&str> = dom.iter().map(|m| m.slug.as_str()).collect();
    let team_games: Vec<String> = dom.iter().map(|m| m.games.to_string()).collect();
    let mut replies = Vec::new();
    for response in responses.into_iter().filter(|r| r.url.contains(TEAM_EP)) {
        let body = read_body(page, response.request_id.clone()).await;
        replies.push(TeamReply {
            names: count_hits(&body, team_slugs.iter().copied()),
            games: count_hits(&body, team_games.iter().map(String::as_str)),
            url: response.url,
            status: response.status,
            mime: response.mime,
            body,
        });
    }
    match replies.first() {
        Some(_) => println!("[OK] {} réponse(s) build-team observée(s)", replies.len()),
        None => println!("[ALERTE] aucune réponse build-team observée après le clic"),
    }

    let replay = match replies.first() {
        Some(first) => {
            let value = run_js(page, REPLAY_JS, &[json!(first.url), json!(TEAM_REPLAYS)]).await?;
            Some(Replay {
                status: value["status"].as_i64().unwrap_or(0),
                median_ms: median(
                    value["ms"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_f64)
                        .collect(),
                ),
            })
        }
        None => None,
    };

    let without_url = format!(
        "https://lolalytics.com/lol/{}/build/?tier={TIER}&patch={PATCH}",
        args.champion
    );
    let without_raw = qwik_block(
        &run_js(page, QWIK_BLOCK_JS, &[json!(without_url)]).await?,
        "sans lane",
    )?;
    let with_lane_raw = qwik_block(
        &run_js(page, QWIK_BLOCK_JS, &[json!(url)]).await?,
        "avec lane",
    )?;
    let without_lane: Value =
        serde_json::from_str(&without_raw).context("bloc qwik/json sans lane")?;
    let with_lane: Value =
        serde_json::from_str(&with_lane_raw).context("bloc qwik/json avec lane")?;

    // En dernier : la navigation vers ddragon quitte la page du champion.
    let ddragon = if args.fixtures.is_some() {
        Some(fetch_ddragon(page).await?)
    } else {
        None
    };

    Ok(TeamRun {
        dom,
        replies,
        replay,
        without_lane,
        with_lane,
        with_lane_raw,
        ddragon,
    })
}

/// Données ddragon des seuls champions de `DDRAGON_CHAMPIONS`, dans la version courante.
async fn fetch_ddragon(page: &Page) -> Result<Value> {
    page.goto(DDRAGON_VERSIONS_URL).await?;
    let versions: Value = serde_json::from_str(&page_text(page).await?)?;
    let version = versions[0].as_str().context("versions.json sans version")?;
    page.goto(DDRAGON_CHAMPION_URL.replace("{version}", version).as_str())
        .await?;
    let full: Value = serde_json::from_str(&page_text(page).await?)?;
    Ok(reduce_ddragon(&full, &DDRAGON_CHAMPIONS))
}

/// Tableau `objs` d'un bloc Qwik (vide s'il est absent).
fn objs_of(value: &Value) -> &[Value] {
    match value["objs"].as_array() {
        Some(objs) => objs,
        None => &[],
    }
}

/// Compare les tableaux `objs` de deux blocs Qwik, entrée par entrée.
fn diff_objs(a: &Value, b: &Value) -> ObjsDiff {
    let (xa, xb) = (objs_of(a), objs_of(b));
    let differing = (0..xa.len().max(xb.len()))
        .filter(|&i| xa.get(i) != xb.get(i))
        .collect();
    ObjsDiff {
        len_a: xa.len(),
        len_b: xb.len(),
        differing,
    }
}

/// Ne garde de la réponse ddragon que `type`, `format`, `version` et les champions demandés.
fn reduce_ddragon(full: &Value, keys: &[&str]) -> Value {
    let mut out = serde_json::Map::new();
    for key in ["type", "format", "version"] {
        if let Some(value) = full.get(key) {
            out.insert(key.to_owned(), value.clone());
        }
    }
    let mut data = serde_json::Map::new();
    for key in keys {
        if let Some(value) = full["data"].get(key) {
            data.insert((*key).to_owned(), value.clone());
        }
    }
    out.insert("data".to_owned(), Value::Object(data));
    Value::Object(out)
}

/// Enveloppe un bloc `qwik/json` dans une page HTML minimale, comme la page Lolalytics.
fn wrap_qwik(bloc: &str) -> String {
    format!(r#"<html><body><script type="qwik/json">{bloc}</script></body></html>"#)
}

/// Clés de premier niveau d'un JSON et forme de chaque valeur (tableau ou objet : sa taille).
fn json_shape(body: &str) -> Vec<(String, String)> {
    fn shape(value: &Value) -> String {
        match value {
            Value::Array(a) => format!("tableau de {}", a.len()),
            Value::Object(o) => format!("objet de {}", o.len()),
            Value::String(_) => "texte".to_owned(),
            Value::Number(_) => "nombre".to_owned(),
            Value::Bool(_) => "booléen".to_owned(),
            Value::Null => "null".to_owned(),
        }
    }
    match serde_json::from_str::<Value>(body) {
        Ok(Value::Object(map)) => map.iter().map(|(k, v)| (k.clone(), shape(v))).collect(),
        Ok(other) => vec![("(racine)".to_owned(), shape(&other))],
        Err(err) => vec![("(JSON invalide)".to_owned(), err.to_string())],
    }
}

/// Extrait tronqué d'une entrée `objs` pour le rapport.
fn extract(value: Option<&Value>) -> String {
    value.map_or_else(
        || "(absent)".to_owned(),
        |v| {
            v.to_string()
                .chars()
                .take(DIFF_EXCERPT_CHARS)
                .collect::<String>()
                .replace('`', "'")
        },
    )
}

/// Écrit les fixtures de `ls-scrape` : bloc avec `lane`, réponse `build-team`, ddragon réduit.
fn write_fixtures(dir: &Path, args: &Args, team: &TeamRun) -> Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("création de {}", dir.display()))?;
    let stem = format!("{}_{}", args.champion, args.lane);
    write_file(
        &dir.join(format!("{stem}.html")),
        &wrap_qwik(&team.with_lane_raw),
    )?;
    match team.replies.first() {
        Some(reply) => write_file(&dir.join(format!("{stem}_team.json")), &reply.body)?,
        None => println!("[ALERTE] pas de fixture coéquipiers : aucune réponse build-team"),
    }
    if let Some(ddragon) = &team.ddragon {
        write_file(
            &dir.join("ddragon_champion.json"),
            &serde_json::to_string_pretty(ddragon)?,
        )?;
    }
    Ok(())
}

fn write_file(path: &Path, content: &str) -> Result<()> {
    std::fs::write(path, content).with_context(|| format!("écriture de {}", path.display()))?;
    println!("[OK] fixture : {}", path.display());
    Ok(())
}

/// Sections « Synergies » et « Page sans `lane` » du rapport (`--team`).
fn render_team(out: &mut String, team: &TeamRun) -> Result<()> {
    writeln!(out, "\n## Synergies\n")?;
    writeln!(
        out,
        "Cases lues dans le DOM (onglet « Common Teammates ») : {}\n",
        team.dom.len()
    )?;
    writeln!(out, "| Ligne | Poste | Cases |")?;
    writeln!(out, "|---|---|---:|")?;
    for row in TEAM_ROWS {
        let count = team.dom.iter().filter(|m| m.row == row).count();
        writeln!(out, "| {row} | {} | {count} |", LANES[row - 2])?;
    }
    writeln!(
        out,
        "\n### Réponses `build-team` ({})\n",
        team.replies.len()
    )?;
    writeln!(out, "| Statut | MIME | Taille | Noms | Parties | URL |")?;
    writeln!(out, "|---|---|---:|---:|---:|---|")?;
    for r in &team.replies {
        writeln!(
            out,
            "| {} | {} | {} | {} | {} | `{}` |",
            r.status,
            r.mime,
            r.body.len(),
            r.names,
            r.games,
            r.url
        )?;
    }
    if let Some(first) = team.replies.first() {
        writeln!(out, "\n### Forme du JSON\n")?;
        writeln!(out, "| Clé | Forme |")?;
        writeln!(out, "|---|---|")?;
        for (key, shape) in json_shape(&first.body) {
            writeln!(out, "| `{key}` | {shape} |")?;
        }
    }
    if let Some(replay) = &team.replay {
        let median = replay
            .median_ms
            .map_or_else(|| "—".to_owned(), |ms| format!("{ms:.0}"));
        writeln!(out, "\n### Temps par appel\n")?;
        writeln!(
            out,
            "Rejeu `fetch` de la première URL ({TEAM_REPLAYS} appels) : statut {}, médiane {median} ms.",
            replay.status
        )?;
    }

    let diff = diff_objs(&team.without_lane, &team.with_lane);
    writeln!(out, "\n## Page sans `lane`\n")?;
    writeln!(
        out,
        "- Entrées `objs` sans lane : {} ; avec lane : {}",
        diff.len_a, diff.len_b
    )?;
    writeln!(out, "- Entrées différentes : {}\n", diff.differing.len())?;
    for &i in diff.differing.iter().take(DIFF_SAMPLE) {
        writeln!(
            out,
            "- index {i} : sans lane `{}` / avec lane `{}`",
            extract(objs_of(&team.without_lane).get(i)),
            extract(objs_of(&team.with_lane).get(i))
        )?;
    }
    Ok(())
}

fn render(
    args: &Args,
    url: &str,
    page_time: Duration,
    dom: &[Matchup],
    inspected: &[Inspected],
    team: Option<&TeamRun>,
) -> Result<String> {
    let mut out = String::new();
    writeln!(
        out,
        "# Spike Lolalytics — {} {}\n",
        args.champion, args.lane
    )?;
    writeln!(out, "- URL : `{url}`")?;
    writeln!(
        out,
        "- Temps de la page (navigation, défilement, 5 lignes du carrousel) : {:.1} s",
        page_time.as_secs_f64()
    )?;
    writeln!(out, "- Cases lues dans le DOM : {}\n", dom.len())?;

    writeln!(out, "## Réponses réseau\n")?;
    writeln!(
        out,
        "Noms : adversaires du DOM présents dans le corps. Parties : nombres de parties du DOM \
         présents dans le corps (sur {}).\n",
        dom.len()
    )?;
    writeln!(
        out,
        "| Type | Statut | MIME | Taille | Noms | Parties | URL |"
    )?;
    writeln!(out, "|---|---|---|---:|---:|---:|---|")?;
    for r in inspected {
        writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | `{}` |",
            r.kind, r.status, r.mime, r.size, r.names, r.games, r.url
        )?;
    }
    let mut candidates: Vec<&Inspected> = inspected.iter().filter(|r| r.games >= 3).collect();
    candidates.sort_by_key(|r| std::cmp::Reverse(r.games));
    writeln!(out, "\n## Réponses candidates ({})\n", candidates.len())?;
    for r in candidates {
        writeln!(out, "### `{}`\n", r.url)?;
        writeln!(
            out,
            "{} {} {}, {} octets, {} noms, {} parties.\n",
            r.kind, r.status, r.mime, r.size, r.names, r.games
        )?;
        writeln!(out, "```text\n{}\n```\n", r.excerpt.replace("```", "'''"))?;
    }

    writeln!(out, "## Matchups lus dans le DOM\n")?;
    writeln!(out, "| Ligne | Poste | Cases |")?;
    writeln!(out, "|---|---|---:|")?;
    for (offset, lane) in LANES.iter().enumerate() {
        let row = offset + 2;
        let count = dom.iter().filter(|m| m.row == row).count();
        writeln!(out, "| {row} | {lane} | {count} |")?;
    }

    if let Some(team) = team {
        render_team(&mut out, team)?;
    }
    if let Some(db) = &args.compare {
        writeln!(out, "\n## Comparaison avec `{}`\n", db.display())?;
        compare(&mut out, db, args, dom)?;
    }
    Ok(out)
}

/// Compare une ligne par adversaire (règle de `_one_per_opponent`) aux matchups de la base.
fn compare(out: &mut String, db: &std::path::Path, args: &Args, dom: &[Matchup]) -> Result<()> {
    let conn =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("ouverture de {}", db.display()))?;
    let champion = denormalize_from_url(&args.champion);
    let mut stmt = conn.prepare(
        "SELECT e.name, m.winrate, m.delta1, m.delta2, m.pickrate, m.games
         FROM matchups m JOIN champions c ON c.id = m.champion JOIN champions e ON e.id = m.enemy
         WHERE c.name = ?1 AND m.lane = ?2",
    )?;
    let stored: BTreeMap<String, Stored> = stmt
        .query_map(rusqlite::params![champion, args.lane], |r| {
            Ok((
                r.get(0)?,
                (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?),
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let direct_row = LANES.iter().position(|l| *l == args.lane).unwrap_or(0) + 2;
    let read: BTreeMap<String, Matchup> = one_per_opponent(dom, direct_row)
        .into_values()
        .map(|m| (denormalize_from_url(&m.slug), m))
        .collect();

    let both: Vec<&String> = read.keys().filter(|k| stored.contains_key(*k)).collect();
    let only_dom: Vec<&String> = read.keys().filter(|k| !stored.contains_key(*k)).collect();
    let only_db: Vec<&String> = stored.keys().filter(|k| !read.contains_key(*k)).collect();
    let diffs = |f: &dyn Fn(&Matchup, &Stored) -> f64| {
        median(both.iter().map(|k| f(&read[*k], &stored[*k])).collect())
    };
    let fmt = |v: Option<f64>| v.map_or_else(|| "—".to_owned(), |v| format!("{v:.2}"));

    writeln!(
        out,
        "Champion `{champion}`, poste `{}` : une ligne par adversaire.\n",
        args.lane
    )?;
    writeln!(
        out,
        "- En base : {} ; lus : {} ; communs : {}",
        stored.len(),
        read.len(),
        both.len()
    )?;
    writeln!(out, "- Absents de la base : {}", list(&only_dom))?;
    writeln!(out, "- Absents de la page : {}", list(&only_db))?;
    writeln!(
        out,
        "- Écart absolu médian : winrate {} pts, delta1 {}, delta2 {}, pickrate {}",
        fmt(diffs(&|m, s| (m.winrate - s.0).abs())),
        fmt(diffs(&|m, s| (m.delta1 - s.1).abs())),
        fmt(diffs(&|m, s| (m.delta2 - s.2).abs())),
        fmt(diffs(&|m, s| (m.pickrate - s.3).abs())),
    )?;
    writeln!(
        out,
        "- Parties lues ÷ parties en base, médiane : {}\n",
        fmt(diffs(&|m, s| ratio(m.games, s.4))),
    )?;
    writeln!(
        out,
        "La base date du dernier scrape (`db_meta.last_scrape_utc`) : des écarts de \
        quelques points sont attendus, pas des adversaires manquants en nombre."
    )?;
    Ok(())
}

#[allow(clippy::cast_precision_loss)] // parties < 2^52 : conversion exacte
fn ratio(a: i64, b: i64) -> f64 {
    a as f64 / b as f64
}

fn list(names: &[&String]) -> String {
    if names.is_empty() {
        "aucun".to_owned()
    } else {
        names
            .iter()
            .map(|n| format!("`{n}`"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(row: usize, slug: &str, games: i64) -> Matchup {
        Matchup {
            row,
            slug: slug.to_owned(),
            winrate: 50.0,
            delta1: 0.0,
            delta2: 0.0,
            pickrate: 1.0,
            games,
        }
    }

    #[test]
    fn slug_lu_dans_le_lien() {
        assert_eq!(
            slug_from_href("/lol/malphite/vs/nasus/build/?lane=top"),
            Some("nasus")
        );
        assert_eq!(slug_from_href("/lol/malphite/build/"), None);
    }

    #[test]
    fn noms_comptes_une_fois_sans_casse() {
        let body = r#"{"Nasus": 1, "teemo": 2, "nasus": 3}"#;
        assert_eq!(
            count_hits(body, ["nasus", "teemo", "nasus", "garen", ""]),
            2
        );
    }

    #[test]
    fn ligne_directe_prioritaire_sinon_la_plus_jouee() {
        let rows = [
            m(3, "yone", 900),
            m(4, "yone", 1200),
            m(2, "yone", 100),
            m(3, "zed", 50),
            m(5, "zed", 80),
        ];
        let best = one_per_opponent(&rows, 2);
        assert_eq!(best["yone"].row, 2);
        assert_eq!(best["zed"].row, 5);
    }

    #[test]
    fn mediane_paire_et_impaire() {
        assert_eq!(median(vec![3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(vec![4.0, 1.0, 2.0, 3.0]), Some(2.5));
        assert_eq!(median(Vec::new()), None);
    }

    #[test]
    fn slug_allie_dans_le_lien_build() {
        assert_eq!(
            slug_from_team_href("/lol/jayce/build/?lane=top"),
            Some("jayce")
        );
        assert_eq!(slug_from_team_href("/lol/malphite/vs/nasus/build/"), None);
        assert_eq!(slug_from_team_href("/lol/jayce/stats/"), None);
    }

    #[test]
    fn diff_objs_identiques_longueurs_et_entree_changee() {
        let a = json!({"objs": [1, "x", {"k": 2}]});
        assert_eq!(
            diff_objs(&a, &a),
            ObjsDiff {
                len_a: 3,
                len_b: 3,
                differing: vec![]
            }
        );
        let longer = json!({"objs": [1, "x", {"k": 2}, 9]});
        assert_eq!(
            diff_objs(&a, &longer),
            ObjsDiff {
                len_a: 3,
                len_b: 4,
                differing: vec![3]
            }
        );
        let changed = json!({"objs": [1, "y", {"k": 2}]});
        assert_eq!(
            diff_objs(&a, &changed),
            ObjsDiff {
                len_a: 3,
                len_b: 3,
                differing: vec![1]
            }
        );
    }

    #[test]
    fn ddragon_garde_trois_champions_et_version() {
        let full = json!({
            "type": "champion",
            "format": "1.0.0",
            "version": "14.23.1",
            "data": {"Malphite": {"id": "Malphite"}, "Jayce": {}, "MonkeyKing": {},
                     "Ahri": {}}
        });
        let reduced = reduce_ddragon(&full, &DDRAGON_CHAMPIONS);
        assert_eq!(reduced["version"], "14.23.1");
        assert_eq!(reduced["type"], "champion");
        assert_eq!(
            reduced["data"].as_object().map(serde_json::Map::len),
            Some(3)
        );
        assert!(reduced["data"].get("Ahri").is_none());
        let absent = reduce_ddragon(&json!({"data": {}}), &["Yone"]);
        assert_eq!(absent["data"], json!({}));
    }

    #[test]
    fn bloc_qwik_enveloppe() {
        assert_eq!(
            wrap_qwik(r#"{"objs":[]}"#),
            r#"<html><body><script type="qwik/json">{"objs":[]}</script></body></html>"#
        );
    }
}
