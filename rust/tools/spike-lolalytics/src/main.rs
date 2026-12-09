//! Spike SPEC-61 §4.6 : les matchups Lolalytics passent-ils par un appel réseau réutilisable
//! (`reqwest` seul en phase 2) ou faut-il lire le DOM en headless ?
//!
//! Ouvre la page d'un champion dans Chrome headless (CDP), écoute le domaine `Network`, reproduit
//! le défilement du carrousel de `src/parser.py`, puis écrit `spike_lolalytics_<champion>.md` :
//! réponses réseau avec les matchups qu'elles contiennent, matchups lus dans le DOM, temps de la
//! page et, avec `--compare`, l'écart avec les matchups de `parity.db`.
//!
//! ```text
//! spike-lolalytics --champion malphite --lane top [--headful] [--compare parity.db] [--out dir]
//! ```

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::network::{
    EnableParams, EventResponseReceived, GetResponseBodyParams, RequestId, ResourceType,
};
use futures::StreamExt;
use ls_domain::champion_name::denormalize_from_url;
use serde_json::Value;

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
}

fn parse_args() -> Result<Args> {
    let mut args = Args {
        champion: String::new(),
        lane: String::new(),
        headful: false,
        compare: None,
        out: PathBuf::from("."),
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--champion" => args.champion = it.next().context("--champion sans valeur")?,
            "--lane" => args.lane = it.next().context("--lane sans valeur")?,
            "--headful" => args.headful = true,
            "--compare" => args.compare = Some(it.next().context("--compare sans valeur")?.into()),
            "--out" => args.out = it.next().context("--out sans valeur")?.into(),
            other => bail!("argument inconnu : {other}"),
        }
    }
    if args.champion.is_empty() || !LANES.contains(&args.lane.as_str()) {
        bail!(
            "usage : spike-lolalytics --champion <slug> --lane <{}> [--headful] \
             [--compare parity.db] [--out dossier]",
            LANES.join("|")
        );
    }
    Ok(args)
}

/// Segment d'URL de l'adversaire dans le lien d'une case (`/lol/malphite/vs/nasus/build/…`).
fn slug_from_href(href: &str) -> Option<&str> {
    href.split("vs/").nth(1)?.split('/').next()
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

fn to_matchups(row: usize, value: &Value) -> Vec<Matchup> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|cell| {
            Some(Matchup {
                row,
                slug: slug_from_href(cell["href"].as_str()?)?.to_owned(),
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
        let cells = to_matchups(row, &value);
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

    browser.close().await.ok();
    listener.abort();
    driver.abort();

    let report = render(&args, &url, page_time, &dom, &inspected)?;
    let path = args
        .out
        .join(format!("spike_lolalytics_{}.md", args.champion));
    std::fs::write(&path, report).with_context(|| format!("écriture de {}", path.display()))?;
    println!("[OK] rapport : {}", path.display());
    Ok(())
}

/// Corps de chaque réponse observée et ce qu'il contient des matchups lus dans le DOM.
async fn inspect(
    page: &chromiumoxide::Page,
    responses: Vec<Observed>,
    dom: &[Matchup],
) -> Vec<Inspected> {
    let slugs: Vec<&str> = dom.iter().map(|m| m.slug.as_str()).collect();
    let games: Vec<String> = dom.iter().map(|m| m.games.to_string()).collect();
    let mut inspected = Vec::new();
    for response in responses {
        let body = match page
            .execute(GetResponseBodyParams::new(response.request_id.clone()))
            .await
        {
            Ok(reply) if !reply.result.base64_encoded => reply.result.body.clone(),
            Ok(_) => String::from("(corps binaire)"),
            Err(err) => format!("(corps indisponible : {err})"),
        };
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

fn render(
    args: &Args,
    url: &str,
    page_time: Duration,
    dom: &[Matchup],
    inspected: &[Inspected],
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
}
