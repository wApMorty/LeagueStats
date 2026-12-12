//! [`ReplayLcu`] : un enregistrement (`scripts/parity/record_lcu.py`) servi comme un client `LoL`.
//!
//! Format JSONL, compressé en gzip si l'extension du fichier est `.gz` :
//!
//! - ligne 1 : `{"v": 1, "start_ms": <ms depuis l'époque Unix, début de l'enregistrement>}` ;
//! - `{"t": <ms>, "get": "<chemin>", "status": <int|null>, "body": <json|null>}`, écrit seulement quand
//!   la réponse change : la réponse à l'instant `T` est la dernière ligne du chemin avec `t <= T`.
//!   `status` nul = pas de réponse. `get` porte la chaîne de requête, comme `request` ;
//! - `{"t": ..., "ws": "<uri>", ...}` : événement `WebSocket`, ignoré ici.
//!
//! `t` et [`ReplayLcu::set_now`] sont en **millisecondes depuis `start_ms`** (0 = début de
//! l'enregistrement) ; seul `start_ms` est une date absolue.
//!
//! Clés spéciales du champ `get` : `live:allgamedata` (la Live Client API, lue par [`Lcu::live`]) et
//! `onetricks:<champion>:<lane>:<adversaire ou vide>` (page `OneTricks`, voir
//! [`ReplayLcu::onetricks_page`]).

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicI64, Ordering};

use serde_json::{Value, json};

use crate::error::LcuError;
use crate::lcu::Lcu;
use crate::reply::{Method, Reply};

/// Clé de la Live Client API dans un enregistrement.
const LIVE_KEY: &str = "live:allgamedata";
/// Préfixe des pages `OneTricks` dans un enregistrement.
const ONETRICKS_PREFIX: &str = "onetricks:";

/// Une réponse enregistrée à l'instant `t`.
#[derive(Debug)]
struct Entry {
    t: i64,
    status: Option<u16>,
    body: Option<Value>,
}

/// Une écriture reçue du code testé (tout sauf `GET`).
#[derive(Debug, Clone, PartialEq)]
pub struct Write {
    /// Instant de l'écriture, en ms depuis `start_ms` (le `set_now` en cours).
    pub t: i64,
    /// Méthode.
    pub method: Method,
    /// Chemin demandé.
    pub path: String,
    /// Corps JSON envoyé.
    pub body: Option<Value>,
}

/// Un enregistrement servi comme un client `LoL`. Toute écriture réussit (`{}`) et est journalisée ;
/// [`fail`](Self::fail) force une réponse pour un cas limite.
#[derive(Debug)]
pub struct ReplayLcu {
    start_ms: i64,
    tracks: HashMap<String, Vec<Entry>>,
    now: AtomicI64,
    writes: Mutex<Vec<Write>>,
    failures: Mutex<HashMap<String, Reply>>,
}

/// Clé d'un chemin : sans la `/` de tête.
fn key_of(path: &str) -> &str {
    path.strip_prefix('/').unwrap_or(path)
}

impl ReplayLcu {
    /// Lit un enregistrement `.jsonl`, ou `.jsonl.gz` (gzip) selon l'extension.
    ///
    /// # Errors
    ///
    /// `Replay` si le fichier est illisible, mal compressé ou mal formé (ligne et raison données).
    pub fn load(path: &Path) -> Result<Self, LcuError> {
        let name = path.display().to_string();
        let fail = |reason: String| LcuError::Replay {
            path: name.clone(),
            reason,
        };
        let raw = std::fs::read(path).map_err(|e| fail(e.to_string()))?;
        let mut text = String::new();
        if path.extension().is_some_and(|ext| ext == "gz") {
            flate2::read::GzDecoder::new(raw.as_slice())
                .read_to_string(&mut text)
                .map_err(|e| fail(format!("gzip : {e}")))?;
        } else {
            text = String::from_utf8(raw).map_err(|e| fail(e.to_string()))?;
        }
        Self::parse(&text, &name)
    }

    /// Lit un enregistrement déjà en mémoire (un texte JSONL).
    ///
    /// # Errors
    ///
    /// `Replay` si une ligne est mal formée.
    pub fn from_jsonl(text: &str) -> Result<Self, LcuError> {
        Self::parse(text, "(texte)")
    }

