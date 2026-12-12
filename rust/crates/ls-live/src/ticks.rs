//! Durée des étapes d'un tour et journal des tours lents (`draft/tick_timer.py`, SPEC-28).
//! `scripts/parity/baseline.py` relit ce journal : même format de ligne que le Python.

use std::fs::{self, OpenOptions};
use std::future::Future;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use ls_domain::config::lcu::{
    TICK_ALERT_S, TICK_LOG_BACKUPS, TICK_LOG_FILENAME, TICK_LOG_MAX_BYTES, TICK_SLOW_S,
    TICK_STEP_MIN_S,
};

use crate::shared::Shared;

/// Journal `draft_monitor_ticks.log`, en rotation (`.1`, `.2`, `.3`).
#[derive(Debug, Clone)]
pub struct Journal {
    path: PathBuf,
    max_bytes: u64,
}

impl Journal {
    /// Journal dans le dossier `dir`, créé à la première ligne.
    #[must_use]
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(TICK_LOG_FILENAME),
            max_bytes: TICK_LOG_MAX_BYTES,
        }
    }

    /// Écrit `line`, datée de `now_ms` à l'heure locale. Best-effort : un disque plein ou un dossier
    /// illisible ne se voit que dans le journal de l'application.
    pub fn write(&self, now_ms: i64, line: &str) {
        if let Err(error) = self.try_write(now_ms, line) {
            tracing::debug!("journal des tours non écrit ({error})");
        }
    }

    fn try_write(&self, now_ms: i64, line: &str) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let line = format!("{} {line}\n", local_time(now_ms));
        let size = fs::metadata(&self.path).map_or(0, |m| m.len());
        if size > 0 && size + line.len() as u64 >= self.max_bytes {
            self.rotate()?;
        }
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?
            .write_all(line.as_bytes())
    }

    /// `.2` devient `.3`, `.1` devient `.2`, le journal devient `.1` ; l'ancien `.3` est écrasé.
    fn rotate(&self) -> std::io::Result<()> {
        for n in (1..=TICK_LOG_BACKUPS).rev() {
            let from = if n == 1 {
                self.path.clone()
            } else {
                self.backup(n - 1)
            };
            if from.exists() {
                fs::rename(from, self.backup(n))?;
            }
        }
        Ok(())
    }

    fn backup(&self, n: usize) -> PathBuf {
        self.path.with_file_name(format!("{TICK_LOG_FILENAME}.{n}"))
    }
}

/// La ligne « draft affichée » : délai entre l'entrée en champ select et la première image de la draft
/// (SPEC-67, critère 7). `scripts/parity/baseline.py` la relit, comme « draft vue ».
#[must_use]
pub fn draft_displayed(waited_s: f64) -> String {
    format!("draft affichée {waited_s:.1} s après l'entrée en champ select")
}

/// `AAAA-MM-JJ HH:MM:SS` à l'heure locale.
fn local_time(now_ms: i64) -> String {
    jiff::Timestamp::from_millisecond(now_ms)
        .unwrap_or_default()
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .strftime("%Y-%m-%d %H:%M:%S")
        .to_string()
}

/// Chronomètre d'un tour : durée de chaque étape, journal des tours lents, délai de chaque draft.
#[derive(Debug)]
pub struct TickTimer {
    shared: Arc<Shared>,
    journal: Option<Journal>,
    tick: Mutex<(i64, Vec<(&'static str, f64)>)>,
}

impl TickTimer {
    /// Chronomètre ; sans `journal`, rien n'est écrit.
    #[must_use]
    pub fn new(shared: Arc<Shared>, journal: Option<Journal>) -> Self {
        Self {
            shared,
            journal,
            tick: Mutex::default(),
        }
    }

    /// Commence un tour. Les étapes d'un tour interrompu par un `panic` sont oubliées.
    pub fn begin(&self) {
        *self.tick.lock().unwrap_or_else(PoisonError::into_inner) =
            (self.shared.clock.now_ms(), Vec::new());
    }

    /// Chronomètre une étape.
    pub async fn time<T>(&self, name: &'static str, work: impl Future<Output = T>) -> T {
        let start = self.shared.clock.now_ms();
        let out = work.await;
        let took = self.shared.clock.elapsed_s(start);
        self.tick
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .1
            .push((name, took));
        out
    }

    /// Clôt le tour : journal s'il est lent, alerte s'il est très lent (une fois par étape fautive).
    pub fn end(&self, phase: Option<&str>) {
        let (started, steps) =
            std::mem::take(&mut *self.tick.lock().unwrap_or_else(PoisonError::into_inner));
        let total = self.shared.clock.elapsed_s(started);
        if total <= TICK_SLOW_S {
            return;
        }
        let mut parts = vec![format!("tour {total:.1} s phase={}", phase.unwrap_or(""))];
        let shown = steps.iter().filter(|(_, took)| *took >= TICK_STEP_MIN_S);
        parts.extend(shown.map(|(name, took)| format!("{name} {took:.1}")));
        self.write(&parts.join(" | "));
        let slowest = steps.iter().max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((name, _)) = slowest.filter(|_| total > TICK_ALERT_S) {
            self.shared.alert_once(
                &format!("tour lent : {name}"),
                format!("Boucle du Live Coach : {total:.0} s dans {name}"),
            );
        }
    }

    /// Une ligne par draft : délai entre l'entrée en champ select et sa première lecture.
    pub fn draft_seen(&self, waited_s: f64) {
        self.write(&format!(
            "draft vue {waited_s:.1} s après l'entrée en champ select"
        ));
    }

    fn write(&self, line: &str) {
        if let Some(journal) = &self.journal {
            journal.write(self.shared.clock.now_ms(), line);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn rotation_a_la_taille_maximale() {
        let dir = tempfile::tempdir().unwrap();
        let mut journal = Journal::new(&dir.path().join("logs"));
        journal.max_bytes = 60;
        for n in 0..6 {
            journal.write(0, &format!("ligne numéro {n}"));
        }
        let read = |name: &str| fs::read_to_string(dir.path().join("logs").join(name)).ok();
        assert!(
            read("draft_monitor_ticks.log")
                .unwrap()
                .contains("numéro 5")
        );
        assert!(
            read("draft_monitor_ticks.log.1")
                .unwrap()
                .contains("numéro 4")
        );
        assert!(
            read("draft_monitor_ticks.log.3")
                .unwrap()
                .contains("numéro 2")
        );
        assert_eq!(read("draft_monitor_ticks.log.4"), None);
    }
}