    fn parse(text: &str, name: &str) -> Result<Self, LcuError> {
        let fail = |line: usize, reason: &str| LcuError::Replay {
            path: name.to_string(),
            reason: format!("ligne {line} : {reason}"),
        };
        let mut lines = text
            .lines()
            .enumerate()
            .map(|(i, l)| (i + 1, l.trim()))
            .filter(|(_, l)| !l.is_empty());
        let (n, first) = lines.next().ok_or_else(|| fail(1, "fichier vide"))?;
        let header: Value = serde_json::from_str(first).map_err(|e| fail(n, &e.to_string()))?;
        if header.get("v").and_then(Value::as_i64) != Some(1) {
            return Err(fail(n, "en-tête sans \"v\": 1"));
        }
        let start_ms = header
            .get("start_ms")
            .and_then(Value::as_i64)
            .ok_or_else(|| fail(n, "en-tête sans \"start_ms\""))?;

        let mut tracks: HashMap<String, Vec<Entry>> = HashMap::new();
        for (n, line) in lines {
            let record: Value = serde_json::from_str(line).map_err(|e| fail(n, &e.to_string()))?;
            let Some(get) = record.get("get").and_then(Value::as_str) else {
                continue; // événement WebSocket ou clé inconnue
            };
            let t = record
                .get("t")
                .and_then(Value::as_i64)
                .ok_or_else(|| fail(n, "\"t\" absent ou non entier"))?;
            let status = match record.get("status") {
                None | Some(Value::Null) => None,
                Some(v) => Some(
                    v.as_u64()
                        .and_then(|s| u16::try_from(s).ok())
                        .ok_or_else(|| fail(n, "\"status\" invalide"))?,
                ),
            };
            let body = record.get("body").filter(|b| !b.is_null()).cloned();
            tracks
                .entry(key_of(get).to_string())
                .or_default()
                .push(Entry { t, status, body });
        }
        for track in tracks.values_mut() {
            track.sort_by_key(|e| e.t);
        }
        Ok(Self {
            start_ms,
            tracks,
            now: AtomicI64::new(0),
            writes: Mutex::new(Vec::new()),
            failures: Mutex::new(HashMap::new()),
        })
    }

    /// Début de l'enregistrement, en ms depuis l'époque Unix.
    #[must_use]
    pub fn start_ms(&self) -> i64 {
        self.start_ms
    }

    /// Instant de la dernière ligne d'un chemin, en ms depuis `start_ms` : la fin utile du rejeu.
    #[must_use]
    pub fn end_ms(&self) -> i64 {
        self.tracks
            .values()
            .filter_map(|track| track.last())
            .map(|e| e.t)
            .max()
            .unwrap_or(0)
    }

    /// Place le rejeu à l'instant `t_ms`, en ms depuis `start_ms`.
    pub fn set_now(&self, t_ms: i64) {
        self.now.store(t_ms, Ordering::Relaxed);
    }

    /// Instant courant, en ms depuis `start_ms`.
    #[must_use]
    pub fn now(&self) -> i64 {
        self.now.load(Ordering::Relaxed)
    }

    /// Les écritures reçues depuis le début, dans l'ordre.
    #[must_use]
    pub fn writes(&self) -> Vec<Write> {
        self.writes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Force la réponse de `path` (toute méthode, à tout instant) : cas limites (500, 429, client
    /// fermé). `live:allgamedata` force la Live Client API.
    pub fn fail(&self, path: &str, reply: Reply) {
        self.failures
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key_of(path).to_string(), reply);
    }

    /// La page `OneTricks` enregistrée pour `champion` à `lane` face à `opponent` (`None` = page
    /// générale) ; `None` si elle manquait au client lors de l'enregistrement.
    ///
    /// Elle ne dépend pas de l'instant : l'enregistreur la lit à la fin de la draft, le code testé
    /// la demande quand il veut.
    #[must_use]
    pub fn onetricks_page(
        &self,
        champion: &str,
        lane: &str,
        opponent: Option<&str>,
    ) -> Option<Value> {
        let key = format!(
            "{ONETRICKS_PREFIX}{champion}:{lane}:{}",
            opponent.unwrap_or("")
        );
        let last = self.tracks.get(&key)?.last()?;
        last.body.clone()
    }

    /// La réponse forcée par [`fail`](Self::fail) pour ce chemin, s'il y en a une.
    fn forced(&self, path: &str) -> Option<Reply> {
        self.failures
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key_of(path))
            .cloned()
    }

    /// Réponse de `key` à l'instant courant : la dernière ligne enregistrée, 404 avant la première.
    fn reply_for(&self, key: &str) -> Reply {
        if let Some(forced) = self.forced(key) {
            return forced;
        }
        let now = self.now();
        let Some(track) = self.tracks.get(key) else {
            return Reply::Status(404);
        };
        let after = track.partition_point(|e| e.t <= now);
        let Some(entry) = after.checked_sub(1).map(|i| &track[i]) else {
            return Reply::Status(404);
        };
        match entry.status {
            None => Reply::Unreachable,
            Some(status) if (200..300).contains(&status) => {
                Reply::Ok(entry.body.clone().unwrap_or_else(|| json!({})))
            }
            Some(status) => Reply::Status(status),
        }
    }
}

impl Lcu for ReplayLcu {
    async fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Reply {
        if method == Method::Get {
            return self.reply_for(key_of(path));
        }
        self.writes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Write {
                t: self.now(),
                method,
                path: path.to_string(),
                body: body.cloned(),
            });
        // Une écriture réussit, sauf si le test en a décidé autrement pour ce chemin.
        self.forced(path).unwrap_or_else(|| Reply::Ok(json!({})))
    }

    async fn live(&self) -> Option<Value> {
        self.reply_for(LIVE_KEY).value()
    }
}
